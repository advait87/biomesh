# Demo-call rig (10 minutes, live)

Demo calls are Dec 15–18, 8–11 AM EST (18:30–21:30 IST). Two layouts, both
running the same firmware.

## A. Bare board (works with nothing but the Dabao)

```
mesh status             # tamper log persists in RRAM; a sealed vault shows "guard RUNNING (armed) ... at boot"
mesh seal               # if the vault is empty
mesh arm                # armed after ~32 rounds, console stays free
```

To show boot arming: `mesh seal`, unplug/replug (or `mesh reboot`, then `boot`),
`mesh status` → `guard RUNNING (armed) ..., armed at boot`. For a foreground
printout instead (anomalies plus a min/max line every 50 rounds), `mesh disarm`
then `mesh watch 20000`.

Then rest a **bare fingertip across the PB1 ring and the GND ring next to it**
(pinout order `RUN · PB1 · GND`). Never touch `RUN`: it disturbs the chip and
drops the USB console. Metal rings only; the printed labels and plastic tips do
nothing. Expected: `suspect` then `TAMPER ... SlowEdge`, `ZEROIZED`.
`mesh reboot` returns to boot1 if you need to reflash.

## B. Wire-loop mesh (the real thing)

Parts: Dabao with headers, breadboard, 4× 10 kΩ resistors, jumper wires, a
piece of kitchen foil, tape.

- Line i: BIO drive pin → 10 kΩ → 20–40 cm of jumper wire, routed as a
  loop over the board → BIO sense pin. Pick drive/sense pins from the
  Dabao pinout (BIO n = PB n for 0–15, PC(n-16) for 16–31), avoiding PB1 if
  you also want the touch demo.
- Optional "enclosure": foil taped over the wires on a single-pin line, so
  touching the box is a probe.
- `mesh disarm`, `mesh lines <d0>:<s0> <d1>:<s1> ...`, `mesh scan 200`, then
  `mesh seal`, `mesh arm`. (A guard started at boot keeps the default lines
  until it is disarmed; lines are not persisted across reboots.)

Attacks to show, in order (each needs `mesh seal` + `mesh arm` again):

1. Touch a wire with a finger → slow-edge → ZEROIZED.
2. Clip a scope/multimeter probe on → slow-edge.
3. Jumper across a loop (bypass) → fast-edge.
4. Pull a wire (cut) → no-edge / static mismatch.
5. Short two loops with a jumper → bridge (static mismatch, ≤ a few rounds).

Have `docs/attack-matrix.md` and the dashboard open as backup.
