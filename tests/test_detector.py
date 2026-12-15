"""Unit tests for the tamper detector and the physical wire model (sim/meshworld.py).

No board and no bio-sim needed:  python3 -m unittest discover -s tests -v
"""
import random
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "sim"))
import meshworld as mw  # noqa: E402

TIMEOUT = 0x7FFFFFF


def rnd(delays, edges=None, mismatch=0, seq=0):
    return mw.Round(seq=seq, challenge=0, mismatch=mismatch, delays=list(delays),
                    edges=list(edges if edges is not None else [1] * len(delays)), cycle=0)


def armed(n=2, base=(121, 121), enroll=16, **kw):
    det = mw.Detector(n, enroll_rounds=enroll, **kw)
    for k in range(enroll):
        assert det.observe(rnd(base, seq=k)) == []
    assert det.armed
    return det


class Enrollment(unittest.TestCase):
    def test_arms_after_enough_samples(self):
        det = mw.Detector(2, enroll_rounds=16)
        for k in range(15):
            det.observe(rnd([121, 140], seq=k))
            self.assertFalse(det.armed)
        self.assertEqual(det.observe(rnd([121, 140])), [])   # the arming round reports nothing
        self.assertTrue(det.armed)
        self.assertEqual(det.baseline, [[121, 121], [140, 140]])

    def test_separate_baselines_per_edge(self):
        det = mw.Detector(1, enroll_rounds=8)
        for k in range(8):
            det.observe(rnd([100 if k % 2 else 120], edges=[k % 2]))
        self.assertEqual(det.baseline, [[120, 100]])


class Rules(unittest.TestCase):
    def test_clean_round_inside_the_band(self):
        det = armed()
        self.assertEqual(det.observe(rnd([121 + 24, 121 - 24])), [])   # band = max(10 %, 24 cycles)

    def test_slow_edge_needs_two_rounds_in_a_row(self):
        det = armed()
        first = det.observe(rnd([160, 121]))
        self.assertEqual([(f["line"], f["reason"], f["tamper"]) for f in first], [(0, "slow-edge", False)])
        second = det.observe(rnd([160, 121]))
        self.assertEqual([(f["line"], f["reason"], f["tamper"]) for f in second], [(0, "slow-edge", True)])

    def test_isolated_spike_never_confirms(self):
        det = armed()
        for _ in range(5):
            self.assertFalse(any(f["tamper"] for f in det.observe(rnd([160, 121]))))
            self.assertEqual(det.observe(rnd([121, 121])), [])

    def test_fast_edge_is_a_bypass(self):
        det = armed()
        self.assertEqual(det.observe(rnd([60, 121]))[0]["reason"], "fast-edge")

    def test_static_mismatch_beats_good_timing(self):
        det = armed()
        self.assertEqual(det.observe(rnd([121, 121], mismatch=0b10))[0]["reason"], "static-mismatch")

    def test_missing_edge(self):
        det = armed()
        self.assertEqual(det.observe(rnd([TIMEOUT, 121]))[0]["reason"], "no-edge")

    def test_classify(self):
        self.assertEqual(mw.classify([{"reason": "slow-edge"}]), "probe (added capacitance)")
        self.assertEqual(mw.classify([{"reason": "fast-edge"}]), "bypass (loop shortened)")
        self.assertEqual(mw.classify([{"reason": "static-mismatch"}]), "cut/short/bridge/replay")


class EdgeCapturedPad(unittest.TestCase):
    """The silicon pad rule: absolute band of PAD_FLOOR counts, no percentage."""

    def pad(self):
        det = mw.Detector(1, enroll_rounds=16)
        det.floors[0], det.use_rel[0] = mw.PAD_FLOOR, False
        for _ in range(16):
            det.observe(rnd([52]))
        return det

    def test_three_counts_is_clean_four_is_not(self):
        det = self.pad()
        self.assertEqual(det.observe(rnd([55])), [])
        self.assertEqual(det.observe(rnd([56]))[0]["reason"], "slow-edge")

    def test_touch_on_silicon_confirms(self):
        det = self.pad()                       # docs/silicon: untouched 52, fingertip 56 then 57
        det.observe(rnd([56]))
        self.assertTrue(det.observe(rnd([57]))[0]["tamper"])

    def test_tracker_follows_slow_drift(self):
        det = self.pad()
        for d in [53] * 200 + [54] * 200 + [55] * 200:   # thermal drift, one count at a time
            self.assertEqual(det.observe(rnd([d])), [])
        self.assertEqual(det.observe(rnd([57])), [])    # 52 + 3 would flag; the tracked 55 + 3 does not


class WireModel(unittest.TestCase):
    def delay(self, line, seed=7):
        return line.delay_cycles(random.Random(seed))     # same seed, same jitter

    def test_rc_delay(self):
        # 10 kOhm x 25 pF: 50 % crossing at RC ln 2 = 173 ns = 121 counts, +2 for the input synchronizer
        line = mw.Line(0, 8, c_pf=25.0)
        self.assertAlmostEqual(line.delay_cycles(random.Random(0)), 123, delta=2)

    def test_probe_slows_and_bypass_speeds_up(self):
        w = mw.World([mw.Line(0, 8, c_pf=25.0)])
        base = self.delay(w.lines[0])
        w.apply("probe", 0, 15.0)
        self.assertGreater(self.delay(w.lines[0]), base + 60)
        w.apply("bypass", 0, 0.25)
        self.assertLess(self.delay(w.lines[0]), base / 2)

    def test_static_levels(self):
        w = mw.World([mw.Line(0, 8), mw.Line(1, 9)])
        levels = {0: 0, 1: 1}
        self.assertEqual(w.far_end(0, levels), 0)
        w.apply("cut", 0)
        self.assertEqual(w.far_end(0, levels), 1)        # floats to the pull-up
        w.apply("gnd", 0)
        self.assertEqual(w.far_end(0, {0: 1, 1: 1}), 0)
        w.apply("bridge", 0, 1)
        self.assertEqual(w.far_end(1, levels), 0)        # wired-AND: 1 & 0
        self.assertEqual(w.far_end(1, {0: 1, 1: 1}), 1)  # invisible when both drive the same level

    def test_reset_clears_an_attack(self):
        w = mw.World([mw.Line(0, 8)])
        w.apply("cut", 0)
        w.reset(0)
        self.assertEqual(w.far_end(0, {0: 0}), 0)


if __name__ == "__main__":
    unittest.main()
