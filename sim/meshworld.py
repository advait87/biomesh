#!/usr/bin/env python3
"""meshworld: a physical tamper-mesh model co-simulated against the BIO RTL.

bio-sim runs the unmodified Baochip BIO RTL (Verilator) in lock-step "driven"
mode. This script is the world outside the chip: N wire loops, each an RC
network between a BIO drive pin and a BIO sense pin. When the RTL toggles a
drive pin we compute when (and whether) the far end of that wire crosses the
input threshold and schedule the edge back into the simulation, cycle-exact.

Attacks are physical edits to that world:

  probe   - a scope probe / finger on the wire: extra capacitance, slower edge
  bypass  - jumper soldered across most of the loop: far less C, faster edge
  cut     - wire severed: sense pin floats to its pull-up (reads 1)
  gnd/vcc - wire shorted to a rail
  bridge  - two lines shorted together (wired-AND)
  replay  - attacker cut the loop and drives the sense pin with a recording
            of an earlier session's waveform

The host side (this file, standing in for the Xous tamper service) feeds the
BIO fresh random challenges, enrolls a per-line timing fingerprint, and
decides when to zeroize.
"""
from __future__ import annotations

import argparse
import json
import math
import os
import random
import socket
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
BIOSIM = Path(os.environ.get("BIOSIM", ROOT.parent / "ext" / "bio-sim")).resolve()
FCLK_HZ = 700_000_000
NS_PER_CYC = 1e9 / FCLK_HZ

# ---------------------------------------------------------------- world model


@dataclass
class Line:
    drive_pin: int
    sense_pin: int
    r_ohm: float = 10_000.0      # series resistor at the drive end (pull-up for single-pin lines)
    c_pf: float = 22.0           # loop capacitance (trace + pin)
    # attack state
    extra_pf: float = 0.0        # probe
    c_scale: float = 1.0         # bypass (fraction of loop C left in circuit)
    stuck: int | None = None     # cut -> 1 (pull-up), gnd -> 0, vcc -> 1
    bridge: int | None = None    # index of line this one is shorted to
    replay: list | None = None   # recorded sense waveform being played back
    attack: str = "ok"

    @property
    def single(self) -> bool:
        return self.drive_pin == self.sense_pin

    def delay_cycles(self, rng: random.Random) -> int:
        c = (self.c_pf * self.c_scale + self.extra_pf) * 1e-12
        t50 = self.r_ohm * c * math.log(2)            # 50 % threshold crossing
        jitter = rng.gauss(0.0, 0.6e-9)                # ~0.6 ns rms: noise + sync
        return max(2, round((t50 + jitter) * FCLK_HZ) + 2)  # +2: input synchronizer


@dataclass
class World:
    lines: list[Line]
    rng: random.Random = field(default_factory=lambda: random.Random(1))

    def reset(self, i: int):
        ln = self.lines[i]
        ln.extra_pf, ln.c_scale, ln.stuck, ln.bridge, ln.replay, ln.attack = 0.0, 1.0, None, None, None, "ok"

    def apply(self, attack: str, i: int, arg: float | None = None):
        ln = self.lines[i]
        self.reset(i)
        ln.attack = attack
        if attack == "ok":
            return
        if attack == "probe":
            ln.extra_pf = arg if arg is not None else 15.0      # passive 10x probe ~10-15 pF
        elif attack == "bypass":
            ln.c_scale = arg if arg is not None else 0.25
        elif attack == "cut":
            ln.stuck = 1
        elif attack == "gnd":
            ln.stuck = 0
        elif attack == "vcc":
            ln.stuck = 1
        elif attack == "bridge":
            j = int(arg if arg is not None else (i + 1) % len(self.lines))
            ln.bridge = j
            self.lines[j].bridge = i
            self.lines[j].attack = "bridge"
        elif attack == "replay":
            ln.replay = []   # filled by the co-sim from the recording
        else:
            raise ValueError(attack)

    def far_end(self, i: int, drive_levels: dict[int, int]) -> int | None:
        """Steady-state logic level at line i's sense pin, None = replay-controlled."""
        ln = self.lines[i]
        if ln.replay is not None or ln.single:
            return None
        if ln.stuck is not None:
            return ln.stuck
        v = drive_levels[ln.drive_pin]
        if ln.bridge is not None:
            v &= drive_levels[self.lines[ln.bridge].drive_pin]   # wired-AND
        return v


