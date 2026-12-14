#!/usr/bin/env bash
# Send one command through dabao_bridge and print the console output it produced.
#   tools/dabao_run.sh "<command>" [until-text] [timeout-s]   (run in the bridge's log dir)
set -u
LOG=console.log; CMD=console.cmd
start=$(wc -c < "$LOG")
echo "$1" > "$CMD"
until="${2:-[console]}"; t="${3:-20}"
for _ in $(seq 1 $((t*4))); do
    sleep 0.25
    tail -c +$((start+1)) "$LOG" | grep -qF -- "$until" && break
done
sleep 0.3
tail -c +$((start+1)) "$LOG"
