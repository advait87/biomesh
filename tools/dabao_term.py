#!/usr/bin/env python3
"""Tiny Dabao console client: send one line, print what comes back.

    tools/dabao_term.py /dev/cu.usbmodemXXXX "mesh status" [--wait 2]
"""
import argparse, sys, time
import serial

ap = argparse.ArgumentParser()
ap.add_argument("port")
ap.add_argument("line", nargs="?", default="")
ap.add_argument("--wait", type=float, default=1.5, help="seconds to keep reading after sending")
ap.add_argument("--until", default=None, help="stop early once this text appears")
a = ap.parse_args()

with serial.Serial(a.port, 1_000_000, timeout=0.1, write_timeout=2) as s:
    s.reset_input_buffer()
    s.write((a.line + "\r\n").encode())
    end, buf = time.time() + a.wait, b""
    while time.time() < end:
        chunk = s.read(4096)
        if chunk:
            buf += chunk
            sys.stdout.write(chunk.decode(errors="replace")); sys.stdout.flush()
            if a.until and a.until.encode() in buf:
                break
