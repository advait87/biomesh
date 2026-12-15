# Narration script (read over the caption-free render)

Scene start times: title 0:00 (6 s, silent) then as below. Each line starts at its offset within the scene.


## The idea — starts 0:06

- + 0.0s  Secure elements and HSMs wrap their keys in an active mesh: wires that are checked all the time.
- + 4.0s  Cut, short or probe a wire, and the key is wiped before it can be read.
- + 8.0s  The Baochip-1x has a mesh like this on the die.
- +11.0s  This project extends it off the die, to the board and the enclosure, using the BIO.

## Architecture — starts 0:22

- + 0.0s  The BIO is four small RISC-V cores that sit directly on the GPIO pins, with a free-running 700 MHz cycle counter.
- + 4.0s  One BIO core runs the mesh. The whole program is under 1 KB of C.
- + 8.0s  Each round, Xous sends it a fresh random challenge, seeded by the TRNG, through a BIO FIFO.
- +13.0s  The core drives the wires, reads the far ends back, times every edge, and reports.
- +18.0s  On a confirmed anomaly, the secret in on-chip RRAM is zeroized through the isolated keystore process.

## Static challenge — starts 0:45

- + 0.0s  First, the static check. Bit i of a fresh random word is driven onto line i, all lines at once.
- + 4.5s  After a short settle, the core reads every far end back. All four match.
- + 8.5s  Now cut a wire.
- +11.0s  New challenge. The cut line floats to its pull-up and reads 1 where a 0 was driven: mismatch.
- +16.0s  Shorts to a rail and bridges between wires fail the same way. Because the bits are fresh every round, a recording replayed into a cut wire is wrong half the time.

## Edge timing — starts 1:07

- + 0.0s  Then timing. The core toggles each line on its own and counts 700 MHz cycles until the far end follows.
- + 6.5s  That RC delay is a fingerprint of the physical wire. It is enrolled when the mesh arms, with a tolerance band.
- +10.5s  A scope probe adds about 15 pF. The edge arrives late, outside the band.
- +16.5s  A jumper soldered around most of the loop removes capacitance. The edge arrives early.
- +22.0s  One count is 1.43 ns on the BIO’s own cycle counter. (Curves: first-order RC model, 10 kΩ × 25 pF loop.)

## Decide — starts 1:34

- + 0.0s  One bad round is only a suspect. Two in a row confirm a tamper.
- + 4.2s  The secret is overwritten first, then the event is written to a tamper log in RRAM that survives reboots and reflashing.

## Attack matrix — starts 1:44

- + 0.0s  To test it, the unmodified BIO RTL runs in bio-sim, co-simulated against a physical model of the wires.
- + 5.0s  Every attack, on every line, on five randomly drawn meshes: caught 20 out of 20, almost always in two rounds.
- +10.0s  A faint 5 pF probe is the sensitivity floor: 13 of 20.
- +13.5s  And zero false alarms in 12,000 clean rounds. One command reruns all of it.

## On silicon — starts 2:02

- + 0.0s  On a Dabao, the same BIO program runs under Xous. A bare board has no wires to cut, but its pads can be mesh lines.
- + 5.5s  The BIO discharges the PB1 pad and releases it. The pad’s own rising edge clocks the core, so the edge is timestamped to the cycle.
- +11.0s  With a secret sealed, a guard arms itself at every boot and leaves the console free. Untouched, the pad reads 52 counts, round after round.
- +15.5s  A fingertip across PB1 and ground: suspect, tamper, zeroized.
- +20.5s  Resealed and rebooted, it re-armed on its own, then ran 1.8 million rounds overnight with no false alarm.

## Findings — starts 2:28

- + 0.0s  Along the way: a BIO erratum that bites ordinary C code,
- + 4.5s  a FIFO bank that is one shared queue,
- + 8.5s  a bio-sim bug that froze pin stimulus during register access, now fixed,
- +13.0s  and pin reads on silicon that are twice as slow as in simulation, which is why pads use their own edge as the BIO clock. All documented.

## Outro — starts 2:47 (7 s, silent)

