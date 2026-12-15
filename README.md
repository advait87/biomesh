# BIO Tamper Mesh

**An active tamper mesh for the Baochip-1x, built from its open I/O co-processor.**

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
  edge is timestamped to the cycle with no polling.
- A Xous command (`mesh`) on the main CPU enrolls the fingerprint and runs a
  **background guard thread, armed automatically at every boot while a secret
  is sealed** (the console stays free). On a confirmed anomaly, or if the BIO
  core goes silent, it **zeroizes a secret sealed in RRAM** (keystore
  app-key slot 200, owned by the separate keystore process) and records the
  event in a tamper log that survives reboot (slot 201).

The whole BIO program is under 1 KB of C. The same binary runs on the chip and
in [bio-sim](https://github.com/baochip/bio-sim) against the Baochip's own RTL.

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
boot, ran 33,373 clean rounds, and zeroized on a fingertip. After a reseal and
reboot it re-armed on its own and then ran unattended for 10 h 23 min, until
the board was unplugged:

```
(boot, vault sealed)           MESH guard armed at round 31 baseline=[[52, 52]]
  ...33,373 clean rounds...    MESH 33402 d=56r suspect [(0, SlowEdge)]
  (fingertip on PB1 + GND)     MESH 33403 d=56r TAMPER line=0 reason=SlowEdge
                               MESH ZEROIZED vault EMPTY | tamper events 2
mesh seal, mesh reboot         MESH guard armed at round 31 baseline=[[52, 52]]
  (untouched overnight)        MESH guard round 1869000 window min=[52] max=[52] tracked=[52]
                               0 suspects, 0 false alarms, vault still sealed
```

| PB1 pad | rounds | BIO `x31` counts, release → rising edge |
|---|---|---|
| untouched, short runs | 280 | 51 – 53 |
| untouched, 7 min watch | 20,000 | 52 – 54 (slow thermal drift, no alarm) ([log](docs/silicon/watch-clean-20000.txt)) |
| untouched, final firmware, 10 min watch | 30,000 | 51 – 53, no alarm, vault still sealed ([log](docs/silicon/watch-clean-30000-final.txt)) |
| untouched, guard armed at boot, overnight (10 h 23 min) | 1,869,000 | 51 – 54, 0 suspects; one 55 at 09:35 was a hand reaching past the board, still under the alarm ([log](docs/silicon/guard-boot-touch-zeroize-overnight-soak.txt)) |
| unplugged and replugged, vault sealed | — | guard re-armed by itself 3 s after boot ([log](docs/silicon/replug-rearm-and-staple-attempts.txt)) |
| SDK build (guard via the `bio-lib` API), touch then reseal + replug | 12,786 armed | 51 – 52 untouched; fingertip 58, 60 → verified ZEROIZED; re-armed itself at boot ([log](docs/silicon/sdk-guard-touch-zeroize-rearm.txt)) |
| fingertip resting on PB1 + neighbouring GND | 40 | 121 – 302 |
| fingertip edge on PB1 + GND (the zeroize run) | — | 56 – 57 |
| plastic stylus tip / printed label only | — | no change (insulators) |

- **The secret survives what it should and not what it shouldn't:** it stayed
  sealed across a crash, a power cycle and a reflash, and the tamper log
  survived a reflash. Both live in RRAM app-key slots behind the keystore
  process.
- **What a "touch" is here:** skin bridging PB1 to the GND pad next to it leaks
  current against the weak pull-up (resistive) and adds capacitance, so the
  pad rises late. The detector rule for edge-captured pads is absolute: more
  than 3 counts above a slowly tracked baseline, two rounds in a row.

The wired-loop mesh is shown in simulation below and live on the demo call
([rig](docs/DEMO-RIG.md)).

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
tighter than one step false-alarms (we measured it: 11 alarms per 12,000
rounds at 16 cycles), so the floor sits just above a step. That is what limits
the +5 pF loop probe; pads with edge capture have no such step.

Full table and raw data: [`docs/attack-matrix.md`](docs/attack-matrix.md),
[`docs/attack-matrix.json`](docs/attack-matrix.json).

## Why this chip

- **The BIO is open RTL that lives on the pins.** Each core reads the pads
  as a register (`x21`), has a free-running 700 MHz counter (`x31`), and can
  take its clock from a pin, so a pad's own edge can wake the core and be
  timestamped. On a closed microcontroller you would be guessing at the input
  path; here you can read it in the RTL, simulate it, and compare with silicon
  (we did, and found pin reads ~2x slower on silicon than in bio-sim; below).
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

## Use it in your app

The detector and the background guard are a library in `bio-lib`, so any
Xous app can put its own keys behind the mesh: pick the lines, implement
three hooks (open connections, give a TRNG word per round, wipe on `Tamper`),
and call `MeshGuard::spawn`. The `mesh` console command is one user of this
API. Guide, events and configuration: [docs/SDK.md](docs/SDK.md).

```rust
let cfg = GuardConfig::new(vec![MeshLine::single(1), MeshLine::pair(2, 3)]);
let guard = MeshGuard::spawn(cfg, MyHooks::default()); // GuardHooks: start / challenge / event
```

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
mesh scan 200         # timing summary for the PB1 pad (or your lines), no policy
mesh seal             # 32 fresh random bytes (TRNG-seeded) into RRAM app-key slot 200;
                      # from now on every boot arms the guard ~3 s in
mesh arm              # guard in the background; fingertip on PB1+GND -> ZEROIZED
mesh status           # vault state, persistent tamper log (slot 201), guard state
mesh disarm           # stop the guard (needed before scan/watch, which use the same BIO core)
mesh watch            # foreground watch ~6000 rounds, printing every round's verdict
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
- **On silicon a BIO pin read costs ~21 `x31` counts**, about twice what
  bio-sim shows. A bare pad recharges faster than that polling step, so
  polled pads read a flat number no matter what touched them. The fix was the
  trick dabao's captouch uses: clock the core's quantum from the pad and
  `wait_quantum()` on its rising edge, then read `x31`. Exact, and no polling.
- **Pads sit next to `RUN`.** A fingertip or a 3.5 mm plug on PB1 also touched
  `RUN`, which disturbed the chip (USB console garbage, then the board dropped
  off USB). Touch the PB1 and GND rings, never `RUN`.
- **The Dabao USB console stalled after bursts of output followed by input**
  (the echo stops mid-word). Our commands now print summaries instead of a line
  per round, and `tools/dabao_bridge.py` keeps one serial session open instead
  of reopening the port per command.
- **Zig 0.15 can't link its build runner on macOS 27.** The riscv32
  cross-compile itself is fine, so `tools/bio-build.sh` runs the same two
  steps as `build.zig` directly.

## Limits (honest)

- The physical model is first-order RC with Gaussian edge jitter. Real
  boards add crosstalk, temperature drift and supply noise. On silicon the
  bare pad drifted 2 counts in 7 minutes; the baseline tracker (1/64 EWMA on
  clean rounds) follows that. The flip side: a capacitive creep slower than
  the tracker would be absorbed, not flagged. A production design would bound
  total drift from enrollment.
- On silicon the touch margin on a bare pad is small for a light touch (56–57
  vs a 52–54 baseline; the alarm threshold is tracked baseline + 3, and the
  overnight soak never read above 54 untouched). A real deployment puts a
  guard trace or enclosure foil on the pad, which is what the loop mesh and
  the demo rig do.
- The guard also caught hands working near the pad: it zeroized while a staple
  was being fitted into PB2/PB3 next to it. That is the intended behaviour for
  a tamper mesh, and the reason to reseal after any handling.
- The wired loop mesh is validated in co-simulation; on silicon only the bare
  pad has run cleanly. A staple through PB2/PB3 (no headers, no solder) made
  only intermittent contact: the scan read it as an open loop on ~half the
  rounds, which is what the static check should do with a loose wire.
  A soldered loop is the next silicon test.
- A bridge is modelled as wired-AND; a real short between two push-pull
  drivers is a contention level that may read either way, which the random
  challenge still catches on the rounds where the two lines disagree.
- Detection latency is bounded by the round rate. The guard paces rounds at
  20 ms (two strikes = ~40 ms); the BIO itself needs ~5 µs per round.
- The guard arms ~3 s after boot, once Xous services are up. An attacker who
  can power-cycle the board gets that window on every boot.
- The on-die mesh status is not yet read from Xous (its CSR is only touched
  in boot code today).
- The Dabao's USB console stalled after bursts of output. We worked around it
  (quiet logging, scan summaries, one persistent session via
  `tools/dabao_bridge.py`) rather than root-causing it in the Xous USB stack.
- `mesh watch` (foreground, per-round printout) still has its own probe loop
  next to the guard's; it shares the detector and the tamper response but
  should become a foreground `MeshGuard`.
- The Python detector (simulation) and the Rust one (silicon) are kept in step
  by hand and differ in two details: Python enrolls over 16 rounds and counts
  timeouts as samples; Rust enrolls over 32 and skips them. Shared recorded
  test vectors run by both are the systematic fix.