# ---------------------------------------------------------------- bio-sim link


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class BioSim:
    def __init__(self, bin_path: Path, world: World, port: int, trace: str | None):
        self.world = world
        cfg = {
            "fclk_mhz": FCLK_HZ / 1e6,
            "commands": [
                {"cmd": "load", "core": 0, "bin": str(bin_path)},
                {"cmd": "io_config", "mode": "overwrite"},
                *[{"cmd": "monitor", "signal": "gpio_out", "bit": ln.drive_pin} for ln in world.lines],
                *[{"cmd": "monitor", "signal": "gpio_dir", "bit": ln.drive_pin} for ln in world.lines if ln.single],
                *([{"cmd": "clock", "core": 0, "style": "external",
                     "pin": next(ln.drive_pin for ln in world.lines if ln.single)}]
                  if any(ln.single for ln in world.lines) else []),
                {"cmd": "start", "cores": [0]},
                {"cmd": "serve", "port": port, "mode": "driven", "wait_for_client": True},
            ],
        }
        if trace:
            cfg["trace"] = {"file": trace}
        self.cfg_file = tempfile.NamedTemporaryFile("w", suffix=".jsonc", delete=False)
        json.dump(cfg, self.cfg_file)
        self.cfg_file.close()
        exe = BIOSIM / "build" / "bio_sim"
        if not exe.exists():
            sys.exit(f"bio-sim not built: run `make build` in {BIOSIM}")
        # stdout goes to a file: an unread pipe can fill up and stall the simulator
        self.log = tempfile.NamedTemporaryFile("w+", suffix=".log", delete=False)
        self.proc = subprocess.Popen([str(exe), self.cfg_file.name], cwd=BIOSIM,
                                     stdout=self.log, stderr=subprocess.STDOUT, text=True)
        deadline = time.time() + 15
        while True:
            if self.proc.poll() is not None:
                raise RuntimeError(f"bio-sim exited ({self.proc.returncode}):\n{self._log_tail()}")
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=1)
                break
            except OSError:
                if time.time() > deadline:
                    raise RuntimeError("bio-sim did not open its port:\n" + self._log_tail())
                time.sleep(0.05)
        self.sock.settimeout(60)          # a wedged simulator raises instead of hanging forever
        self.f = self.sock.makefile("r")
        self.cycle = 0
        self.levels = {ln.drive_pin: 0 for ln in world.lines}
        self.sense = {ln.sense_pin: 0 for ln in world.lines}
        banner = self.f.readline()
        if not banner.startswith("# bio-sim ready"):
            raise RuntimeError(f"port {port}: expected bio-sim banner, got {banner!r}\n{self._log_tail()}")
        self.dirs = {ln.drive_pin: 0 for ln in world.lines}
        # the RTL sees sense pins low at reset; settle them to the world's state
        self._resolve(0)

    def _log_tail(self, n: int = 2000) -> str:
        self.log.flush()
        return Path(self.log.name).read_text()[-n:]

    def send(self, s: str):
        self.sock.sendall((s + "\n").encode())

    def fifo_write(self, bank: int, *words: int):
        self.send(f"fifo_write {bank} " + " ".join(f"0x{w & 0xFFFFFFFF:x}" for w in words))

    def _schedule(self, at: int, pin: int, val: int):
        self.send(f"inject_at {at} {pin} {val}")
        self.sense[pin] = val

    def _readline(self) -> list[str]:
        """Next non-event reply. Monitor events can arrive at any point (APB
        transactions advance the clock too), so they are handled here."""
        while True:
            line = self.f.readline()
            if not line:
                raise RuntimeError("bio-sim closed the connection")
            parts = line.split()
            if parts and parts[0] == "evt":      # evt <cycle> gpio_out|gpio_dir <bit> <val>
                cyc, sig, bit, val = int(parts[1]), parts[2], int(parts[3]), int(parts[4])
                if sig == "gpio_dir":
                    self.dirs[bit] = val
                else:
                    self.levels[bit] = val
                self._resolve(cyc, bit)
                self._resolve_single(cyc, bit)
                continue
            return parts

    def stats(self) -> dict:
        self.send("stats")
        p = self._readline()
        return {"cycle": int(p[2]), "late_injects": int(p[4])}

    def _resolve(self, at_cycle: int, changed_pin: int | None = None):
        w = self.world
        for i, ln in enumerate(w.lines):
            v = w.far_end(i, self.levels)
            if v is None:
                continue
            if v != self.sense[ln.sense_pin]:
                rel_to_this = changed_pin is not None and (
                    ln.drive_pin == changed_pin or
                    (ln.bridge is not None and w.lines[ln.bridge].drive_pin == changed_pin))
                d = ln.delay_cycles(w.rng) if rel_to_this and ln.stuck is None else 0
                self._schedule(at_cycle + d, ln.sense_pin, v)

    def _resolve_single(self, at_cycle: int, pin: int):
        """Single-pin line: driven low it reads 0 at once; released, the pull-up
        recharges the pad (plus whatever is touching it) through r_ohm."""
        for ln in self.world.lines:
            if not ln.single or ln.drive_pin != pin:
                continue
            if ln.stuck is not None:
                v, d = ln.stuck, 0
            elif self.dirs[pin]:
                v, d = self.levels[pin], 0
            else:
                v, d = 1, ln.delay_cycles(self.world.rng)
            if v != self.sense[pin]:
                self._schedule(at_cycle + d, pin, v)

    def run(self, n: int):
        self.send(f"run {n}")
        parts = self._readline()
        assert parts[0] == "ran", parts
        # APB transactions (fifo_write/drain) also tick the clock, so take the
        # absolute cycle from the simulator rather than counting ourselves
        self.cycle = int(parts[2])

    def replay_drive(self, pin: int, val: int):
        if self.sense[pin] != val:
            self._schedule(self.cycle, pin, val)

    def drain(self, bank: int) -> list[int]:
        self.send(f"fifo_drain {bank}")
        hdr = self._readline()
        assert hdr[0] == "drain", hdr
        return [int(self._readline()[1], 16) for _ in range(int(hdr[2]))]

    def close(self):
        try:
            self.send("stop")
            self.sock.close()
        finally:
            try:
                self.proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
            os.unlink(self.cfg_file.name)
            self.log.close()
            os.unlink(self.log.name)


