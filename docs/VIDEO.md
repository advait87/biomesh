# Video script (target 3:30)

Record at 1080p with the dashboard (`python3 sim/serve.py`) full-screen, a
terminal, and the board on camera if possible. Speak slowly. Every claim on
screen comes from a script in the repo.

| t | on screen | say |
|---|---|---|
| 0:00 | title card: "BIO Tamper Mesh: an active tamper mesh from open silicon" | "Secure elements protect keys with an active mesh: wires that are constantly checked, so cutting or probing them wipes the key. The Baochip has one on the die. I built one that reaches *off* the die, to the board and the enclosure, using the BIO." |
| 0:20 | `bio/mesh/main.c` header comment | "One BIO core, 646 bytes of code. Every round it drives a fresh random challenge from the TRNG onto each mesh wire and reads the far ends back, then it times each wire's edge with the 700 MHz cycle counter. That delay is a fingerprint of the physical wire." |
| 0:50 | dashboard, ENROLLING → ARMED | "This is the real BIO RTL running in bio-sim, co-simulated against a physical model of four wire loops. It enrolls the fingerprint and arms." |
| 1:05 | click **probe** on line 1 | "A scope probe adds about 15 picofarads. The edge slows by tens of nanoseconds; two rounds later, about ten microseconds, the secret is zeroized." |
| 1:25 | reseal; click **bypass** | "The classic mesh attack is to solder a jumper around the part you want to cut. The loop gets shorter, the edge gets *faster*, and that's caught too." |
| 1:40 | reseal; **replay** | "Cut the wire and play back a recording of the mesh signal? The challenge is fresh TRNG every round, so a recording is wrong half the time." |
| 1:55 | `docs/attack-matrix.md` | "The attack matrix: every attack on every line on five random meshes, 20 out of 20 detected, almost always in two rounds, and zero false alarms in twelve thousand clean rounds. Rerun it with one command." |
| 2:15 | Surfer with `docs/waveforms/mesh-probe.fst` | "Because the RTL is open, you can watch the BIO do it, instruction by instruction, in the waveform." |
| 2:30 | terminal on the board: `mesh seal`, `mesh watch`, touch pad | "On the Dabao, the same BIO program runs under Xous. On a bare board, the pads themselves are mesh lines: the BIO discharges a pad and times the pull-up recharging it. Touch it, and the secret in RRAM is gone, with a tamper log that survives reboot." |
| 3:00 | README "Things we found" | "On the way we hit a BIO erratum in ordinary C, found that a FIFO bank is a shared queue, and fixed a bio-sim bug that froze pin stimulus during register access. All documented, the patch is in the repo." |
| 3:20 | repo URL | "Open source, reproducible, simulator and silicon. Thanks." |

## If the board segment isn't ready

Replace 2:30 with `mesh scan` output from silicon (raw timing per pad, finger
on/off), or skip it and show the Xous command source. The simulator is
judged the same as the board.
