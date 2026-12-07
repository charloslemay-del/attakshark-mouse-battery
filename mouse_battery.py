#!/usr/bin/env python3
"""
Universal Attack Shark Mouse Battery Checker
Command Line and Graphical Interface.
"""

import argparse
import json
import sys

from battery_reader import query_mouse_battery


def print_cli(json_mode=False):
    info = query_mouse_battery()
    if json_mode:
        print(json.dumps(info, indent=2))
        return

    print("=" * 48)
    print("   ATTACK SHARK MOUSE BATTERY STATUS")
    print("=" * 48)

    if not info["connected"]:
        print("Status:       [DISCONNECTED]")
        print(f"Details:      {info['detail']}")
        print("=" * 48)
        sys.exit(1)

    pct = info["percentage"]
    charging = info["charging"]
    conn_type = info.get("connection_type") or "2.4G Wireless"
    charging_text = "Charging (Dock/Cable)" if charging else "Operating on Battery"

    print(f"Device:       {info['model']}")
    print(f"Connection:   {conn_type}")
    if pct is None:
        print("Battery:      N/A (Driver gauge unavailable)")
        print(f"Power State:  {charging_text}")
        print(f"Hint:         {info['detail']}")
    else:
        bar_len = 20
        filled = int(round((pct / 100.0) * bar_len))
        bar = "[" + "#" * filled + "-" * (bar_len - filled) + "]"
        print(f"Battery:      {pct}% {bar}")
        print(f"Power State:  {charging_text}")
    print("=" * 48)


def main():
    parser = argparse.ArgumentParser(description="Universal Attack Shark Mouse Battery Monitor")
    parser.add_argument("-c", "--cli", action="store_true", help="Print battery status to terminal and exit")
    parser.add_argument("-j", "--json", action="store_true", help="Output battery data in JSON format")

    args = parser.parse_args()

    if args.cli or args.json:
        print_cli(json_mode=args.json)
    else:
        try:
            import gui
            gui.main()
        except ImportError as e:
            print("Failed to start GUI, falling back to CLI:", e)
            print_cli()


if __name__ == "__main__":
    main()
