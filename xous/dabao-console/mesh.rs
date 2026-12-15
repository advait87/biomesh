//! `mesh` - BIO active tamper mesh + RRAM vault.
//!
//! A BIO core probes external wire loops (or bare pads) with TRNG challenges
//! and times each edge to one 700 MHz cycle. This command enrolls a timing
//! fingerprint per line, then watches; on a confirmed anomaly it zeroizes a
//! 32-byte secret held in an RRAM app-key slot (owned by the keystore
//! process) and appends to a tamper log that survives reboots.
//!
//! `mesh arm` runs the same watch loop in a background thread (the "guard"),
//! so the console stays usable, and a sealed vault is guarded from boot: the
//! guard starts by itself a few seconds after Xous comes up whenever slot 200
//! holds a secret.
//!
//! The detector and the guard thread live in `bio_lib::c::mesh` (`Detector`,
//! `MeshGuard`, `GuardHooks`), so any Xous app can guard its own secrets the
//! same way; this command is one user of that API (`VaultHooks` below).
use core::fmt::Write;

use bio_lib::c::mesh::{
    DELAY_TIMEOUT, Detector, FCLK_HZ, GuardConfig, GuardEvent, GuardHooks, Mesh, MeshGuard, MeshLine,
    MeshReport, Reason,
};

use crate::{CommonEnv, ShellCmdApi};

const VAULT_SLOT: usize = 200;
const LOG_SLOT: usize = 201;
const LOG_MAGIC: u32 = 0x4D45_5348; // "MESH"

/// `watch` with no count runs ~2-3 minutes; the console reads no input while it
/// runs, so an endless default would need a RESET to get the prompt back.
const WATCH_DEFAULT_ROUNDS: u32 = 6000;
/// probe round pacing, ms (the BIO itself needs ~5 us per round)
const ROUND_MS: usize = 20;
/// guard: one heartbeat log line per this many rounds (~1 min), to keep the
/// USB console quiet while someone is typing
const HEARTBEAT_ROUNDS: u32 = 3000;
/// guard at boot: let USB, keystore and the HAL settle before enrolling
const BOOT_ARM_DELAY_MS: usize = 3000;

/// Key check value: the first 4 bytes of a domain-separated SHA-256 of the
/// secret. Enough to show "same secret / different secret / gone" without
/// printing anything derived from the key by a non-cryptographic function.
fn fingerprint(data: &[u8; 32]) -> u32 {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"biomesh vault key check value");
    h.update(data);
    u32::from_be_bytes(h.finalize()[0..4].try_into().unwrap())
}

fn is_empty_key(k: &[u8; 32]) -> bool { k.iter().all(|&b| b == 0) || k.iter().all(|&b| b == 0xFF) }

fn vault_sealed(ks: &keystore::Keystore) -> bool {
    !is_empty_key(&ks.read_app_key(VAULT_SLOT).unwrap_or([0u8; 32]))
}

fn vault_status(ks: &keystore::Keystore) -> String {
    let secret = ks.read_app_key(VAULT_SLOT).unwrap_or([0u8; 32]);
    let log = ks.read_app_key(LOG_SLOT).unwrap_or([0u8; 32]);
    let magic = u32::from_le_bytes(log[0..4].try_into().unwrap());
    let events = if magic == LOG_MAGIC { u32::from_le_bytes(log[4..8].try_into().unwrap()) } else { 0 };
    let state =
        if is_empty_key(&secret) { "EMPTY".to_string() } else { format!("SEALED fp={:08x}", fingerprint(&secret)) };
    if events > 0 {
        format!(
            "vault {} | tamper events {} (last: line {} reason {} round {})",
            state,
            events,
            log[8],
            log[9],
            u32::from_le_bytes(log[12..16].try_into().unwrap())
        )
    } else {
        format!("vault {} | tamper events 0", state)
    }
}

/// `line` value logged when no single line is to blame (NoReport, ChallengeFailed)
const LINE_NONE: usize = 0xFF;

fn slot_empty(ks: &keystore::Keystore, slot: usize) -> bool {
    matches!(ks.read_app_key(slot), Ok(k) if is_empty_key(&k))
}

