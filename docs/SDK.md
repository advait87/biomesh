# Using the tamper mesh in your own Xous app

The mesh is a library, not just a console command. Any Xous app on a Baochip
(a signer, an HSM, a password vault) can put its own secrets behind it: you
choose the lines and decide what a confirmed tamper does. The `mesh` console
command in this repo is one user of exactly this API.

Everything lives in `bio-lib` (xous-core `libs/bio-lib/src/c/mesh/`, readable
copy in [`xous/bio-lib-mesh/`](../xous/bio-lib-mesh/)), enabled with the
`c-mesh` feature:

```toml
# your app's Cargo.toml (inside a xous-core checkout with patches/xous-core applied)
bio-lib = { path = "../../libs/bio-lib", features = ["c-mesh"] }
```

## Three layers

| layer | type | use it when |
|---|---|---|
| guard | `MeshGuard` + your `GuardHooks` | you want "wipe my keys on tamper" in a background thread (most apps) |
| detector | `Detector` + `GuardConfig` | you run your own loop but want the validated enroll / band / 2-strike logic |
| driver | `Mesh` | you want raw per-round reports (mismatch mask, edge delay per line) |

## The guard in 30 lines

```rust
use bio_lib::c::mesh::*;

struct MyHooks {
    trng: Option<bao1x_hal_service::trng::Trng>,
    keys: Option<MyKeyStore>,
}

impl GuardHooks for MyHooks {
    // Runs in the guard thread after `start_delay_ms`. Open connections here:
    // at boot, other services may not be up yet. Err(..) = don't arm.
    fn start(&mut self) -> Result<(), String> {
        let xns = xous_names::XousNames::new().map_err(|e| format!("{:?}", e))?;
        self.trng = Some(bao1x_hal_service::trng::Trng::new(&xns).map_err(|e| format!("{:?}", e))?);
        self.keys = Some(MyKeyStore::new(&xns));
        Ok(())
    }

    // A fresh word per round. Use the TRNG: a predictable challenge lets a
    // recorded response be replayed into a cut line. Never substitute a
    // constant on failure: return Err and the guard fails secure.
    fn challenge(&mut self) -> Result<u32, String> {
        self.trng.as_ref().unwrap().get_u32().map_err(|e| format!("{:?}", e))
    }

    fn event(&mut self, ev: &GuardEvent) {
        match ev {
            GuardEvent::Tamper { line, reason, .. } => {
                self.keys.as_ref().unwrap().wipe(); // wipe first, then record
                log::warn!("tamper on line {:?}: {:?}", line, reason);
            }
            GuardEvent::Armed { baseline, .. } => log::info!("mesh armed, baseline {:?}", baseline),
            _ => {}
        }
    }
}

// PB1 pad (edge capture) + a wire loop driven on PB2, sensed on PB3
let mut cfg = GuardConfig::new(vec![MeshLine::single(1), MeshLine::pair(2, 3)]);
cfg.start_delay_ms = 3000; // spawned at boot: let the system settle
let guard = MeshGuard::spawn(cfg, MyHooks { trng: None, keys: None });

guard.status();   // GuardStatus { running, state, rounds, baseline, min, max, suspects, .. }
guard.running();  // false after a confirmed tamper (the guard stops itself)
drop(guard);      // or guard.stop(): disarms and releases the BIO core
```

The console's version is `VaultHooks` in
[`xous/dabao-console/mesh.rs`](../xous/dabao-console/mesh.rs): it wipes RRAM
app-key slot 200 through the keystore process and appends to a tamper log in
slot 201.

## Events

| event | when | typical action |
|---|---|---|
| `Started { lines }` | mesh core claimed, enrolling | log |
| `Armed { round, baseline }` | fingerprint enrolled (~32 rounds) | log / UI |
| `Suspect { round, report, findings }` | anomaly that has not confirmed | log |
| `Heartbeat { round, min, max, tracked }` | every `heartbeat_rounds` | log (soak evidence) |
| `Tamper { round, line, reason, report }` | confirmed: same line flagged on `confirm` consecutive rounds; or, with `line: None`, the BIO stopped answering (`NoReport`) or `challenge()` failed while armed (`ChallengeFailed`) | **wipe** |
| `Stopped { round, state }` | thread exits: disarmed, tampered, init failed, or `start` returned `Err` | log |

`Reason` values are stable (`StaticMismatch = 1`, `NoEdge = 2`, `SlowEdge = 3`,
`FastEdge = 4`, `NoReport = 5`, `ChallengeFailed = 6`), so you can store them
in a persistent log.

**Verify the wipe.** Read the secret back after overwriting it and report a
failure loudly; the console's `zeroize` retries the write and logs
`ZEROIZE FAILED` if the slot does not read back empty.

## Configuration

`GuardConfig::new(lines)` gives the settings validated in co-simulation and on
silicon; `GuardConfig::default()` is the bare-board PB1 pad.

| field | default | meaning |
|---|---|---|
| `lines` | `[single(1)]` | BIO pins: 0–15 = PB0–15, 16–31 = PC0–15. `single(p)`: a pad / trace / foil. `pair(d, s)`: a wire loop. The first single-pin line gets hardware edge capture. Max 8 pins. |
| `rel_pct`, `abs` | 10 %, 24 cycles | loop band: whichever is wider |
| `pad_floor` | 3 cycles | edge-captured pad band (absolute) |
| `confirm` | 2 | consecutive flagged rounds to confirm |
| `enroll` | 32 | rounds of samples before arming |
| `round_ms` | 20 | pause between rounds (detection latency ≈ `confirm × round_ms`) |
| `heartbeat_rounds` | 3000 | heartbeat event period (0 = off) |
| `start_delay_ms` | 0 | delay before `start()`; use ~3000 when spawning at boot |
| `settle`, `timeout` | 1200, 20000 cycles | static settle time and edge timeout (700 MHz cycles) |

Before choosing tolerances for new wiring, look at it with `mesh lines ...`
then `mesh scan 200` on the console: you want 0 static mismatches and a tight
min/med/max per line.

## Rules of the road

- **One mesh at a time.** The guard claims one BIO core and FIFOs 2/3
  (FIFO0 stays free for dabao-console's BIO loader), and they are shared
  queues: run one `MeshGuard` or `Mesh` per system. The console, for example,
  refuses `mesh scan` / `mesh watch` while its guard runs.
- **Pins to avoid on a Dabao:** PB13/PB14 (console UART), PC13 (USB), and
  never wire anything to RUN.
- **Shorts and bridges need series resistors** (10 kΩ per loop) if you want to
  demonstrate them; a bare wire from a driven pin to a rail fights the driver.
- **Wipe in your own process.** The guard only decides. Keep the secret
  behind an isolated service (as the console does with the keystore) so the
  thing that is told to wipe is not the thing an attacker is poking.
- **Windows:** the guard is not running during `start_delay_ms` after boot,
  and detection latency is `confirm × round_ms` (~40 ms by default; the BIO
  itself needs ~5 µs per round).

## Not done yet

- A Xous *service* with an IPC API (so several processes can subscribe to
  one mesh) instead of a library linked into one process.
- Reading the on-die mesh status alongside the off-chip one.
- Persisting mesh line configuration across reboots.
