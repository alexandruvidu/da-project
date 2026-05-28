#!/usr/bin/env python3
"""
Schedules a one-time cron job to clear expired commitments 1 hour after
an election ends.

Run this once immediately after creating an election:
    python3 schedule_cleanup.py --election-id 3 --end-time 1747000000

Requirements: crontab (standard on macOS/Linux)
"""

import argparse
import datetime
import os
import subprocess
import sys

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
CLEAR_SCRIPT = os.path.join(SCRIPT_DIR, "clear_expired_commitments.py")
LOG_FILE = "/tmp/clear_commitments.log"


def main():
    parser = argparse.ArgumentParser(description="Schedule cleanup cron job for an election")
    parser.add_argument("--election-id", type=int, required=True)
    parser.add_argument("--end-time", type=int, required=True, help="Election end_time as Unix timestamp")
    args = parser.parse_args()

    # Schedule 1 hour after end_time
    run_at = datetime.datetime.utcfromtimestamp(args.end_time + 3600)
    cron_time = f"{run_at.minute} {run_at.hour} {run_at.day} {run_at.month} *"
    cron_cmd = (
        f"cd {SCRIPT_DIR} && python3 {CLEAR_SCRIPT} "
        f"--election-id {args.election_id} >> {LOG_FILE} 2>&1"
    )
    cron_entry = f"{cron_time} {cron_cmd}"

    # Read existing crontab, append new entry, write back
    existing = subprocess.run(["crontab", "-l"], capture_output=True, text=True)
    current = existing.stdout if existing.returncode == 0 else ""

    if cron_cmd in current:
        print(f"Cron job for election {args.election_id} already scheduled.")
        return

    new_crontab = current.rstrip("\n") + "\n" + cron_entry + "\n"
    proc = subprocess.run(["crontab", "-"], input=new_crontab, text=True, capture_output=True)
    if proc.returncode != 0:
        print(f"ERROR writing crontab: {proc.stderr}", file=sys.stderr)
        sys.exit(1)

    print(f"Scheduled cleanup for election {args.election_id}")
    print(f"  Runs at: {run_at.strftime('%Y-%m-%d %H:%M')} UTC ({run_at.timestamp():.0f})")
    print(f"  Cron entry: {cron_entry}")
    print(f"  Log: {LOG_FILE}")


if __name__ == "__main__":
    main()