/// The tamper response, shared by the guard and `watch`: overwrite the secret,
/// read it back to prove it is gone (retrying a failed write), then append the
/// event to the persistent log. Returns whether the wipe was verified.
fn zeroize(ks: &keystore::Keystore, line: usize, why: Reason, round: u32) -> bool {
    let wiped =
        (0..3).any(|_| ks.write_app_key(VAULT_SLOT, &[0u8; 32]).is_ok() && slot_empty(ks, VAULT_SLOT));
    let old = ks.read_app_key(LOG_SLOT).unwrap_or([0u8; 32]);
    let magic = u32::from_le_bytes(old[0..4].try_into().unwrap());
    let count = if magic == LOG_MAGIC { u32::from_le_bytes(old[4..8].try_into().unwrap()) } else { 0 };
    let mut log = [0u8; 32];
    log[0..4].copy_from_slice(&LOG_MAGIC.to_le_bytes());
    log[4..8].copy_from_slice(&(count + 1).to_le_bytes());
    log[8] = line as u8;
    log[9] = why as u8;
    log[12..16].copy_from_slice(&round.to_le_bytes());
    if ks.write_app_key(LOG_SLOT, &log).is_err() {
        log::error!("MESH tamper log write failed");
    }
    if wiped {
        log::info!("MESH ZEROIZED {}", vault_status(ks));
    } else {
        log::error!("MESH ZEROIZE FAILED: slot {} not verified empty | {}", VAULT_SLOT, vault_status(ks));
    }
    wiped
}

/// The console's guard: a `MeshGuard` whose hooks protect the RRAM vault.
struct ConsoleGuard {
    guard: MeshGuard,
    from_boot: bool,
}

impl ConsoleGuard {
    fn start(cfg: &GuardConfig, from_boot: bool) -> ConsoleGuard {
        let cfg = GuardConfig {
            round_ms: ROUND_MS,
            heartbeat_rounds: HEARTBEAT_ROUNDS,
            start_delay_ms: if from_boot { BOOT_ARM_DELAY_MS } else { 0 },
            ..cfg.clone()
        };
        let hooks = VaultHooks { cfg: cfg.clone(), from_boot, ks: None, trng: None };
        ConsoleGuard { guard: MeshGuard::spawn(cfg, hooks), from_boot }
    }

    fn running(&self) -> bool { self.guard.running() }

    fn stop(&mut self) { self.guard.stop() }

    fn describe(&self) -> String {
        let s = self.guard.status();
        let mut out = format!(
            "guard {} ({}) round {}",
            if s.running { "RUNNING" } else { "STOPPED" },
            s.state,
            s.rounds
        );
        if self.from_boot {
            out.push_str(", armed at boot");
        }
        if let (Some(at), Some(base)) = (s.armed_at, s.baseline.as_ref()) {
            write!(
                out,
                "\n  baseline={:?} | armed {} rounds: min={:?} max={:?} | suspects {}",
                base,
                s.rounds.saturating_sub(at),
                s.min,
                s.max,
                s.suspects
            )
            .ok();
        }
        out
    }
}

/// Guard hooks for the vault: TRNG challenges, and a confirmed tamper wipes
/// slot 200 and appends to the log in slot 201. Connections are opened in the
/// guard thread (`start`), after the boot delay, so console start-up never
/// blocks on the keystore.
struct VaultHooks {
    cfg: GuardConfig,
    from_boot: bool,
    ks: Option<keystore::Keystore>,
    trng: Option<bao1x_hal_service::trng::Trng>,
}

impl GuardHooks for VaultHooks {
    fn start(&mut self) -> Result<(), String> {
        let xns = xous_names::XousNames::new().map_err(|e| format!("no xous-names: {:?}", e))?;
        self.trng = Some(bao1x_hal_service::trng::Trng::new(&xns).map_err(|e| format!("no TRNG: {:?}", e))?);
        let ks = keystore::Keystore::new(&xns);
        if self.from_boot && !vault_sealed(&ks) {
            return Err("idle: vault empty at boot".to_string());
        }
        self.ks = Some(ks);
        Ok(())
    }

    fn challenge(&mut self) -> Result<u32, String> {
        self.trng.as_ref().ok_or("no TRNG")?.get_u32().map_err(|e| format!("TRNG: {:?}", e))
    }

