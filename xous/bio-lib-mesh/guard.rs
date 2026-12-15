//! Tamper detector and background guard: the reusable half of the BIO tamper
//! mesh.
//!
//! [`Mesh`] (the driver) hands back raw per-round timing reports. This module
//! turns them into decisions:
//!
//! - [`Detector`] enrolls a timing fingerprint per line and flags each round
//!   (static mismatch, missing edge, slow edge = added capacitance such as a
//!   probe or finger, fast edge = a bypass). An anomaly must repeat on
//!   consecutive rounds to confirm, and the baseline slowly follows thermal
//!   drift on clean rounds. It mirrors `biomesh/sim/meshworld.py::Detector`.
//! - [`MeshGuard`] runs the probe loop in its own thread and reports through
//!   [`GuardHooks`]: you supply the challenge source (use the TRNG) and decide
//!   what a confirmed tamper does (wipe your keys). The guard stops after the
//!   first confirmed tamper.
//!
//! ```ignore
//! use bio_lib::c::mesh::*;
//!
//! struct Wallet { trng: Option<Trng>, keys: Option<MyKeyStore> }
//! impl GuardHooks for Wallet {
//!     // runs in the guard thread after `start_delay_ms`: open connections here
//!     fn start(&mut self) -> Result<(), String> {
//!         let xns = xous_names::XousNames::new().unwrap();
//!         self.trng = Some(Trng::new(&xns).map_err(|e| format!("{:?}", e))?);
//!         self.keys = Some(MyKeyStore::new(&xns));
//!         Ok(())
//!     }
//!     fn challenge(&mut self) -> Result<u32, String> {
//!         self.trng.as_ref().unwrap().get_u32().map_err(|e| format!("{:?}", e))
//!     }
//!     fn event(&mut self, ev: &GuardEvent) {
//!         if let GuardEvent::Tamper { .. } = ev {
//!             self.keys.as_ref().unwrap().wipe();
//!         }
//!     }
//! }
//!
//! let cfg = GuardConfig::new(vec![MeshLine::single(1), MeshLine::pair(2, 3)]);
//! let guard = MeshGuard::spawn(cfg, Wallet { trng: None, keys: None });
//! // ... later: guard.status(), guard.running(), guard.stop()
//! ```
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{DELAY_TIMEOUT, Mesh, MeshLine, MeshReport};

/// Why a line was flagged. The discriminants are stable (they are stored in
/// persistent tamper logs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Reason {
    /// the far end read back the wrong static level: cut, short to a rail, bridge
    StaticMismatch = 1,
    /// the edge never arrived within the timeout
    NoEdge = 2,
    /// the edge arrived late: added capacitance (probe, finger, extra wire)
    SlowEdge = 3,
    /// the edge arrived early: part of the loop bypassed
    FastEdge = 4,
    /// the BIO core stopped answering (e.g. a pad held low stalls edge capture)
    NoReport = 5,
    /// no fresh challenge (TRNG failure): the static check would be replayable,
    /// so the guard fails secure instead of probing with a predictable word
    ChallengeFailed = 6,
}

/// One flagged line in one round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub reason: Reason,
    /// true once the line has been flagged on `confirm` consecutive rounds
    pub confirmed: bool,
}

/// Wiring, timing and detector settings. [`GuardConfig::default`] is the
/// bare-Dabao setting validated on silicon: the PB1 pad, edge-captured.
#[derive(Debug, Clone)]
pub struct GuardConfig {
    /// BIO pin numbers: 0-15 = PB0-15, 16-31 = PC0-15. The first single-pin
    /// line is timed by hardware edge capture (it clocks the BIO quantum).
    pub lines: Vec<MeshLine>,
    /// fabric cycles (700 MHz) to let lines settle before the static read-back
    pub settle: u32,
    /// fabric cycles to wait for an edge before calling it missing
    pub timeout: u32,
    /// loops: an edge may move this many percent of its baseline...
    pub rel_pct: u32,
    /// ...or this many cycles, whichever is wider (must exceed one polling step)
    pub abs: u32,
    /// edge-captured pad: absolute band in cycles, no percentage
    pub pad_floor: u32,
    /// consecutive flagged rounds needed to confirm a tamper
    pub confirm: u32,
    /// rounds of samples per line before arming
    pub enroll: usize,
    /// pause between probe rounds (the BIO itself needs ~5 us per round)
    pub round_ms: usize,
    /// emit a [`GuardEvent::Heartbeat`] every this many rounds (0 = never)
    pub heartbeat_rounds: u32,
    /// wait this long in the guard thread before [`GuardHooks::start`]; use a
    /// few seconds when spawning at boot so other services can come up
    pub start_delay_ms: usize,
}

