# BIO Tamper Mesh

**An active tamper mesh for the Baochip-1x, built from its open I/O co-processor.**

Secure elements and HSMs wrap their keys in an *active mesh*: wires that are
constantly probed, so cutting, shorting or probing them wipes the keys. The
Baochip-1x has one on the die. This project extends that idea **off the die**,
to the board or the enclosure, using the BIO: four open-source RISC-V cores
that sit directly on the GPIO pins and count time in 700 MHz fabric cycles.

- A BIO core drives a **fresh TRNG challenge** onto every mesh wire each
  round and checks that each far end reads it back. A cut, a short to a rail,
  a bridge between wires, or a recorded signal replayed into a cut wire all
  break the challenge, and they can't be pre-recorded or predicted.
- The same core then **times every wire's edge** against its free-running
  700 MHz counter. That RC delay is a physical fingerprint of the wire: a
  scope probe or finger *adds* capacitance (slower), a bypass jumper *removes*
  most of the loop (faster), a cut never arrives. Bare pads are timed by
  hardware edge capture: the pad itself clocks the BIO core's quantum, so the
  edge is timestamped to the cycle with no polling.
- A Xous command (`mesh`) on the main CPU enrolls the fingerprint, watches,
  and on a confirmed anomaly **zeroizes a secret sealed in RRAM** (keystore
  app-key slot 200, owned by the separate keystore process) and records the
  event in a tamper log that survives reboot (slot 201).

The whole BIO program is under 1 KB of C. The same binary runs on the chip and
in [bio-sim](https://github.com/baochip/bio-sim) against the Baochip's own RTL.

## Results on silicon (Dabao, bare board)

A bare Dabao has no wires to cut, but its pads are mesh lines: `mesh` on the
stock board watches the `PB1` pad with hardware edge capture.

| PB1 pad | rounds | BIO `x31` counts from release to rising edge |
|---|---|---|
| untouched | 80 | **52**, every round |
| fingertip | 40 | **121 – 302** (median ≈ 163) |

The lowest touched reading is more than twice the untouched one. Logs:
[`docs/silicon/`](docs/silicon/). The wired-loop mesh is demonstrated in
simulation below and live on the demo call ([rig](docs/DEMO-RIG.md)).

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
| bridge | two mesh wires shorted together | 20/20 | 2 (worst 5) |
| replay | wire cut, sense pin fed a recording of an earlier session | 20/20 | 2 |
| touch pad +5 / +30 pF | finger on a bare single-pin pad (edge capture) | 10/10 | 2 |
| probe +5 pF | fine probe on a polled 15–35 pF loop: the sensitivity floor | 13/20 | 3 |

**False alarms: 0 in 12,000 clean armed rounds.** Detector band: ±10 % of
the enrolled delay or 24 cycles, whichever is wider. Two rounds is by design:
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
  as a register (`x21`) and a free-running 700 MHz counter (`x31`), so a
  three-instruction loop is a time-to-digital converter. On a closed
  microcontroller you would be guessing at the input path; here you can read
  it, and the timing the BIO reports in simulation is the RTL's timing.
- **Fresh challenges come from the on-chip TRNG**, and the secret lives in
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
the BIO discharges the pad, releases it, and times the internal pull-up
recharging it. A bare Dabao needs no extra parts for these.

## Repository

| path | what |
|---|---|
| `bio/mesh/main.c` | the BIO program (source of truth), wire protocol in the header comment |
| `bio/mesh/mesh.rs`, `mesh.bin` | generated: Rust `bio_code!` macro for Xous, raw image for bio-sim |
| `sim/meshworld.py` | physical mesh model + detector, co-simulated against the BIO RTL |
| `sim/attack_matrix.py` | reproducible attack / false-alarm matrix |
| `sim/serve.py`, `web/index.html` | live dashboard: attack the simulated mesh from a browser |
| `tools/bio-build.sh` | builds BIO C without `zig build` (works on new macOS SDKs) |
| `tools/sync-xous.sh` | rebuilds the BIO program into the xous-core fork |
| `patches/bio-sim-driven-cosim.patch` | bio-sim improvements needed for co-simulation (below) |
| `firmware/SHA256SUMS` | hashes of the mesh-enabled Dabao image |

The Xous side is a two-commit patch series against xous-core
(`patches/xous-core/`, base recorded in `BASE`): a `bio-lib` driver
(`libs/bio-lib/src/c/mesh/`, readable copy in `xous/bio-lib-mesh/`) and the
`mesh` console command (`xous/dabao-console/mesh.rs`).

## Reproduce

### Simulation (no board needed)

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

Flash `loader.uf2`, `xous.uf2`, `apps.uf2` over the UF2 drive. **Flashing a
developer-signed image puts the chip in developer mode and erases its factory
secrets:** test secrets only. Then on the USB serial console:

```
mesh lines 1 2        # BIO pins 1,2 = PB1,PB2 as touch pads (or 0:8 1:9 for wire loops)
mesh scan 20          # raw timing, no policy
mesh seal             # 32 random bytes from the TRNG into RRAM slot 200
mesh watch            # enroll, arm, watch; touch a pad -> ZEROIZED
mesh status           # vault state + persistent tamper log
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
- **Zig 0.15 can't link its build runner on macOS 27.** The riscv32
  cross-compile itself is fine, so `tools/bio-build.sh` runs the same two
  steps as `build.zig` directly.

## Limits (honest)

- The physical model is first-order RC with Gaussian edge jitter. Real
  boards add crosstalk, temperature drift and supply noise: enrollment and
  the tolerance band absorb slow drift, and silicon numbers will replace
  these as they come in.
- A bridge is modelled as wired-AND; a real short between two push-pull
  drivers is a contention level that may read either way, which the random
  challenge still catches on the rounds where the two lines disagree.
- Detection latency is bounded by the round rate. The Xous command paces
  rounds at 20 ms for a readable console; the BIO itself needs ~5 µs.
- The on-die mesh status is not yet read from Xous (its CSR is only touched
  in boot code today).

## Built with AI

Claude (Anthropic) pair-programmed this: reading the BIO RTL, bio-sim and
Xous sources, writing the BIO C, the co-simulation, the Xous driver and the
dashboard, and chasing the errata above. Every number in this README comes
from a script in this repo that you can rerun.