    fn event(&mut self, ev: &GuardEvent) {
        let Some(ks) = self.ks.as_ref() else { return };
        match ev {
            GuardEvent::Started { lines } => log::info!(
                "MESH guard start{} lines={:?} tol={}%/{} pad={} | {}",
                if self.from_boot { " (boot)" } else { "" },
                lines,
                self.cfg.rel_pct,
                self.cfg.abs,
                self.cfg.pad_floor,
                vault_status(ks)
            ),
            GuardEvent::Armed { round, baseline } => {
                log::info!("MESH guard armed at round {} baseline={:?}", round, baseline)
            }
            GuardEvent::Suspect { round, report, findings } => {
                let f: Vec<_> = findings.iter().map(|f| (f.line, f.reason)).collect();
                log::info!("{}", MeshCmd::fmt_round(*round, report, &format!("suspect {:?}", f)));
            }
            GuardEvent::Heartbeat { round, min, max, tracked } => {
                log::info!("MESH guard round {} window min={:?} max={:?} tracked={:?}", round, min, max, tracked)
            }
            GuardEvent::Tamper { round, line, reason, report } => {
                if let (Some(line), Some(r)) = (line, report) {
                    log::info!(
                        "{}",
                        MeshCmd::fmt_round(*round, r, &format!("TAMPER line={} reason={:?}", line, reason))
                    );
                } else {
                    log::info!("MESH TAMPER reason={:?}", reason);
                }
                zeroize(ks, line.unwrap_or(LINE_NONE), *reason, *round);
            }
            GuardEvent::Stopped { round, state } => log::info!("MESH guard stopped after {} rounds: {}", round, state),
        }
    }
}

pub struct MeshCmd {
    cfg: GuardConfig,
    keystore: Option<keystore::Keystore>,
    guard: Option<ConsoleGuard>,
}

impl MeshCmd {
    pub fn new() -> Self {
        // bare-board default (the PB1 pad, edge-captured) with the tolerances
        // validated in co-simulation and on silicon; see GuardConfig::new
        let cfg = GuardConfig::default();
        // A sealed vault is guarded from boot. The thread waits for the system to
        // settle, then checks the vault itself and exits quietly if it is empty, so
        // console start-up never blocks on the keystore.
        let guard = Some(ConsoleGuard::start(&cfg, true));
        MeshCmd { cfg, keystore: None, guard }
    }

    fn ks(&mut self, env: &CommonEnv) -> &keystore::Keystore {
        if self.keystore.is_none() {
            self.keystore = Some(keystore::Keystore::new(&env.xns));
        }
        self.keystore.as_ref().unwrap()
    }

    fn vault_status(&mut self, env: &CommonEnv) -> String { vault_status(self.ks(env)) }

    fn guard_running(&self) -> bool { self.guard.as_ref().map(|g| g.running()).unwrap_or(false) }

    fn guard_line(&self) -> String {
        match self.guard.as_ref() {
            Some(g) => g.describe(),
            None => "guard off".to_string(),
        }
    }