impl Default for GuardConfig {
    fn default() -> Self { Self::new(vec![MeshLine::single(1)]) }
}

impl GuardConfig {
    /// Defaults from the co-simulation sweep and silicon runs, on your lines.
    pub fn new(lines: Vec<MeshLine>) -> Self {
        GuardConfig {
            lines,
            settle: 1200,   // ~1.7 us
            timeout: 20_000, // ~29 us
            // +-10 % or 24 cycles (34 ns), as in biomesh/sim/attack_matrix.py
            rel_pct: 10,
            abs: 24,
            // the bare PB1 pad reads 52 +-1 and drifts slowly; a fingertip reads 56+
            pad_floor: 3,
            confirm: 2,
            enroll: 32,
            round_ms: 20,
            heartbeat_rounds: 3000,
            start_delay_ms: 0,
        }
    }
}

/// Enrollment + per-round classification. Feed it every [`MeshReport`].
pub struct Detector {
    enroll: usize,
    rel_pct: u32,
    floors: Vec<u32>,
    use_rel: Vec<bool>,
    confirm: u32,
    samples: Vec<[Vec<u32>; 2]>,
    base: Option<Vec<[u32; 2]>>,
    /// 64x the running mean (EWMA, alpha = 1/64), updated only on clean
    /// rounds: follows thermal drift, not a touch
    track: Vec<[u32; 2]>,
    strikes: Vec<u32>,
}

impl Detector {
    pub fn new(cfg: &GuardConfig) -> Self {
        let n = cfg.lines.len();
        let mut d = Detector {
            enroll: cfg.enroll,
            rel_pct: cfg.rel_pct,
            floors: vec![cfg.abs; n],
            use_rel: vec![true; n],
            confirm: cfg.confirm,
            samples: (0..n).map(|_| [Vec::new(), Vec::new()]).collect(),
            base: None,
            track: Vec::new(),
            strikes: vec![0; n],
        };
        // the first single-pin line is timed by hardware edge capture: no
        // sampling step, so an absolute band only
        if let Some(i) = cfg.lines.iter().position(|l| l.is_single()) {
            d.floors[i] = cfg.pad_floor;
            d.use_rel[i] = false;
        }
        d
    }

    /// true once the fingerprint is enrolled
    pub fn armed(&self) -> bool { self.base.is_some() }

    /// enrolled baseline per line, `[falling, rising]` edge, in cycles
    pub fn baseline(&self) -> Option<&[[u32; 2]]> { self.base.as_deref() }

    /// current drift-tracked rising-edge baseline per line, in cycles
    pub fn tracked(&self) -> Vec<u32> { self.track.iter().map(|t| (t[1] + 32) / 64).collect() }

    fn median(v: &[u32]) -> u32 {
        let mut s = v.to_vec();
        s.sort();
        s[s.len() / 2]
    }

    /// Classify one round. Empty while enrolling or when every line is clean.
    pub fn observe(&mut self, r: &MeshReport) -> Vec<Finding> {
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
                // the drift tracker starts at the enrolled baseline
                self.track = self.base.as_ref().unwrap().iter().map(|b| [b[0] * 64, b[1] * 64]).collect();
            }
            return Vec::new();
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
                Some(reason) => {
                    self.strikes[i] += 1;
                    out.push(Finding { line: i, reason, confirmed: self.strikes[i] >= self.confirm });
                }
                None => {
                    self.strikes[i] = 0;
                    let t = &mut self.track[i][e];
                    *t = *t - *t / 64 + d;
                }
            }
        }
        out
    }
}

