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
//! The policy mirrors `biomesh/sim/meshworld.py::Detector` so the same logic
//! is exercised against the BIO RTL co-simulation.
use core::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bio_lib::c::mesh::{DELAY_TIMEOUT, FCLK_HZ, Mesh, MeshLine, MeshReport};

use crate::{CommonEnv, ShellCmdApi};

const VAULT_SLOT: usize = 200;
const LOG_SLOT: usize = 201;
const LOG_MAGIC: u32 = 0x4D45_5348; // "MESH"

const DEFAULT_SETTLE: u32 = 1200; // ~1.7 us
/// `watch` with no count runs ~2-3 minutes; the console reads no input while it
/// runs, so an endless default would need a RESET to get the prompt back.
const WATCH_DEFAULT_ROUNDS: u32 = 6000;
const DEFAULT_TIMEOUT: u32 = 20_000; // ~29 us
/// bare-board default: the PB1 pad (BIO pin 1), timed by hardware edge capture.
/// Add loops with `mesh lines 1 0:8 3:9` (the first single pin gets edge capture;
/// further single pins are polled, which is coarse on silicon: ~21 cycles/sample).
const DEFAULT_LINES: [MeshLine; 1] = [MeshLine { drive: 1, sense: 1 }];
/// probe round pacing, ms (the BIO itself needs ~5 us per round)
const ROUND_MS: usize = 20;
/// guard: one heartbeat log line per this many rounds (~1 min), to keep the
/// USB console quiet while someone is typing
const HEARTBEAT_ROUNDS: u32 = 3000;
/// guard at boot: let USB, keystore and the HAL settle before enrolling
const BOOT_ARM_DELAY_MS: usize = 3000;

struct Policy {
    enroll: usize,
    rel_pct: u32,
    abs: u32,
    /// per-line floor override: lines timed by hardware edge capture have no
    /// sampling step (+-1 count), so they get a much tighter floor
    floors: Vec<u32>,
    /// per-line: apply the relative band? Edge-captured pads use the floor only.
    use_rel: Vec<bool>,
    confirm: u32,
    samples: Vec<[Vec<u32>; 2]>,
    base: Option<Vec<[u32; 2]>>,
    /// slow baseline tracker, 64x the running mean (EWMA, alpha = 1/64), updated
    /// only on clean rounds: follows thermal drift, not a touch
    track: Vec<[u32; 2]>,
    strikes: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Reason {
    StaticMismatch = 1,
    NoEdge = 2,
    SlowEdge = 3,
    FastEdge = 4,
}

impl Policy {
    fn new(n: usize, enroll: usize, rel_pct: u32, abs: u32, confirm: u32) -> Self {
        Policy {
            enroll,
            rel_pct,
            abs,
            floors: vec![abs; n],
            use_rel: vec![true; n],
            track: vec![[0, 0]; n],
            confirm,
            samples: (0..n).map(|_| [Vec::new(), Vec::new()]).collect(),
            base: None,
            strikes: vec![0; n],
        }
    }

    fn armed(&self) -> bool { self.base.is_some() }

    fn median(v: &[u32]) -> u32 {
        let mut s = v.to_vec();
        s.sort();
        s[s.len() / 2]
    }