    fn parse_lines(spec: &[&str]) -> Option<Vec<MeshLine>> {
        // "1 2 3" -> single pads; "0:8 1:9" -> drive:sense pairs (BIO pin numbers)
        let mut out = Vec::new();
        for t in spec {
            if let Some((a, b)) = t.split_once(':') {
                out.push(MeshLine::pair(a.parse().ok()?, b.parse().ok()?));
            } else {
                out.push(MeshLine::single(t.parse().ok()?));
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }

    fn fmt_round(k: u32, r: &MeshReport, state: &str) -> String {
        let mut s = format!("MESH {} seq={} mm={:03x} d=", k, r.seq, r.mismatch);
        for (i, d) in r.delays.iter().enumerate() {
            let e = if (r.edges >> i) & 1 != 0 { 'r' } else { 'f' };
            if *d >= DELAY_TIMEOUT {
                s.push_str("----");
            } else {
                write!(s, "{}", d).ok();
            }
            s.push(e);
            if i + 1 < r.delays.len() {
                s.push(',');
            }
        }
        write!(s, " {}", state).ok();
        s
    }
}

impl<'a> ShellCmdApi<'a> for MeshCmd {
    cmd_api!(mesh);

    fn process(&mut self, args: String, env: &mut CommonEnv) -> Result<Option<String>, xous::Error> {
        let mut ret = String::new();
        let helpstring = "mesh [lines <p|d:s>...] [tol <pct> <cycles> [pad]] [seal] [status] [arm] [disarm] [watch [rounds]] [scan [rounds]] [forget] [reboot]\n\
            arm: guard in the background (console stays free); a sealed vault is also guarded from boot\n\
            pins are BIO numbers: 0-15 = PB0-15, 16-31 = PC0-15";
        let tokens: Vec<&str> = args.split_whitespace().collect();
        match tokens.first().copied() {
            Some("lines") => match Self::parse_lines(&tokens[1..]) {
                Some(l) => {
                    self.cfg.lines = l;
                    write!(ret, "mesh lines = {:?}", self.cfg.lines).ok();
                    if self.guard_running() {
                        write!(ret, " (the running guard keeps its lines until `mesh disarm` + `mesh arm`)").ok();
                    }
                }
                None => {
                    write!(ret, "usage: mesh lines 1 2 3 (pads) | mesh lines 0:8 1:9 (loops)").ok();
                }
            },
            Some("tol") => {
                if let (Some(p), Some(a)) = (tokens.get(1), tokens.get(2)) {
                    self.cfg.rel_pct = p.parse().unwrap_or(self.cfg.rel_pct);
                    self.cfg.abs = a.parse().unwrap_or(self.cfg.abs);
                }
                if let Some(f) = tokens.get(3) {
                    self.cfg.pad_floor = f.parse().unwrap_or(self.cfg.pad_floor);
                }
                write!(
                    ret,
                    "tolerance: {}% or {} counts (edge-capture pad: {} counts), confirm {} rounds",
                    self.cfg.rel_pct, self.cfg.abs, self.cfg.pad_floor, self.cfg.confirm
                )
                    .ok();
            }
            Some("seal") => {
                let mut words = [0u32; 8];
                env.trng.fill_buf(&mut words).ok();
                let mut secret = [0u8; 32];
                for (i, w) in words.iter().enumerate() {
                    secret[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
                }
                self.ks(env).write_app_key(VAULT_SLOT, &secret).ok();
                write!(ret, "sealed a fresh TRNG secret into RRAM slot {}\n{}", VAULT_SLOT, self.vault_status(env))
                    .ok();
                if !self.guard_running() {
                    write!(ret, "\n`mesh arm` to guard it now; it is guarded from every boot while sealed").ok();
                }
            }
            Some("status") => {
                write!(ret, "{}\n{}", self.vault_status(env), self.guard_line()).ok();
            }
            Some("arm") => {
                if self.guard_running() {
                    write!(ret, "already armed\n{}", self.guard_line()).ok();
                } else {
                    if let Some(mut g) = self.guard.take() {
                        g.stop(); // reap the finished thread
                    }
                    let note = if vault_sealed(self.ks(env)) { "" } else { " (vault EMPTY: detections are logged only)" };
                    self.guard = Some(ConsoleGuard::start(&self.cfg, false));
                    write!(
                        ret,
                        "guard started on {:?}{}; it enrolls for ~1 s, then `mesh status` shows it armed",
                        self.cfg.lines, note
                    )
                    .ok();
                }
            }
            Some("disarm") => match self.guard.take() {
                Some(mut g) => {
                    g.stop();
                    write!(ret, "{}", g.describe()).ok();
                }
                None => {
                    write!(ret, "guard off").ok();
                }
            },
            Some("reboot") => {
                // SoC reboot; a Dabao comes back up in boot1 (UF2 drive + console),
                // which saves a trip to the RESET button when reflashing.
                match susres::Susres::new_without_hook(&env.xns) {
                    Ok(s) => {
                        log::info!("MESH rebooting SoC");
                        s.reboot(true).ok();
                    }
                    Err(e) => {
                        write!(ret, "couldn't reach susres: {:?}", e).ok();
                    }
                }
            }
            Some("forget") => {
                self.ks(env).write_app_key(LOG_SLOT, &[0u8; 32]).ok();
                write!(ret, "tamper log cleared").ok();
            }
            Some("scan") | Some("watch") if self.guard_running() => {
                write!(ret, "the guard holds the BIO mesh core; `mesh disarm` first\n{}", self.guard_line()).ok();
            }
            Some("scan") | Some("watch") => {
                let watch = tokens[0] == "watch";
                // Keep console traffic low: bursts of log lines followed by typing
                // have stalled the Dabao's USB console (echo stops mid-line).
                // `scan N v` prints every round; plain `scan` prints a summary.
                let verbose = tokens.get(2) == Some(&"v");
                let mut hist: Vec<Vec<u32>> = vec![Vec::new(); self.cfg.lines.len()];
                let mut mm_rounds = 0u32;
                // watch: min/max per line over each 50-round log window, so a
                // disturbance between logged rounds still shows up in the log
                let mut win_min: Vec<u32> = vec![u32::MAX; self.cfg.lines.len()];
                let mut win_max: Vec<u32> = vec![0; self.cfg.lines.len()];
                let rounds: u32 =
                    tokens.get(1).and_then(|t| t.parse().ok()).unwrap_or(if watch { WATCH_DEFAULT_ROUNDS } else { 50 });
                let mut mesh = match Mesh::new(&self.cfg.lines, self.cfg.settle, self.cfg.timeout) {
                    Ok(m) => m,
                    Err(e) => {
                        write!(ret, "mesh init failed: {:?}", e).ok();
                        return Ok(Some(ret));
                    }
                };
                log::info!(
                    "MESH start lines={:?} fclk={} settle={} timeout={} tol={}%/{}",
                    self.cfg.lines,
                    FCLK_HZ,
                    self.cfg.settle,
                    self.cfg.timeout,
                    self.cfg.rel_pct,
                    self.cfg.abs
                );
                if watch {
                    log::info!("MESH {}", self.vault_status(env));
                }
                let mut policy = Detector::new(&self.cfg);
                let mut k = 0u32;
                while k < rounds {
                    let challenge = match env.trng.get_u32() {
                        Ok(c) => c,
                        Err(e) => {
                            // never probe with a predictable word: fail secure
                            log::info!("MESH no challenge from TRNG: {:?}", e);
                            if watch && policy.armed() {
                                log::info!("MESH TAMPER reason=ChallengeFailed");
                                zeroize(self.ks(env), LINE_NONE, Reason::ChallengeFailed, k);
                            }
                            break;
                        }
                    };
                    let r = match mesh.round(challenge, std::time::Duration::from_millis(50)) {
                        Ok(r) => r,
                        Err(e) => {
                            // A pad timed by edge capture that never rises (shorted
                            // low) stalls the BIO: no report is itself a tamper.
                            log::info!("MESH no report from BIO: {:?}", e);
                            if watch && policy.armed() {
                                log::info!("MESH TAMPER reason=NoReport");
                                zeroize(self.ks(env), LINE_NONE, Reason::NoReport, k);
                            }
                            break;
                        }
                    };
                    let was_armed = policy.armed();
                    let findings = if watch { policy.observe(&r) } else { Vec::new() };
                    let confirmed = findings.iter().find(|f| f.confirmed);
                    let state = if !watch {
                        "scan".to_string()
                    } else if let Some(f) = confirmed {
                        format!("TAMPER line={} reason={:?}", f.line, f.reason)
                    } else if !findings.is_empty() {
                        format!("suspect {:?}", findings.iter().map(|f| (f.line, f.reason)).collect::<Vec<_>>())
                    } else if policy.armed() {
                        "armed".to_string()
                    } else {
                        "enrolling".to_string()
                    };
                    if !watch {
                        for (i, d) in r.delays.iter().enumerate() {
                            hist[i].push(*d);
                        }
                        if r.mismatch != 0 {
                            mm_rounds += 1;
                        }
                    }
                    for (i, d) in r.delays.iter().enumerate() {
                        win_min[i] = win_min[i].min(*d);
                        win_max[i] = win_max[i].max(*d);
                    }
                    if watch && k % 50 == 49 {
                        log::info!("MESH window {}..{} min={:?} max={:?}", k - 49, k, win_min, win_max);
                        win_min.iter_mut().for_each(|v| *v = u32::MAX);
                        win_max.iter_mut().for_each(|v| *v = 0);
                    }
                    let interesting = if watch {
                        !findings.is_empty() || (policy.armed() && !was_armed)
                    } else {
                        verbose
                    };
                    if interesting {
                        log::info!("{}", Self::fmt_round(k, &r, &state));
                    }
                    if policy.armed() && !was_armed {
                        log::info!("MESH armed baseline={:?}", policy.baseline().unwrap());
                    }
                    if let Some(f) = confirmed.copied() {
                        zeroize(self.ks(env), f.line, f.reason, k);
                        break;
                    }
                    k += 1;
                    env.ticktimer.sleep_ms(if watch { ROUND_MS } else { 5 }).ok();
                }
                if !watch {
                    for (i, h) in hist.iter_mut().enumerate() {
                        if h.is_empty() {
                            continue;
                        }
                        h.sort();
                        let ns = |c: u32| c as f32 * 1e9 / FCLK_HZ as f32;
                        writeln!(
                            ret,
                            "line {} {:?}: min {} med {} max {} cycles ({:.0}/{:.0}/{:.0} ns)",
                            i,
                            self.cfg.lines[i],
                            h[0],
                            h[h.len() / 2],
                            h[h.len() - 1],
                            ns(h[0]),
                            ns(h[h.len() / 2]),
                            ns(h[h.len() - 1])
                        )
                        .ok();
                    }
                    writeln!(ret, "static mismatches in {} rounds", mm_rounds).ok();
                }
                write!(ret, "mesh done after {} rounds", k).ok();
            }
            _ => {
                write!(ret, "{}", helpstring).ok();
            }
        }
        Ok(Some(ret))
    }
}
