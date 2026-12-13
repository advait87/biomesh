#!/usr/bin/env python3
"""Live dashboard for the BIO tamper mesh co-simulation.

    python3 sim/serve.py            # then open http://127.0.0.1:8077

Runs meshworld (BIO RTL in bio-sim + physical wire model) continuously and
streams every round to the browser over Server-Sent Events. Buttons in the
page apply physical attacks to the simulated mesh; the detector enrolls,
arms, and zeroizes the simulated vault exactly as the on-chip `mesh watch`
command does. Stdlib only.
"""
from __future__ import annotations

import argparse
import json
import queue
import secrets
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import meshworld as mw  # noqa: E402

PAGE = HERE.parent / "web" / "index.html"


class Engine:
    def __init__(self, layout: str, pace: float):
        self.layout, self.pace = layout, pace
        self.lock = threading.Lock()
        self.subs: list[queue.Queue] = []
        self.cmds: queue.Queue = queue.Queue()
        self.port = 5590
        self._new_session()
        threading.Thread(target=self._loop, daemon=True).start()

    def _new_session(self):
        pins = mw.BARE_PINS if self.layout == "bare" else mw.DEFAULT_PINS
        self.port += 1
        self.ms = mw.MeshSim(pins=pins, seed=secrets.randbits(16), port=self.port)
        self.k = 0
        self.vault = {"state": "SEALED", "fp": f"{secrets.randbits(32):08x}", "events": []}
        self.halted = False
        self.lines_meta = [{"drive": ln.drive_pin, "sense": ln.sense_pin, "single": ln.single,
                            "c_pf": round(ln.c_pf, 1), "r_ohm": ln.r_ohm} for ln in self.ms.world.lines]

    def publish(self, msg: dict):
        data = json.dumps(msg)
        for q in list(self.subs):
            q.put(data)

    def _loop(self):
        while True:
            try:
                while True:
                    cmd = self.cmds.get_nowait()
                    self._handle(cmd)
            except queue.Empty:
                pass
            if self.halted:
                time.sleep(0.05)
                continue
            r = self.ms.step()
            f = self.ms.det.observe(r)
            tamper = any(x["tamper"] for x in f)
            msg = {"type": "round", "k": self.k, "us": round(r.cycle * mw.NS_PER_CYC / 1000, 2),
                   "seq": r.seq, "mismatch": r.mismatch,
                   "ns": [round(d * mw.NS_PER_CYC, 1) if d < 0x7FFFFFF else None for d in r.delays],
                   "edges": r.edges, "armed": self.ms.det.armed, "findings": f,
                   "baseline_ns": [[round(b * mw.NS_PER_CYC, 1) for b in e] for e in self.ms.det.baseline]
                   if self.ms.det.baseline else None,
                   "attacks": [ln.attack for ln in self.ms.world.lines], "tamper": tamper}
            if tamper:
                first = next(x for x in f if x["tamper"])
                self.vault["state"] = "ZEROIZED"
                self.vault["events"].append({"round": self.k, "line": first["line"], "reason": first["reason"],
                                             "verdict": mw.classify(f), "us": msg["us"]})
                self.halted = True
            msg["vault"] = self.vault
            self.publish(msg)
            self.k += 1
            time.sleep(self.pace)

    def _handle(self, cmd: dict):
        kind = cmd.get("cmd")
        if kind == "attack":
            self.ms.world.apply(cmd["attack"], int(cmd["line"]), cmd.get("arg"))
            self.publish({"type": "log", "text": f"attack: {cmd['attack']} on line {cmd['line']}"})
        elif kind == "heal":
            for i in range(len(self.ms.world.lines)):
                self.ms.world.reset(i)
            self.publish({"type": "log", "text": "all attacks removed"})
        elif kind == "reseal":
            self.ms.close()
            self._new_session()
            self.publish({"type": "hello", "lines": self.lines_meta, "layout": self.layout})
            self.publish({"type": "log", "text": "new session: fresh secret sealed, re-enrolling mesh"})
        elif kind == "layout":
            self.layout = cmd.get("layout", "loops")
            self._handle({"cmd": "reseal"})


def make_handler(engine: Engine):
    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            if self.path in ("/", "/index.html"):
                body = PAGE.read_bytes()
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            elif self.path == "/events":
                q: queue.Queue = queue.Queue()
                engine.subs.append(q)
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Cache-Control", "no-cache")
                self.end_headers()
                try:
                    hello = {"type": "hello", "lines": engine.lines_meta, "layout": engine.layout}
                    self.wfile.write(f"data: {json.dumps(hello)}\n\n".encode())
                    while True:
                        self.wfile.write(f"data: {q.get()}\n\n".encode())
                        self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError):
                    pass
                finally:
                    engine.subs.remove(q)
            else:
                self.send_error(404)

        def do_POST(self):
            if self.path != "/cmd":
                return self.send_error(404)
            n = int(self.headers.get("Content-Length", 0))
            engine.cmds.put(json.loads(self.rfile.read(n) or b"{}"))
            self.send_response(204)
            self.end_headers()

    return H


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8077)
    ap.add_argument("--layout", choices=["loops", "bare"], default="loops")
    ap.add_argument("--pace", type=float, default=0.08, help="seconds between rounds (for humans)")
    a = ap.parse_args()
    engine = Engine(a.layout, a.pace)
    srv = ThreadingHTTPServer(("127.0.0.1", a.port), make_handler(engine))
    print(f"dashboard: http://127.0.0.1:{a.port}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
