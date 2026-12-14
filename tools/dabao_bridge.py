#!/usr/bin/env python3
"""Hold one serial session to the Dabao console open, like a terminal would.

    tools/dabao_bridge.py [--log console.log] [--cmd console.cmd]

Opening and closing the USB serial port for every command (what a one-shot
client does) wedged the Xous USB console on our board twice. This keeps a
single session: everything the board prints is appended to the log file, and
each line written to the command FIFO is sent to the console. It reconnects
when the board reboots or re-enumerates.

    echo "mesh scan 40" > console.cmd ; tail -f console.log
"""
import argparse
import glob
import os
import threading
import time

import serial

ap = argparse.ArgumentParser()
ap.add_argument("--log", default="console.log")
ap.add_argument("--cmd", default="console.cmd")
a = ap.parse_args()

if not os.path.exists(a.cmd):
    os.mkfifo(a.cmd)
log = open(a.log, "ab", buffering=0)
port_lock = threading.Lock()
port: serial.Serial | None = None


def note(msg: str):
    log.write(f"\n[bridge {time.strftime('%H:%M:%S')}] {msg}\n".encode())


def reader():
    global port
    while True:
        if port is None:
            devs = sorted(glob.glob("/dev/cu.usbmodem*"))
            if not devs:
                time.sleep(0.5)
                continue
            try:
                p = serial.Serial(devs[0], 1_000_000, timeout=0.1, write_timeout=2)
            except (serial.SerialException, OSError) as e:
                note(f"open {devs[0]} failed: {e}")
                time.sleep(1)
                continue
            with port_lock:
                port = p
            note(f"connected {devs[0]}")
        try:
            chunk = port.read(4096)
            if chunk:
                log.write(chunk)
        except (serial.SerialException, OSError) as e:
            note(f"disconnected: {e}")
            with port_lock:
                try:
                    port.close()
                except Exception:
                    pass
                port = None
            time.sleep(0.5)


threading.Thread(target=reader, daemon=True).start()
while True:
    with open(a.cmd, "r") as fifo:          # blocks until a writer opens it
        for line in fifo:
            line = line.rstrip("\r\n")
            with port_lock:
                p = port
            if p is None:
                note(f"not connected, dropped command: {line!r}")
                continue
            note(f"send: {line}")
            try:
                p.write((line + "\r\n").encode())
            except (serial.SerialException, OSError) as e:
                note(f"write failed: {e}")