# ---------------------------------------------------------------- detector


@dataclass
class Round:
    seq: int
    challenge: int
    mismatch: int
    delays: list[int]
    edges: list[int]
    cycle: int


class Detector:
    """Host-side policy. Mirrors what the Xous tamper service does on silicon."""

    def __init__(self, n: int, enroll_rounds: int = 16, rel_tol: float = 0.10, abs_tol: int = 24,
                 confirm: int = 2):
        self.n, self.enroll_rounds = n, enroll_rounds
        self.rel_tol, self.abs_tol, self.confirm = rel_tol, abs_tol, confirm
        # per-line floor; edge-captured pads have no sampling step (see PAD_FLOOR)
        self.floors = [abs_tol] * n
        self.use_rel = [True] * n        # edge-captured pads: absolute floor only
        # slow baseline tracker, 64x the running mean (EWMA alpha 1/64), clean
        # rounds only: follows thermal drift, not a touch. Integer math mirrors
        # the Xous `mesh` command exactly.
        self.track: list[list[int]] | None = None
        self.samples = [[[], []] for _ in range(n)]     # [line][edge] -> delays
        self.baseline: list[list[float]] | None = None
        self.strikes = [0] * n
        self.armed = False

    def observe(self, r: Round) -> list[dict]:
        """Returns a list of findings (one per suspicious line) for this round."""
        if not self.armed:
            for i in range(self.n):
                self.samples[i][r.edges[i]].append(r.delays[i])
            # Two-pin lines see both edges; single-pin lines only ever rise. An
            # edge with too few samples falls back to the line's overall median.
            if all(len(s[0]) + len(s[1]) >= 3 for s in self.samples) and \
                    sum(len(s[0]) + len(s[1]) for s in self.samples) >= self.enroll_rounds * self.n:
                med = lambda v: sorted(v)[len(v) // 2]
                self.baseline = [[med(s[e]) if len(s[e]) >= 3 else med(s[0] + s[1]) for e in (0, 1)]
                                 for s in self.samples]
                self.armed = True
            return []
        if self.track is None:
            self.track = [[int(b) * 64 for b in line] for line in self.baseline]
        findings = []
        rel_pct = round(self.rel_tol * 100)
        for i in range(self.n):
            reason = None
            e, d = r.edges[i], r.delays[i]
            base = (self.track[i][e] + 32) // 64
            slack = max(base * rel_pct // 100 if self.use_rel[i] else 0, self.floors[i])
            if (r.mismatch >> i) & 1:
                reason = "static-mismatch"
            elif d >= 0x7FFFFFF:
                reason = "no-edge"
            elif d > base + slack:
                reason = "slow-edge"
            elif d + slack < base:
                reason = "fast-edge"
            if reason:
                self.strikes[i] += 1
                findings.append({"line": i, "reason": reason, "delay": d, "baseline": base,
                                 "strikes": self.strikes[i], "tamper": self.strikes[i] >= self.confirm})
            else:
                self.strikes[i] = 0
                self.track[i][e] = self.track[i][e] - self.track[i][e] // 64 + d
        return findings


def classify(findings: list[dict]) -> str:
    reasons = {f["reason"] for f in findings}
    if "no-edge" in reasons or "static-mismatch" in reasons:
        return "cut/short/bridge/replay"
    if "slow-edge" in reasons:
        return "probe (added capacitance)"
    if "fast-edge" in reasons:
        return "bypass (loop shortened)"
    return "?"


# ---------------------------------------------------------------- driver

# Absolute rule for the pad timed by hardware edge capture: on silicon it read
# 52 +-1 counts (drifting to 54 over 7 min, which the tracker follows), unlike
# polled loops, which are sampled in coarse steps.
PAD_FLOOR = 3

DEFAULT_PINS = [(0, 8), (1, 9), (2, 10), (3, 11)]
# bare-board demo: two-pin loops plus one single-pin pad you can touch
BARE_PINS = [(0, 8), (1, 9), (2, 10), (5, 5)]


class MeshSim:
    def __init__(self, lines: int = 4, seed: int = 1, port: int | None = None, trace: str | None = None,
                 settle_cycles: int = 1200, timeout_cycles: int = 4000, pins=None):
        bin_path = ROOT / "bio" / "mesh" / "mesh.bin"
        if not bin_path.exists():
            sys.exit("build the BIO program first: tools/bio-build.sh bio/mesh")
        rng = random.Random(seed)
        # every physical loop is a little different: that's the fingerprint
        pins = pins or DEFAULT_PINS[:lines]
        world_lines = [Line(d, s, c_pf=rng.uniform(15, 35)) if d != s else
                       Line(d, s, r_ohm=47_000.0, c_pf=rng.uniform(6, 10)) for d, s in pins]
        self.world = World(world_lines, rng)
        self.sim = BioSim(bin_path, self.world, port or free_port(), trace)
        self.trng = random.SystemRandom()
        n = len(world_lines)
        self.n = n
        self.sim.fifo_write(2, n, *[1 << ln.drive_pin for ln in world_lines],
                            *[1 << ln.sense_pin for ln in world_lines], settle_cycles, timeout_cycles,
                            next((1 << ln.drive_pin for ln in world_lines if ln.single), 0))
        self.det = Detector(n)
        pad = next((i for i, ln in enumerate(world_lines) if ln.single), None)
        if pad is not None:
            self.det.floors[pad] = PAD_FLOOR
            self.det.use_rel[pad] = False
        self.recording: list[tuple[int, int]] = []     # (cycle offset, value) for replay attacks
        self.outstanding = 0
        # Exactly one challenge in flight: its report is read back before the
        # next one is issued, so every report is bound to a fresh challenge.
        self._challenge()

    def _challenge(self):
        self.sim.fifo_write(2, self.trng.getrandbits(32))
        self.outstanding += 1

    def step(self, quantum: int = 8) -> Round | None:
        """Advance the co-simulation until the BIO reports one round."""
        words: list[int] = []
        it = 0
        while len(words) < self.n + 1:
            self._drive_replays()
            self.sim.run(quantum)
            it += 1
            if it % 16 == 0:
                words += self.sim.drain(3)
            if it > 200_000:
                raise RuntimeError("BIO stopped reporting")
        hdr, rest = words[0], words[1:self.n + 1]
        self._leftover = words[self.n + 1:]
        assert hdr >> 20 == 0xB10, hex(hdr)
        self.outstanding -= 1
        self._challenge()
        rnd = Round(seq=(hdr >> 12) & 0xFF, challenge=0, mismatch=hdr & 0xFFF,
                    delays=[w & 0x7FFFFFF for w in rest], edges=[(w >> 27) & 1 for w in rest],
                    cycle=self.sim.cycle)
        return rnd

    def _drive_replays(self):
        for ln in self.world.lines:
            if ln.replay is not None:
                # attacker plays back what this sense pin did in an earlier session
                if not ln.replay:
                    ln.replay = list(self.recording) or [(0, 0)]
                    ln.replay_t0 = self.sim.cycle
                t = self.sim.cycle - ln.replay_t0
                span = ln.replay[-1][0] + 1
                v = 0
                for off, val in ln.replay:
                    if off <= t % span:
                        v = val
                self.sim.replay_drive(ln.sense_pin, v)

    def close(self):
        self.sim.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--rounds", type=int, default=60)
    ap.add_argument("--lines", type=int, default=4)
    ap.add_argument("--attack", default="ok", help="ok|probe|bypass|cut|gnd|vcc|bridge|replay")
    ap.add_argument("--line", type=int, default=1)
    ap.add_argument("--arg", type=float, default=None)
    ap.add_argument("--at", type=int, default=30, help="round at which the attack starts")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--trace", default=None)
    ap.add_argument("--json", action="store_true", help="emit JSON lines (for the dashboard)")
    ap.add_argument("--bare", action="store_true", help="bare-board layout: line 3 is a single touch pad")
    a = ap.parse_args()

    ms = MeshSim(lines=a.lines, seed=a.seed, trace=a.trace, pins=BARE_PINS if a.bare else None)
    t0 = time.time()
    try:
        for k in range(a.rounds):
            if k == a.at and a.attack != "ok":
                ms.world.apply(a.attack, a.line, a.arg)
            r = ms.step()
            f = ms.det.observe(r)
            tamper = any(x["tamper"] for x in f)
            rec = {"round": k, "seq": r.seq, "cycle": r.cycle, "us": round(r.cycle * NS_PER_CYC / 1000, 2),
                   "mismatch": r.mismatch, "delays": r.delays, "edges": r.edges,
                   "armed": ms.det.armed, "findings": f, "tamper": tamper,
                   "attacks": [ln.attack for ln in ms.world.lines]}
            if a.json:
                print(json.dumps(rec), flush=True)
            else:
                ns = " ".join(f"{d * NS_PER_CYC:6.1f}{'r' if e else 'f'}" if d < 0x7FFFFFF else "  ---- "
                              for d, e in zip(r.delays, r.edges))
                flag = ("TAMPER: " + classify(f)) if tamper else ("suspect" if f else ("armed" if ms.det.armed else "enrolling"))
                print(f"#{k:3d} {rec['us']:9.2f}us  mm={r.mismatch:04b}  {ns}  {flag}")
            if tamper and not a.json:
                print(f"--> zeroize at round {k}, {k - a.at} rounds after the attack began")
                break
    finally:
        ms.close()
    if not a.json:
        print(f"[{time.time() - t0:.1f}s wall]")


if __name__ == "__main__":
    main()
