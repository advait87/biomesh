# Demo-call rig (10 minutes, live)

Demo calls are Dec 15–18, 8–11 AM EST (18:30–21:30 IST). Two layouts, both
running the same firmware.

## A. Bare board (works with nothing but the Dabao)

```
mesh lines 1 2 3 4      # PB1..PB4 pads as single-pin lines
mesh seal
mesh watch              # touch a pad: ZEROIZED
mesh status             # tamper log persists across reset
```

## B. Wire-loop mesh (the real thing)

Parts: Dabao with headers, breadboard, 4× 10 kΩ resistors, jumper wires, a
piece of kitchen foil, tape.

- Line i: BIO drive pin → 10 kΩ → 20–40 cm of jumper wire, routed as a
  loop over the board → BIO sense pin. Pick drive/sense pins from the
  Dabao pinout (BIO n = PB n for 0–15, PC(n-16) for 16–31), avoiding PB1 if
  you also want the touch demo.
- Optional "enclosure": foil taped over the wires on a single-pin line, so
  touching the box is a probe.
- `mesh lines <d0>:<s0> <d1>:<s1> ...` then `mesh seal`, `mesh watch`.

Attacks to show, in order (each needs `mesh seal` + `mesh watch` again):

1. Touch a wire with a finger → slow-edge → ZEROIZED.
2. Clip a scope/multimeter probe on → slow-edge.
3. Jumper across a loop (bypass) → fast-edge.
4. Pull a wire (cut) → no-edge / static mismatch.
5. Short two loops with a jumper → bridge (static mismatch, ≤ a few rounds).

Have `docs/attack-matrix.md` and the dashboard open as backup.