/// What the guard reports, in the guard thread.
#[derive(Debug)]
pub enum GuardEvent<'a> {
    /// the mesh core is running and enrolling
    Started { lines: &'a [MeshLine] },
    /// enrollment done, now detecting
    Armed { round: u32, baseline: &'a [[u32; 2]] },
    /// anomalies that have not (yet) confirmed
    Suspect { round: u32, report: &'a MeshReport, findings: &'a [Finding] },
    /// per-line min/max delay over the last `heartbeat_rounds` rounds
    Heartbeat { round: u32, min: &'a [u32], max: &'a [u32], tracked: Vec<u32> },
    /// confirmed tamper: wipe now. `line` is None for [`Reason::NoReport`] and
    /// [`Reason::ChallengeFailed`]. The guard stops after this event.
    Tamper { round: u32, line: Option<usize>, reason: Reason, report: Option<&'a MeshReport> },
    /// the guard thread is exiting (disarmed, tampered, failed or refused to start)
    Stopped { round: u32, state: &'a str },
}

/// Your side of the guard. All methods run in the guard thread.
pub trait GuardHooks: Send + 'static {
    /// Called once after `start_delay_ms`, before the mesh is claimed. Open
    /// service connections here (at boot they may not exist earlier). Return
    /// `Err(state)` to exit without arming, e.g. when there is nothing to guard.
    fn start(&mut self) -> Result<(), String> { Ok(()) }
    /// A fresh challenge word per round. Use the TRNG: a predictable challenge
    /// lets a recorded response be replayed into a cut line. An `Err` stops the
    /// guard; once armed it is reported as a `Tamper` with
    /// [`Reason::ChallengeFailed`] (fail secure).
    fn challenge(&mut self) -> Result<u32, String>;
    /// Every [`GuardEvent`]. Act on `Tamper`; the rest is for logging/UI.
    fn event(&mut self, ev: &GuardEvent);
}

/// Snapshot of a guard, for status displays.
#[derive(Debug, Clone, Default)]
pub struct GuardStatus {
    pub running: bool,
    /// "starting", "enrolling", "armed", or why it stopped
    pub state: String,
    pub rounds: u32,
    pub armed_at: Option<u32>,
    pub baseline: Option<Vec<[u32; 2]>>,
    /// per line, over all armed rounds
    pub min: Vec<u32>,
    pub max: Vec<u32>,
    /// single-round anomalies that did not confirm
    pub suspects: u32,
}

/// A running guard. Dropping it stops the thread and releases the BIO core.
pub struct MeshGuard {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<GuardStatus>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MeshGuard {
    /// Start guarding in a new thread. The guard claims one BIO core and
    /// FIFOs 2/3 (see [`Mesh`]); only one guard or `Mesh` can run at a time.
    pub fn spawn<H: GuardHooks>(cfg: GuardConfig, hooks: H) -> MeshGuard {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(GuardStatus {
            running: true,
            state: "starting".to_string(),
            ..Default::default()
        }));
        let handle = std::thread::spawn({
            let stop = stop.clone();
            let status = status.clone();
            move || run(cfg, hooks, stop, status)
        });
        MeshGuard { stop, status, handle: Some(handle) }
    }

    pub fn running(&self) -> bool { self.status.lock().map(|s| s.running).unwrap_or(false) }

    pub fn status(&self) -> GuardStatus { self.status.lock().map(|s| s.clone()).unwrap_or_default() }

    /// Disarm and wait for the thread to exit (at most one round).
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            h.join().ok();
        }
    }
}

impl Drop for MeshGuard {
    fn drop(&mut self) { self.stop(); }
}