    /// Returns (line, reason, confirmed) for each suspicious line.
    fn observe(&mut self, r: &MeshReport) -> Vec<(usize, Reason, bool)> {
        let n = self.samples.len();
        if self.base.is_none() {
            for i in 0..n {
                let e = ((r.edges >> i) & 1) as usize;
                if r.delays[i] < DELAY_TIMEOUT {
                    self.samples[i][e].push(r.delays[i]);
                }
            }
            let total: usize = self.samples.iter().map(|s| s[0].len() + s[1].len()).sum();
            if self.samples.iter().all(|s| s[0].len() + s[1].len() >= 3) && total >= self.enroll * n {
                self.base = Some(
                    self.samples
                        .iter()
                        .map(|s| {
                            let all: Vec<u32> = s[0].iter().chain(s[1].iter()).copied().collect();
                            let pick =
                                |e: usize| if s[e].len() >= 3 { Self::median(&s[e]) } else { Self::median(&all) };
                            [pick(0), pick(1)]
                        })
                        .collect(),
                );
            }
            return Vec::new();
        }
        if self.track[0] == [0, 0] {
            let base = self.base.as_ref().unwrap();
            for i in 0..n {
                self.track[i] = [base[i][0] * 64, base[i][1] * 64];
            }
        }
        let mut out = Vec::new();
        for i in 0..n {
            let e = ((r.edges >> i) & 1) as usize;
            let d = r.delays[i];
            let b = (self.track[i][e] + 32) / 64;
            let rel = if self.use_rel[i] { b * self.rel_pct / 100 } else { 0 };
            let slack = core::cmp::max(rel, self.floors[i]);
            let reason = if (r.mismatch >> i) & 1 != 0 {
                Some(Reason::StaticMismatch)
            } else if d >= DELAY_TIMEOUT {
                Some(Reason::NoEdge)
            } else if d > b + slack {
                Some(Reason::SlowEdge)
            } else if d + slack < b {
                Some(Reason::FastEdge)
            } else {
                None
            };
            match reason {
                Some(why) => {
                    self.strikes[i] += 1;
                    out.push((i, why, self.strikes[i] >= self.confirm));
                }
                None => {
                    self.strikes[i] = 0;
                    // clean round: let the baseline follow slow drift
                    let t = &mut self.track[i][e];
                    *t = *t - *t / 64 + d;
                }
            }
        }
        out
    }
}

/// Detector + wiring configuration, shared by `scan`, `watch` and the guard.
#[derive(Clone)]
struct MeshConfig {
    lines: Vec<MeshLine>,
    settle: u32,
    timeout: u32,
    rel_pct: u32,
    abs: u32,
    pad_floor: u32,
    confirm: u32,
    enroll: usize,
}

impl MeshConfig {
    fn policy(&self) -> Policy {
        let mut policy = Policy::new(self.lines.len(), self.enroll, self.rel_pct, self.abs, self.confirm);
        // the first single-pin line is timed by hardware edge capture (see the driver)
        if let Some(i) = self.lines.iter().position(|l| l.is_single()) {
            policy.floors[i] = self.pad_floor;
            policy.use_rel[i] = false;
        }
        policy
    }
}

fn fingerprint(data: &[u8; 32]) -> u32 {
    // FNV-1a: enough to show "same secret / different secret / gone"
    let mut h: u32 = 0x811c_9dc5;
    for b in data {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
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

fn zeroize(ks: &keystore::Keystore, line: usize, why: Reason, round: u32) {
    // overwrite the secret first, then record the evidence
    ks.write_app_key(VAULT_SLOT, &[0u8; 32]).ok();
    let old = ks.read_app_key(LOG_SLOT).unwrap_or([0u8; 32]);
    let magic = u32::from_le_bytes(old[0..4].try_into().unwrap());
    let count = if magic == LOG_MAGIC { u32::from_le_bytes(old[4..8].try_into().unwrap()) } else { 0 };
    let mut log = [0u8; 32];
    log[0..4].copy_from_slice(&LOG_MAGIC.to_le_bytes());
    log[4..8].copy_from_slice(&(count + 1).to_le_bytes());
    log[8] = line as u8;
    log[9] = why as u8;
    log[12..16].copy_from_slice(&round.to_le_bytes());
    ks.write_app_key(LOG_SLOT, &log).ok();
}

/// What the guard thread publishes for `mesh status`.
#[derive(Clone, Default)]
struct GuardStatus {
    running: bool,
    from_boot: bool,
    state: String,
    rounds: u32,
    armed_at: Option<u32>,
    baseline: Option<Vec<[u32; 2]>>,
    /// per line, over all armed rounds
    min: Vec<u32>,
    max: Vec<u32>,
    /// single-round anomalies that did not confirm
    suspects: u32,
}

struct Guard {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<GuardStatus>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Guard {
    fn running(&self) -> bool { self.status.lock().map(|s| s.running).unwrap_or(false) }

    fn start(cfg: MeshConfig, from_boot: bool) -> Guard {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(GuardStatus {
            running: true,
            from_boot,
            state: "starting".to_string(),
            ..Default::default()
        }));
        let handle = std::thread::spawn({
            let stop = stop.clone();
            let status = status.clone();
            move || guard_thread(cfg, from_boot, stop, status)
        });
        Guard { stop, status, handle: Some(handle) }
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            h.join().ok();
        }
    }

    fn describe(&self) -> String {
        let s = match self.status.lock() {
            Ok(s) => s.clone(),
            Err(_) => return "guard: status unavailable".to_string(),
        };
        let mut out = format!(
            "guard {} ({}) round {}",
            if s.running { "RUNNING" } else { "STOPPED" },
            s.state,
            s.rounds
        );
        if s.from_boot {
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

/// The background watch loop. It owns its own connections (TRNG, ticktimer,
/// keystore) and its own `Mesh`, so it never touches the console's state.
fn guard_thread(cfg: MeshConfig, from_boot: bool, stop: Arc<AtomicBool>, status: Arc<Mutex<GuardStatus>>) {
    let set = |f: &mut dyn FnMut(&mut GuardStatus)| {
        if let Ok(mut s) = status.lock() {
            f(&mut s)
        }
    };
    let finish = |state: String| {
        if let Ok(mut s) = status.lock() {
            s.running = false;
            s.state = state;
        }
    };
    let xns = xous_names::XousNames::new().unwrap();
    let tt = ticktimer::Ticktimer::new().unwrap();
    let ks = keystore::Keystore::new(&xns);
    let trng = match bao1x_hal_service::trng::Trng::new(&xns) {
        Ok(t) => t,
        Err(e) => {
            finish(format!("no TRNG: {:?}", e));
            return;
        }
    };
    if from_boot {
        tt.sleep_ms(BOOT_ARM_DELAY_MS).ok();
        if !vault_sealed(&ks) {
            finish("idle: vault empty at boot".to_string());
            return;
        }
    }
    let mut mesh = match Mesh::new(&cfg.lines, cfg.settle, cfg.timeout) {
        Ok(m) => m,
        Err(e) => {
            log::info!("MESH guard: mesh init failed: {:?}", e);
            finish(format!("mesh init failed: {:?}", e));
            return;
        }
    };
    let n = cfg.lines.len();
    let mut policy = cfg.policy();
    log::info!(
        "MESH guard start{} lines={:?} tol={}%/{} pad={} | {}",
        if from_boot { " (boot)" } else { "" },
        cfg.lines,
        cfg.rel_pct,
        cfg.abs,
        cfg.pad_floor,
        vault_status(&ks)
    );
    set(&mut |s| {
        s.state = "enrolling".to_string();
        s.min = vec![u32::MAX; n];
        s.max = vec![0; n];
    });
    let mut win_min = vec![u32::MAX; n];
    let mut win_max = vec![0u32; n];
    let mut k = 0u32;
    loop {
        if stop.load(Ordering::SeqCst) {
            log::info!("MESH guard disarmed after {} rounds", k);
            finish("disarmed".to_string());
            return;
        }
        let challenge = trng.get_u32().unwrap_or(0);
        let r = match mesh.round(challenge, std::time::Duration::from_millis(50)) {
            Ok(r) => r,
            Err(e) => {
                // a pad that never rises (shorted low) stalls the BIO: no report is itself a tamper
                log::info!("MESH guard: no report from BIO: {:?}", e);
                if policy.armed() {
                    zeroize(&ks, 0xFF, Reason::NoEdge, k);
                    log::info!("MESH TAMPER reason=NoReport");
                    log::info!("MESH ZEROIZED {}", vault_status(&ks));
                    finish(format!("TAMPER NoReport at round {}", k));
                } else {
                    finish(format!("BIO stopped reporting during enrollment: {:?}", e));
                }
                return;
            }
        };
        let was_armed = policy.armed();
        let findings = policy.observe(&r);
        let confirmed = findings.iter().find(|f| f.2).copied();
        if policy.armed() && !was_armed {
            log::info!("MESH guard armed at round {} baseline={:?}", k, policy.base.as_ref().unwrap());
        }
        if !findings.is_empty() {
            let state = match confirmed {
                Some((line, why, _)) => format!("TAMPER line={} reason={:?}", line, why),
                None => format!("suspect {:?}", findings.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>()),
            };
            log::info!("{}", MeshCmd::fmt_round(k, &r, &state));
        }
        for (i, d) in r.delays.iter().enumerate() {
            win_min[i] = win_min[i].min(*d);
            win_max[i] = win_max[i].max(*d);
        }
        set(&mut |s| {
            s.rounds = k + 1;
            if policy.armed() {
                if s.armed_at.is_none() {
                    s.armed_at = Some(k);
                    s.baseline = policy.base.clone();
                    s.state = "armed".to_string();
                }
                for (i, d) in r.delays.iter().enumerate() {
                    s.min[i] = s.min[i].min(*d);
                    s.max[i] = s.max[i].max(*d);
                }
                if !findings.is_empty() && confirmed.is_none() {
                    s.suspects += 1;
                }
            }
        });
        if k % HEARTBEAT_ROUNDS == HEARTBEAT_ROUNDS - 1 {
            let track: Vec<u32> = policy.track.iter().map(|t| (t[1] + 32) / 64).collect();
            log::info!(
                "MESH guard round {} window min={:?} max={:?} tracked={:?}",
                k + 1,
                win_min,
                win_max,
                track
            );
            win_min.iter_mut().for_each(|v| *v = u32::MAX);
            win_max.iter_mut().for_each(|v| *v = 0);
        }
        if let Some((line, why, _)) = confirmed {
            zeroize(&ks, line, why, k);
            log::info!("MESH ZEROIZED {}", vault_status(&ks));
            finish(format!("TAMPER line={} reason={:?} at round {}", line, why, k));
            return;
        }
        k = k.wrapping_add(1);
        tt.sleep_ms(ROUND_MS).ok();
    }
}

pub struct MeshCmd {
    cfg: MeshConfig,
    keystore: Option<keystore::Keystore>,
    guard: Option<Guard>,
}

impl MeshCmd {
    pub fn new() -> Self {
        let cfg = MeshConfig {
            lines: DEFAULT_LINES.to_vec(),
            settle: DEFAULT_SETTLE,
            timeout: DEFAULT_TIMEOUT,
            // same band as sim/attack_matrix.py: +-10 % or 24 cycles (34 ns), whichever is
            // wider. The floor must exceed one polling step, or an edge sitting on a
            // sample boundary flips between adjacent samples and false-alarms.
            rel_pct: 10,
            abs: 24,
            // edge-captured pads: absolute rule, no percentage. On silicon the bare
            // PB1 pad read 52 +-1, drifting to 54 over 7 minutes (tracked); a
            // fingertip read 56-302.
            pad_floor: 3,
            confirm: 2,
            enroll: 32,
        };
        // A sealed vault is guarded from boot. The thread waits for the system to
        // settle, then checks the vault itself and exits quietly if it is empty, so
        // console start-up never blocks on the keystore.
        let guard = Some(Guard::start(cfg.clone(), true));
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
                    self.guard = Some(Guard::start(self.cfg.clone(), false));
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
                let mut policy = self.cfg.policy();
                let mut k = 0u32;
                while k < rounds {
                    let challenge = env.trng.get_u32().unwrap_or(0);
                    let r = match mesh.round(challenge, std::time::Duration::from_millis(50)) {
                        Ok(r) => r,
                        Err(e) => {
                            // A pad timed by edge capture that never rises (shorted
                            // low) stalls the BIO: no report is itself a tamper.
                            log::info!("MESH no report from BIO: {:?}", e);
                            if watch && policy.armed() {
                                zeroize(self.ks(env), 0xFF, Reason::NoEdge, k);
                                log::info!("MESH TAMPER reason=NoReport");
                                log::info!("MESH ZEROIZED {}", self.vault_status(env));
                            }
                            break;
                        }
                    };
                    let was_armed = policy.armed();
                    let findings = if watch { policy.observe(&r) } else { Vec::new() };
                    let confirmed = findings.iter().find(|f| f.2);
                    let state = if !watch {
                        "scan".to_string()
                    } else if let Some((line, why, _)) = confirmed {
                        format!("TAMPER line={} reason={:?}", line, why)
                    } else if !findings.is_empty() {
                        format!("suspect {:?}", findings.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>())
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
                        log::info!("MESH armed baseline={:?}", policy.base.as_ref().unwrap());
                    }
                    if let Some((line, why, _)) = confirmed.copied() {
                        zeroize(self.ks(env), line, why, k);
                        log::info!("MESH ZEROIZED {}", self.vault_status(env));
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
