#!/usr/bin/env python3
"""Inspect a local Floe take's packet timing without decoding frames or reading pointer samples.

python scripts/inspect-take.py <take directory> [--ffprobe path/to/ffprobe.exe]
Only anonymous aggregate measurements are printed. No files are written or sent.
"""
from __future__ import annotations

import argparse
import collections
import json
import math
import shutil
import subprocess
import sys
from fractions import Fraction
from pathlib import Path


def packet_timing(lines, rate):
    """Summarize decode-order timestamps. Use DTS (not PTS) for reordered codecs."""
    prev = None
    packets = missing = reversals = gaps = 0
    histogram = collections.Counter()
    largest = 0.0
    for raw in lines:
        value = raw.strip()
        if not value:
            continue
        packets += 1
        try:
            dts = float(value)
            if not math.isfinite(dts):
                raise ValueError()
        except ValueError:
            missing += 1
            prev = None
            continue
        if prev is not None:
            delta = dts - prev
            if delta <= 0:
                reversals += 1
            else:
                ms = delta * 1000
                # ms bins, plus a single overflow bin for intervals >= 60s.
                histogram[min(60_000, round(ms))] += 1
                largest = max(largest, ms)
                if rate and delta > 1.5 / rate:
                    gaps += 1
        prev = dts
    intervals = sum(histogram.values())
    p95 = None
    if intervals:
        target = math.ceil(intervals * .95)
        for key in sorted(histogram):
            target -= histogram[key]
            if target <= 0:
                p95 = key
                break
    return dict(packets=packets, missing_dts=missing, nonincreasing_dts=reversals,
                p95_interval_ms_capped_at_60000=p95,
                max_interval_ms=round(largest, 2) if intervals else None,
                gaps_over_1_5_nominal_frames=gaps if rate and intervals else None)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('take', type=Path, help='folder containing source.mkv')
    p.add_argument('--ffprobe', help='explicit ffprobe executable (otherwise PATH)')
    args = p.parse_args()
    source = (args.take / 'source.mkv').resolve()
    if not source.is_file():
        p.exit(2, 'No source.mkv in that take directory.\n')
    probe = args.ffprobe or shutil.which('ffprobe')
    if not probe:
        p.exit(2, 'ffprobe not found. Pass --ffprobe with the path to your copy.\n')
    # Pass only the local source as an input. Never follow nested network references.
    base = [probe, '-v', 'error', '-protocol_whitelist', 'file', '-f', 'matroska', '-select_streams', 'v:0']
    cmd = base + ['-show_entries', 'stream=codec_name,width,height,avg_frame_rate:format=duration', '-of', 'json', str(source)]
    meta = subprocess.run(cmd, capture_output=True, check=True, timeout=30)
    parsed = json.loads(meta.stdout)
    streams = parsed.get('streams', [])
    if not streams:
        p.exit(2, 'No video stream in source.mkv.\n')
    v = streams[0]
    try:
        rate = float(Fraction(v.get('avg_frame_rate', '0/1')))
    except (ValueError, ZeroDivisionError):
        rate = 0
    cmd = base + ['-show_packets', '-show_entries', 'packet=dts_time', '-of', 'csv=p=0', str(source)]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True) as child:
        timings = packet_timing(child.stdout, rate)
        if child.wait():
            p.exit(1, 'ffprobe could not finish scanning the source.\n')
    result = dict(source=dict(codec=v.get('codec_name'), width=v.get('width'), height=v.get('height'),
                              reported_fps=round(rate, 4) or None, duration_s=parsed.get('format', {}).get('duration')),
                  timing=timings)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    try:
        main()
    except (OSError, subprocess.SubprocessError, ValueError):
        sys.exit('Could not inspect this source with the specified ffprobe.')
