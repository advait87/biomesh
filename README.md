# BIO Tamper Mesh

**An active tamper mesh for the Baochip-1x, built from its open I/O co-processor, and a Rust SDK that puts any Xous app's keys behind it.**

[![tests](https://github.com/advait87/biomesh/actions/workflows/tests.yml/badge.svg)](https://github.com/advait87/biomesh/actions/workflows/tests.yml)
[![license: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![firmware: v1.0](https://img.shields.io/badge/firmware-v1.0-c9a24a)](https://github.com/advait87/biomesh/releases/tag/v1.0)

**Video (3:30, opens with a live demo on a Dabao):** https://www.youtube.com/watch?v=ex_CTq7LG-4 ·
**Rust SDK:** [put your keys behind the mesh](#put-your-keys-behind-the-mesh-the-rust-sdk) ([guide](docs/SDK.md))

<p align="center"><img src="docs/assets/live-demo.gif" width="560" alt="Live on a Dabao: a fingertip on the PB1 pad trips the guard and the secret in RRAM is zeroized"><br>
<sub>Unedited footage of a Dabao: the guard armed itself at boot, a fingertip on PB1 + GND, TAMPER, ZEROIZED.</sub></p>

Secure elements and HSMs wrap their keys in an *active mesh*: wires that are
constantly probed, so cutting, shorting or probing them wipes the keys. The
Baochip-1x has one on the die. This project extends that idea **off the die**,
to the board or the enclosure, using the BIO: four open-source RISC-V cores
that sit directly on the GPIO pins and count time in 700 MHz fabric cycles.

- A BIO core drives a **fresh random challenge** (TRNG-seeded) onto every mesh wire each
  round and checks that each far end reads it back. A cut, a short to a rail,
  a bridge between wires, or a recorded signal replayed into a cut wire all
  break the challenge, and they can't be pre-recorded or predicted.
- The same core then **times every wire's edge** against its free-running
  700 MHz counter. That RC delay is a physical fingerprint of the wire: a
  scope probe or finger *adds* capacitance (slower), a bypass jumper *removes*
  most of the loop (faster), a cut never arrives. Bare pads are timed by
  hardware edge capture: the pad itself clocks the BIO core's quantum, so the
  edge is timestamped to within a count, with no polling.
- On the main CPU, a guard from the **Rust SDK** (below) enrolls the fingerprint
  and runs as a **background thread, armed automatically at every boot while a secret
  is sealed** (the console stays free). On a confirmed anomaly, or if the BIO
  core goes silent, it **zeroizes a secret sealed in RRAM** (keystore
  app-key slot 200, owned by the separate keystore process) and records the
  event in a tamper log that survives reboot (slot 201).

The whole BIO program is under 1 KB of C. The same binary runs on the chip and
in [bio-sim](https://github.com/baochip/bio-sim) against the Baochip's own RTL.

## Put your keys behind the mesh: the Rust SDK

**The mesh is a library, not just a demo.** The detector and the background
guard are part of xous-core's `bio-lib` (`bio_lib::c::mesh`), so any Xous app
that holds a secret (a signer, an HSM, a password vault, a wallet) can protect
it with the same code that runs in the video. Choose the lines, write three
hooks, spawn the guard:

```rust
use bao1x_hal_service::trng::Trng;
use bio_lib::c::mesh::*;

// MyKeyStore: wherever your app keeps its secret
struct MyHooks { trng: Option<Trng>, keys: Option<MyKeyStore> }

impl GuardHooks for MyHooks {
    // In the guard thread, after the boot delay: open your service connections.
    fn start(&mut self) -> Result<(), String> {
        let xns = xous_names::XousNames::new().map_err(|e| format!("{:?}", e))?;
        self.trng = Some(Trng::new(&xns).map_err(|e| format!("{:?}", e))?);
        self.keys = Some(MyKeyStore::new(&xns));
        Ok(())
    }
    // A fresh TRNG word every round. An Err fails secure.
    fn challenge(&mut self) -> Result<u32, String> {
        self.trng.as_ref().unwrap().get_u32().map_err(|e| format!("{:?}", e))
    }
    // A confirmed tamper: wipe your own keys.
    fn event(&mut self, ev: &GuardEvent) {
        if let GuardEvent::Tamper { .. } = ev {
            self.keys.as_ref().unwrap().wipe();
        }
    }
}

let mut cfg = GuardConfig::new(vec![MeshLine::single(1), MeshLine::pair(2, 3)]);
cfg.start_delay_ms = 3000; // spawned at boot
let guard = MeshGuard::spawn(cfg, MyHooks { trng: None, keys: None });
```

- **The SDK does the hard part:** it claims a BIO core and loads the mesh
  program, sends a TRNG challenge every round, enrolls the timing fingerprint,
  applies tolerances validated in co-simulation and on silicon, confirms on two
  rounds, tracks thermal drift, fails secure when the BIO core goes silent or
  the TRNG fails, and reports status for your UI (`guard.status()`).
- **You write only what is yours:** where the secret lives and how to wipe it.
- **Proven on silicon:** the `mesh` console command in the video is one user of
  this API (its `VaultHooks` are about 60 lines), and release
  [v1.0](https://github.com/advait87/biomesh/releases/tag/v1.0) is that build:
  touch → verified zeroize → re-armed by itself at boot
  ([log](docs/silicon/sdk-guard-touch-zeroize-rearm.txt)).
- **Three layers:** `MeshGuard` for most apps, `Detector` if you run your own
  probe loop, `Mesh` for raw per-round reports. Events, configuration and pins
  to avoid are in **[docs/SDK.md](docs/SDK.md)**.

## Results on silicon (Dabao, bare board)

A bare Dabao has no wires to cut, but its pads are mesh lines: `mesh` on the
stock board watches the `PB1` pad with hardware edge capture. Everything below
ran on a Dabao under Xous with this repo's firmware.

**Touch → zeroize, end to end** ([log](docs/silicon/watch-touch-zeroize.txt)):

```
mesh seal                      vault SEALED fp=86154c28 | tamper events 0
mesh watch 20000               MESH armed baseline=[[52, 52]]
  (fingertip on PB1 + GND)     MESH 19634 d=56r suspect [(0, SlowEdge)]
                               MESH 19635 d=57r TAMPER line=0 reason=SlowEdge
                               MESH ZEROIZED vault EMPTY | tamper events 1
reflash + reboot, mesh status  vault EMPTY | tamper events 1 (last: line 0 reason 3 round 19635)
```

**Guarded from boot, then left overnight**
([log](docs/silicon/guard-boot-touch-zeroize-overnight-soak.txt)): no command
was typed to arm it. With the vault sealed, the guard armed itself ~3 s after
boot, ran 33,371 clean rounds, and zeroized on a fingertip. After a reseal and
reboot it re-armed on its own and then ran unattended for 10 h 23 min, until
the board was unplugged:

```
(boot, vault sealed) status   guard RUNNING (armed) round 417, armed at boot, baseline=[[51, 51]]
  ...33,371 clean rounds...    MESH 33402 d=56r suspect [(0, SlowEdge)]
  (fingertip on PB1 + GND)     MESH 33403 d=56r TAMPER line=0 reason=SlowEdge
                               MESH ZEROIZED vault EMPTY | tamper events 2
mesh seal, mesh reboot         MESH guard armed at round 31 baseline=[[52, 52]]
  (untouched overnight)        MESH guard round 1869000 window min=[52] max=[52] tracked=[52]
                               0 suspects, 0 false alarms, vault still sealed
```

| PB1 pad | rounds | BIO `x31` counts, release → rising edge |
|---|---|---|
| untouched, short scans | 80 | 52 ([log a](docs/silicon/scan3-untouched-a.txt), [log b](docs/silicon/scan3-untouched-b.txt)) |
| untouched, 7 min watch, earlier build (6-count pad band) | 20,000 | 52 – 54, slow thermal drift; 4 brief spikes to 56 – 58 that build did not flag ([log](docs/silicon/watch-clean-20000.txt)) |
| untouched, final firmware, 10 min watch | 30,000 | 51 – 53, no alarm, vault still sealed ([log](docs/silicon/watch-clean-30000-final.txt)) |
| untouched, guard armed at boot, overnight (10 h 23 min) | 1,869,000 | 51 – 54, 0 suspects; one 55 at 09:35 was my hand at the board on waking, still under the alarm ([log](docs/silicon/guard-boot-touch-zeroize-overnight-soak.txt)) |
| unplugged and replugged, vault sealed | — | guard re-armed by itself 3 s after boot ([log](docs/silicon/replug-rearm-and-staple-attempts.txt)) |
| SDK build (guard via the `bio-lib` API), touch then reseal + replug | 12,786 armed | 51 – 52 untouched; fingertip 58, 60 → verified ZEROIZED; re-armed itself at boot ([log](docs/silicon/sdk-guard-touch-zeroize-rearm.txt)) |
| fingertip resting on PB1 + neighbouring GND | 40 | 121 – 302 ([log](docs/silicon/scan3-touch-PB1.txt)) |
| fingertip edge on PB1 + GND (the zeroize run) | — | 56 – 57 |

- **The secret survives what it should and not what it shouldn't:** it stayed
  sealed across reboots and unplug/replug (the guard re-armed each time), and
  the tamper log survived reflashing (its event count carried across the v1.0
  flash). Both live in RRAM app-key slots behind the keystore process.
- **What a "touch" is here:** skin bridging PB1 to the GND pad next to it leaks
  current against the weak pull-up (resistive) and adds capacitance, so the
  pad rises late. The detector rule for edge-captured pads is absolute: more
  than 3 counts above a slowly tracked baseline, two rounds in a row.

The wired-loop mesh is shown in simulation below; the live demo-call plan is
in [docs/DEMO-RIG.md](docs/DEMO-RIG.md).

## Results in simulation (BIO RTL co-simulation)

`python3 sim/attack_matrix.py` co-simulates the unmodified BIO RTL against a
physical model of the mesh (RC loops, 10 kΩ drive, 15–35 pF per loop drawn at
random per mesh). Each trial enrolls, arms, applies one attack to one line,
and counts probe rounds (~5 µs each) until the vault is zeroized.

| attack | what it models | detected | median rounds |
|---|---|---|---|
| probe +15 pF | 10x scope probe on a mesh wire | 20/20 | 2 |
| bypass | jumper soldered across 75 % of a loop | 20/20 | 2 |
| cut | wire severed | 20/20 | 2 |
| short to GND | | 20/20 | 2 |
| short to 3V3 | | 20/20 | 2 |
| bridge | two mesh wires shorted together | 20/20 | 2 (worst 3) |
| replay | wire cut, sense pin fed a recording of an earlier session | 20/20 | 2 |
| touch pad +5 / +30 pF | finger on a bare single-pin pad (edge capture) | 10/10 | 2 |
| probe +5 pF | fine probe on a polled 15–35 pF loop: the sensitivity floor | 13/20 | 2 |

**False alarms: 0 in 12,000 clean armed rounds.** Detector band for loops:
±10 % of the tracked baseline or 24 cycles, whichever is wider; for
edge-captured pads, 3 counts absolute. The baseline follows slow drift (1/64
EWMA on clean rounds). Two rounds is by design:
one anomalous round is a "suspect", two in a row confirm (≈10 µs). A bridge
only shows on rounds where the random challenge drives the two shorted lines
to different levels (half of them), hence its longer tail.

Why 24 cycles: polled loop lines are sampled in steps, and an edge sitting on
a step boundary reads one step early or late from round to round. A floor
tighter than one step would flag an edge that merely moved to the next
sample, so the floor sits just above a step. That is what limits
the +5 pF loop probe; pads with edge capture have no such step.

Full table and raw data: [`docs/attack-matrix.md`](docs/attack-matrix.md),
[`docs/attack-matrix.json`](docs/attack-matrix.json).

## Threat model

The attacker holds the device, wants the secret, and has to get through the
mesh: wires routed over the parts or through the enclosure, or pads and foil
on a spare pin.

| attack | what the mesh sees | shown |
|---|---|---|
| cut a wire | the far end floats to its pull-up: static mismatch, missing edge | sim 20/20 |
| short to GND / 3V3, bridge two wires | static mismatch on rounds where the challenge disagrees | sim 20/20 |
| solder a jumper around a section, then cut (bypass) | less loop capacitance: the edge arrives early | sim 20/20 |
| clip a probe on a wire, touch a pad | more capacitance (and leakage): the edge arrives late | sim 20/20 at +15 pF, 13/20 at +5 pF; fingertip on silicon |
| cut, then feed back a recorded or predicted signal | a fresh CSPRNG word every round: a recording is wrong on about half the bits, and there is no seed to recover | sim 20/20 |
| hold a pad low, stop the BIO core | no report from the core is itself a tamper | code path |
| make the TRNG fail | the guard wipes rather than probe with a predictable word | code path |

**Why a fresh challenge and edge timing, not just a tripwire.** A wire that
carries a pseudo-random bit stream catches a cut, but a linear generator can
be predicted from a few dozen observed bits, and a jumper across the wire or
a probe on it leaves every bit correct. Here every round takes a new word
from the TRNG-seeded CSPRNG, and every edge is timed, so a bypass or a probe
shows up even when the logic levels are right.

**Not covered:**
- **Timing changes made while the board is unpowered.** The fingerprint is
  enrolled at every boot, so a bypass jumper or a probe added with the power
  off is learned as the new normal. Static faults (cut, short, bridge) still
  show as mismatches once the guard arms (by the code; not yet tested on
  silicon). The fix is to store the fingerprint with the sealed secret and
  compare at boot; production meshes also stay powered from a battery.
- The ~3 s after boot before the guard arms, and anything that happens
  entirely between two rounds (20 ms apart) and leaves the wire exactly as it
  was. The BIO needs ~5 µs per round; the 20 ms pace is a host-side choice.
- Attacks that never touch the mesh, such as through USB or the firmware.

## Why this chip

- **The BIO is open RTL that lives on the pins.** Each core reads the pads
  as a register (`x21`), has a free-running 700 MHz counter (`x31`), and can
  take its clock from a pin, so a pad's own edge can wake the core and be
  timestamped. On a closed microcontroller you would be guessing at the input
  path; here you can read it in the RTL, simulate it, and compare with silicon.
- **Fresh challenges are seeded by the on-chip TRNG** (Xous's Dabao TRNG
  client is a ChaCha8 CSPRNG reseeded from the kernel TRNG every 128 calls),
  and the secret lives in
  on-chip RRAM behind the keystore process, so there is no external flash or
  bus to probe.
- **It extends the chip's own security mesh** (`bao1x-hal` `mesh_check`)
  past the package edge, with the same idea: drive both polarities, so tying
  a wire off can't pass.
- **Everything is inspectable**, from the C the BIO runs, through the
  assembly (with errata checks), to the RTL that executes it.

## Architecture

```
 main CPU (VexRiscv, Xous)                       BIO core (PicoRV32)
 ┌───────────────────────────┐   FIFO2: config,  ┌──────────────────────────────┐
 │ mesh command              │──── challenge ───▶│ 1. drive challenge bit i on  │
 │  - TRNG challenge / round │                   │    line i, settle, read back │
 │  - enroll fingerprint     │◀── FIFO3: report ─│ 2. toggle each line, count   │
 │  - detect (2-strike)      │   mismatch mask,  │    x31 cycles to far end     │
 │  - zeroize ──────────┐    │   delay per line  └─────┬──────────────▲─────────┘
 └──────────────────────┼────┘                         │ drive pins   │ sense pins
          keystore process (MMU-isolated)              ▼              │
          RRAM slot 200: secret  slot 201: tamper log  wire loops / touch pads
```

Single-pin lines (`drive == sense`) are pads, guard traces or enclosure foil:
the BIO discharges the pad, checks it really went low, releases it, and times
the internal pull-up recharging it. The first pad is timed by hardware edge
capture (the core's quantum is clocked from that pin); further pads are polled,
which is coarse on silicon. A bare Dabao needs no extra parts for these.

## Repository

| path | what |
|---|---|
| `bio/mesh/main.c` | the BIO program (source of truth), wire protocol in the header comment |
| `bio/mesh/mesh.rs`, `mesh.bin` | generated: Rust `bio_code!` macro for Xous, raw image for bio-sim |
| `sim/meshworld.py` | physical mesh model + detector, co-simulated against the BIO RTL |
| `sim/attack_matrix.py` | reproducible attack / false-alarm matrix |
| `sim/serve.py`, `web/index.html` | live dashboard: attack the simulated mesh from a browser |
| `tools/bio-build.sh` | builds BIO C without `zig build` (works on new macOS SDKs) |
| `tools/sync-xous.sh` | rebuilds the BIO program into a xous-core checkout |
| `tools/flash.sh` | flashes the three `.uf2` onto a Dabao in boot1 and boots it |
| `tools/dabao_bridge.py`, `tools/dabao_run.sh` | one persistent console session; send a command, print its output |
| `docs/SDK.md` | using the mesh guard from your own Xous app |
| `tests/` | unit tests for the detector rules and the wire model (run in CI) |
| `docs/silicon/` | console logs from the runs on the Dabao |
| `video/` | the explainer video as code (Remotion: React + SVG, rendered headless) |
| `patches/bio-sim-driven-cosim.patch` | bio-sim improvements needed for co-simulation (below) |
| `firmware/SHA256SUMS` | hashes of the tested Dabao images (the `.uf2` files are GitHub release assets) |

The Xous side is a patch series against xous-core
(`patches/xous-core/`, base recorded in `BASE`): a `bio-lib` driver
and reusable guard API (`libs/bio-lib/src/c/mesh/`, readable copy in
`xous/bio-lib-mesh/`, guide in [docs/SDK.md](docs/SDK.md)) and the `mesh`
console command built on it (`xous/dabao-console/mesh.rs`).

## Reproduce

### Tests (no board, no simulator)

```sh
python3 -m unittest discover -s tests -v    # detector rules + wire model, 16 tests, runs in CI
```

### Simulation (no board needed)

From a directory holding the `biomesh` clone (bio-sim goes next to it in `ext/`):

```sh
git clone https://github.com/baochip/bio-sim ext/bio-sim
(cd ext/bio-sim && git apply ../../biomesh/patches/bio-sim-driven-cosim.patch && make build)
python3 -m pip install "ziglang==0.15.*"
cd biomesh
tools/bio-build.sh bio/mesh                 # C -> mesh.bin + mesh.rs (errata-checked)
python3 sim/meshworld.py --attack probe --line 1
python3 sim/attack_matrix.py                # the table above
python3 sim/serve.py                        # dashboard on http://127.0.0.1:8077
```

`brew install verilator lz4` on macOS. The patched Makefile finds Homebrew's lz4.

Checked from a fresh clone: the rebuilt `bio/mesh/mesh.bin` is byte-identical
to the committed one (only the timestamp line of the generated `mesh.rs`
changes), and the co-simulation reproduces the results.

### On a Dabao

```sh
git clone https://github.com/betrusted-io/xous-core && cd xous-core
git checkout 19bdc4672 && git checkout -b biomesh
git am ../biomesh/patches/xous-core/*.patch   # driver + mesh command (BIO code included)
# use a full clone, not --depth 1: the image signer derives the version from git tags
rustup override set 1.100.1                 # Xous ships riscv32imac-unknown-xous-elf std for this
cargo xtask install-toolchain --force
cargo xtask dabao dabao-console             # target/riscv32imac-unknown-xous-elf/release/*.uf2
```

Plug the Dabao in (it starts in boot1 and mounts a `BAOCHIP` drive) and run
`tools/flash.sh <xous-core>/target/riscv32imac-unknown-xous-elf/release`
(copies the three `.uf2` in order, boots, checks `ver xous`). To skip the
build, download the tested images from this repo's GitHub release into
`firmware/` and run `tools/flash.sh`: it checks them against
`firmware/SHA256SUMS` first.
**A developer-signed image runs only in developer mode, and entering
developer mode erases the chip's factory secrets:** test secrets only.

Talk to the console through one persistent session (opening and closing the
port per command stalled the Dabao console for us):

```sh
cd some-log-dir && python3 tools/dabao_bridge.py &      # logs to console.log
tools/dabao_run.sh "mesh scan 200" "mesh done"          # send one command, print its output
```

```
mesh                  # help
mesh scan 200         # timing summary for the PB1 pad (or your lines), no policy (`mesh disarm` first if the guard runs)
mesh seal             # 32 fresh random bytes (TRNG-seeded) into RRAM app-key slot 200;
                      # from now on every boot arms the guard ~3 s in
mesh arm              # guard in the background; fingertip on PB1+GND -> ZEROIZED
mesh status           # vault state, persistent tamper log (slot 201), guard state
mesh disarm           # stop the guard (needed before scan/watch, which use the same BIO core)
mesh watch            # foreground watch ~6000 rounds: prints anomalies and a min/max line every 50 rounds
mesh lines 1 0:8 3:9  # PB1 pad (edge capture) + two wire loops (drive:sense, BIO pin numbers)
mesh tol 10 24 3      # loop band %, loop floor, pad floor (counts)
mesh reboot           # back to boot1 for reflashing, no button needed
```

## Things we found on the way

- **BIO erratum BUG2 (phantom rs2) bites ordinary C.** Linker-placed globals
  produced `addi rX, rX, 0x1d4`, whose immediate field aliases `rs2 = x20`
  (wait-for-quantum). bio-sim's post-link checker caught it; arrays now live
  at fixed, 64-byte-aligned addresses so no address immediate can encode 20.
- **A BIO FIFO bank is one shared queue.** A core can pop the word it just
  pushed (captouch relies on this). Request/response on a single bank
  silently reads back your own report, so challenges go in on FIFO2 and
  reports come out on FIFO3 (FIFO0 belongs to dabao-console's BIO loader).
- **bio-sim froze stimulus during APB transactions.** The harness clocked
  APB waits in raw half-cycles, so the cycle counter, scheduled pin edges and
  monitors all stopped during every FIFO access. Any co-simulation that
  touches FIFOs mid-run saw edges land late (here: bimodal edge timing and
  false alarms). Fixed in the patch, along with driven-mode `evt` streaming,
  `fifo_write`, absolute-time `inject_at`, cycle-accurate `ran` replies and a
  Homebrew build fix.
- **Polling is too coarse for a bare pad on silicon.** A bare pad recharges
  faster than a polling loop can resolve, so polled pad timings came out in
  coarse steps. The fix was the trick dabao's captouch uses: clock the core's
  quantum from the pad and `wait_quantum()` on its rising edge, then read
  `x31`. No polling, and the reading is stable to about one count.
- **Pads sit next to `RUN`.** A fingertip on PB1 can also touch `RUN`, which
  disturbs the chip and drops it off USB. Touch the PB1 and GND rings, never
  `RUN`.
- **The Dabao USB console stalled after bursts of output followed by input**
  (the echo stops mid-word). Our commands now print summaries instead of a line
  per round, and `tools/dabao_bridge.py` keeps one serial session open instead
  of reopening the port per command.
- **Zig 0.15 can't link its build runner on macOS 27.** The riscv32
  cross-compile itself is fine, so `tools/bio-build.sh` runs the same two
  steps as `build.zig` directly.

## Limits

### Larger issues

- **The wired loop mesh has not run cleanly on silicon yet.** It is validated
  in co-simulation against the BIO RTL; on the board only the bare pad has. A
  staple through PB2/PB3 (no headers, no solder) made intermittent contact,
  which the static check reported as an open loop. A soldered loop is next.
- **Detection margins on a bare pad are thin.** A light touch reads 56–57
  against a 52–54 baseline (alarm at tracked baseline + 3), and the drift
  tracker that absorbs thermal drift would also absorb a capacitive creep
  slower than itself. A real deployment puts a guard trace or enclosure foil
  on the pad and bounds total drift from enrollment.
- **The first ~3 s after boot are unguarded.** The guard arms once Xous
  services are up, so an attacker who can power-cycle the board gets that
  window on every boot.
- **The simulation and silicon detectors are kept in step by hand.** Python
  enrolls over 16 rounds and counts timeouts as samples; Rust enrolls over 32
  and skips them. Shared recorded test vectors run by both are the fix.

### Small issues

- **The Dabao's USB console stalls after bursts of output.** We worked around
  it (quiet logging, scan summaries, one persistent session via
  `tools/dabao_bridge.py`) instead of root-causing it in the Xous USB stack.
- **`mesh watch` keeps its own probe loop** next to the guard's. It shares the
  detector and the tamper response but should become a foreground
  `MeshGuard`.
