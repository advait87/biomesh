# Submission draft (paste into crossbar-inc.com/pages/dabao-submit)

Read the whole form first; adjust field names to match. Full sentences.

**Project name**
BIO Tamper Mesh

**One link**
https://github.com/advait87/biomesh (make public before submitting)

**One-line summary**
An active tamper mesh for the Baochip-1x, built on the open BIO I/O
co-processor: randomly challenged wire loops and touch pads, timed in 700 MHz
cycles, that zeroize a secret sealed in RRAM when cut, shorted, bridged,
probed or bypassed.

**What did you build?**
Secure elements and HSMs protect keys with an active mesh: wires that are
constantly checked, so cutting or probing them wipes the key. The Baochip-1x
has one on the die; this project extends the idea off the die, to the board
or the enclosure, using the BIO. One BIO core drives a fresh random (TRNG-seeded) challenge
onto every mesh wire each round and checks the far ends read it back, then
times each wire's edge against the 700 MHz cycle counter. The RC delay is a
fingerprint of the physical wire: a probe adds capacitance, a bypass jumper
removes it, a cut never arrives. Bare pads are timed by hardware edge capture
(the pad's rising edge clocks the BIO core's quantum). A Xous guard thread
(armed automatically at every boot while a secret is sealed, console left
free) enrolls the fingerprint, watches, and on a confirmed anomaly zeroizes a
32-byte random secret held in an RRAM app-key slot behind the keystore process,
and writes a tamper log that survives reboots and reflashing.

**Does it work? Board or simulator?**
Both. On a Dabao, the guard armed itself at boot over a sealed secret, and a
fingertip on the PB1 pad went suspect → TAMPER → ZEROIZED; the tamper log
survives reboots and reflashing. Resealed and left untouched overnight, the
boot-armed guard ran 1,869,000 rounds (10 h 23 min) with 0 suspects and 0 false
alarms (pad read 51–54 counts; logs in docs/silicon). Unplugged and replugged,
it re-armed by itself. The detector and guard are also a library other Xous
apps can use (docs/SDK.md). The wired-loop mesh is validated by co-simulating the
unmodified BIO RTL in bio-sim against a physical model of the wires: probe,
bypass, cut, shorts, bridge and replay are each detected 20/20 across five
random meshes, almost always in two rounds (~10 µs of BIO time), with 0 false
alarms in 12,000 clean rounds. Every number comes from a script in the repo.

**Which parts of the chip does it use?**
BIO (one PicoRV32 core: GPIO register file, x31 cycle counter, quantum
clocked from an external pin, FIFOs), the TRNG (seeds the fresh challenge every round
and the sealed secret), RRAM app-key slots via the keystore process (secret
and tamper log), Xous processes and messages (the console, keystore and HAL
services are separate MMU-isolated processes). It extends the same idea as
the on-die security mesh (bao1x-hal mesh_check).

**Why this chip?**
The BIO is open RTL that sits directly on the pins with a free-running
700 MHz counter, so the timing we validate in simulation is the RTL's timing,
and anyone can check the measurement path down to the gates. On a closed
microcontroller you would be guessing at the input path. Challenges come from
the on-chip TRNG and the secret stays in on-chip RRAM, so there is no external
bus to probe.

**What's new?**
To our knowledge, the first off-die active mesh built from a user-programmable
I/O co-processor, with challenge/response against replay and RC-fingerprint
timing against probing and bypass. Along the way: a co-simulation harness
that puts a physical model in the loop with bio-sim (patch included, with a
bio-sim bug fix: APB transactions froze stimulus and monitors), and documented
silicon findings (BUG2 phantom-rs2 from ordinary C globals, FIFO banks are one
shared queue, pin reads cost ~21 counts on silicon vs ~12 in bio-sim, pads next
to RUN, a USB console stall pattern).

**How can others use it?**
`bio/mesh/main.c` is a self-contained BIO program with its protocol in the
header; the Xous driver (`bio-lib` c/mesh) and `mesh` command apply as a patch
series to xous-core. `sim/meshworld.py` is a reusable pattern for testing any
BIO program against an external circuit model. A board designer can route a
guard trace or enclosure foil to a spare pin and get tamper response with no
extra parts. And any key store on the chip (an HSM, a signer, an app
platform's key service) can sit behind it: the mesh decides, the keystore
process wipes, and nothing else needs to change. Most entries in this
hackathon keep keys on the Dabao; this is the piece that defends them
physically.

**How did you use AI?**
Claude (Anthropic) pair-programmed throughout: reading the BIO RTL, bio-sim
and Xous sources; writing the BIO C, the co-simulation model and detector, the
Xous driver and console command, the dashboard and the docs; and debugging on
silicon with me at the board. I made the design calls, ran the hardware and
checked results; every number in the README is reproducible from scripts.

**Can you do a 10-minute demo call?**
Yes. 8–11 AM EST works (18:30–21:30 IST). Plan in docs/DEMO-RIG.md: the bare
board touch → zeroize, then the wired-loop mesh with cut / short / bypass /
probe attacks.

**Video**
(link) — the video is code: video/ (Remotion), narration in video/NARRATION.md.