fn run<H: GuardHooks>(cfg: GuardConfig, mut hooks: H, stop: Arc<AtomicBool>, status: Arc<Mutex<GuardStatus>>) {
    let set = |f: &mut dyn FnMut(&mut GuardStatus)| {
        if let Ok(mut s) = status.lock() {
            f(&mut s)
        }
    };
    let finish = |hooks: &mut H, round: u32, state: String| {
        hooks.event(&GuardEvent::Stopped { round, state: &state });
        if let Ok(mut s) = status.lock() {
            s.running = false;
            s.state = state;
        }
    };
    let tt = ticktimer::Ticktimer::new().unwrap();
    if cfg.start_delay_ms > 0 {
        tt.sleep_ms(cfg.start_delay_ms).ok();
    }
    if let Err(state) = hooks.start() {
        finish(&mut hooks, 0, state);
        return;
    }
    let mut mesh = match Mesh::new(&cfg.lines, cfg.settle, cfg.timeout) {
        Ok(m) => m,
        Err(e) => {
            finish(&mut hooks, 0, format!("mesh init failed: {:?}", e));
            return;
        }
    };
    let n = cfg.lines.len();
    let mut det = Detector::new(&cfg);
    hooks.event(&GuardEvent::Started { lines: &cfg.lines });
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
            finish(&mut hooks, k, "disarmed".to_string());
            return;
        }
        let challenge = match hooks.challenge() {
            Ok(c) => c,
            Err(e) => {
                if det.armed() {
                    hooks.event(&GuardEvent::Tamper {
                        round: k,
                        line: None,
                        reason: Reason::ChallengeFailed,
                        report: None,
                    });
                    finish(&mut hooks, k, format!("TAMPER ChallengeFailed at round {} ({})", k, e));
                } else {
                    finish(&mut hooks, k, format!("no challenge during enrollment: {}", e));
                }
                return;
            }
        };
        let r = match mesh.round(challenge, Duration::from_millis(50)) {
            Ok(r) => r,
            Err(e) => {
                // a pad that never rises (shorted low) stalls the BIO: no report is itself a tamper
                if det.armed() {
                    hooks.event(&GuardEvent::Tamper { round: k, line: None, reason: Reason::NoReport, report: None });
                    finish(&mut hooks, k, format!("TAMPER NoReport at round {} ({:?})", k, e));
                } else {
                    finish(&mut hooks, k, format!("BIO stopped reporting during enrollment: {:?}", e));
                }
                return;
            }
        };
        let was_armed = det.armed();
        let findings = det.observe(&r);
        let confirmed = findings.iter().find(|f| f.confirmed).copied();
        if det.armed() && !was_armed {
            hooks.event(&GuardEvent::Armed { round: k, baseline: det.baseline().unwrap() });
        }
        if !findings.is_empty() && confirmed.is_none() {
            hooks.event(&GuardEvent::Suspect { round: k, report: &r, findings: &findings });
        }
        for (i, d) in r.delays.iter().enumerate() {
            win_min[i] = win_min[i].min(*d);
            win_max[i] = win_max[i].max(*d);
        }
        set(&mut |s| {
            s.rounds = k + 1;
            if det.armed() {
                if s.armed_at.is_none() {
                    s.armed_at = Some(k);
                    s.baseline = det.baseline().map(|b| b.to_vec());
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
        if cfg.heartbeat_rounds > 0 && k % cfg.heartbeat_rounds == cfg.heartbeat_rounds - 1 {
            hooks.event(&GuardEvent::Heartbeat { round: k + 1, min: &win_min, max: &win_max, tracked: det.tracked() });
            win_min.iter_mut().for_each(|v| *v = u32::MAX);
            win_max.iter_mut().for_each(|v| *v = 0);
        }
        if let Some(f) = confirmed {
            hooks.event(&GuardEvent::Tamper { round: k, line: Some(f.line), reason: f.reason, report: Some(&r) });
            finish(&mut hooks, k, format!("TAMPER line={} reason={:?} at round {}", f.line, f.reason, k));
            return;
        }
        k = k.wrapping_add(1);
        tt.sleep_ms(cfg.round_ms).ok();
    }
}
