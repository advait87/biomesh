#!/usr/bin/env python3
"""Reproducible attack matrix: every attack x every line x several meshes.

    python3 sim/attack_matrix.py [--seeds 5] [--clean-rounds 2000]

Each trial co-simulates the BIO RTL against a freshly randomized physical
mesh (different loop capacitances = different fingerprint), lets the detector
enroll and arm, applies one attack, and records how many probe rounds pass
before the vault is zeroized. Clean runs measure the false-alarm rate.
Writes docs/attack-matrix.md and docs/attack-matrix.json.
"""
from __future__ import annotations

import argparse
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import meshworld as mw  # noqa: E402

ATTACKS = [
    ("probe", 15.0, "10x scope probe on the wire (+15 pF)"),
    ("probe", 5.0, "light touch / fine probe (+5 pF)"),
    ("bypass", 0.25, "jumper bridging 75% of the loop"),
    ("cut", None, "wire severed"),
    ("gnd", None, "wire shorted to GND"),
    ("vcc", None, "wire shorted to 3V3"),
    ("bridge", None, "two loops shorted together"),
    ("replay", None, "loop cut, sense pin fed a recording"),
]
ATTACK_AT = 48
MAX_AFTER = 40


def trial(attack, arg, line, seed, port, pins=None):
    ms = mw.MeshSim(seed=seed, pins=pins)
    try:
        for k in range(ATTACK_AT + MAX_AFTER):
            if k == ATTACK_AT:
                if not ms.det.armed:
                    return {"error": "not armed"}
                ms.world.apply(attack, line, arg)
            r = ms.step()
            f = ms.det.observe(r)
            if any(x["tamper"] for x in f):
                if k < ATTACK_AT:
                    return {"false_alarm": k}
                return {"rounds": k - ATTACK_AT + 1, "us": (r.cycle * mw.NS_PER_CYC / 1000),
                        "verdict": mw.classify(f)}
        return {"missed": True}
    finally:
        ms.close()


def clean(seed, rounds, port, pins=None):
    ms = mw.MeshSim(seed=seed, pins=pins)
    alarms = suspects = armed_at = 0
    round_us = []
    try:
        last = 0
        for k in range(rounds):
            r = ms.step()
            round_us.append((r.cycle - last) * mw.NS_PER_CYC / 1000)
            last = r.cycle
            f = ms.det.observe(r)
            if ms.det.armed and not armed_at:
                armed_at = k
            suspects += bool(f)
            alarms += any(x["tamper"] for x in f)
    finally:
        ms.close()
    return {"rounds": rounds, "alarms": alarms, "suspect_rounds": suspects, "armed_at": armed_at,
            "round_us": statistics.median(round_us[5:])}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seeds", type=int, default=5)
    ap.add_argument("--clean-rounds", type=int, default=2000)
    ap.add_argument("--rel", type=float, default=0.10, help="detector relative tolerance")
    ap.add_argument("--abs", type=int, default=16, help="detector absolute tolerance (cycles)")
    ap.add_argument("--port-base", type=int, default=5700, help="bio-sim ports (use distinct ranges to run in parallel)")
    ap.add_argument("--no-write", action="store_true", help="print only; don't overwrite docs/")
    a = ap.parse_args()
    mw.Detector.__init__.__defaults__ = (16, a.rel, a.abs, 2)
    port = a.port_base
    results = []
    for attack, arg, desc in ATTACKS:
        rows = []
        for seed in range(1, a.seeds + 1):
            for line in range(4):
                port += 1
                res = trial(attack, arg, line, seed, port)
                rows.append(res)
        detected = [r for r in rows if "rounds" in r]
        results.append({
            "attack": attack, "arg": arg, "desc": desc, "trials": len(rows),
            "detected": len(detected),
            "missed": sum(1 for r in rows if r.get("missed")),
            "false_alarms": sum(1 for r in rows if "false_alarm" in r),
            "rounds_median": statistics.median([r["rounds"] for r in detected]) if detected else None,
            "rounds_max": max([r["rounds"] for r in detected]) if detected else None,
        })
        print(f"{attack:7s} {desc:40s} {len(detected)}/{len(rows)} detected", flush=True)

    cleans = []
    for seed in range(1, a.seeds + 1):
        port += 1
        cleans.append(clean(seed, a.clean_rounds, port))
        print(f"clean seed {seed}: {cleans[-1]}", flush=True)
    bare = []
    for seed in range(1, a.seeds + 1):
        for extra in (5.0, 30.0):
            port += 1
            bare.append({"extra_pf": extra, **trial("probe", extra, 3, seed, port, pins=mw.BARE_PINS)})
    port += 1
    bare_clean = clean(1, a.clean_rounds, port, pins=mw.BARE_PINS)

    round_us = statistics.median(c["round_us"] for c in cleans)
    out = {"attacks": results, "clean": cleans, "bare_touch": bare, "bare_clean": bare_clean,
           "round_us": round_us}
    docs = HERE.parent / "docs"
    docs.mkdir(exist_ok=True)
    if not a.no_write:
        (docs / "attack-matrix.json").write_text(json.dumps(out, indent=1))

    total_clean = sum(c["rounds"] for c in cleans) + bare_clean["rounds"]
    total_alarms = sum(c["alarms"] for c in cleans) + bare_clean["alarms"]
    md = ["# Attack matrix (BIO RTL co-simulation)", "",
          f"Generated by `python3 sim/attack_matrix.py --seeds {a.seeds} --clean-rounds {a.clean_rounds} --rel {a.rel} --abs {a.abs}`.",
          f"Each trial: a freshly randomized 4-loop mesh (loop C drawn from 15-35 pF, 10 kΩ drive), "
          f"{ATTACK_AT} rounds to enroll and arm, then one attack on one line. "
          f"Detector: ±{a.rel*100:g} % / {a.abs}-cycle band, 2 consecutive strikes to confirm. "
          f"One probe round takes ≈{round_us:.1f} µs of simulated time.", "",
          "| attack | what it models | detected | median rounds | worst rounds |",
          "|---|---|---|---|---|"]
    for r in results:
        name = r["attack"] + (f" ({r['arg']:g})" if r["arg"] is not None else "")
        md.append(f"| {name} | {r['desc']} | {r['detected']}/{r['trials']} | {r['rounds_median']} | {r['rounds_max']} |")
    bd = [b for b in bare if "rounds" in b]
    md += ["", f"**Bare-board touch pad** (single-pin line, 47 kΩ pull-up, 6-10 pF pad): "
           f"{len(bd)}/{len(bare)} touches detected (+5 pF and +30 pF), "
           f"median {statistics.median([b['rounds'] for b in bd]) if bd else '-'} rounds.",
           "", f"**False alarms:** {total_alarms} in {total_clean} clean armed rounds "
           f"({len(cleans)} loop meshes + 1 bare-board layout)."]
    if not a.no_write:
        (docs / "attack-matrix.md").write_text("\n".join(md) + "\n")
    print("\n".join(md))


if __name__ == "__main__":
    main()
