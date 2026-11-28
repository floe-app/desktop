#!/usr/bin/env python3
"""Benchmark the checkout's public Recording API, not a hand-copied FFmpeg command.

Linux only; requires the repo's offline Cargo dependencies, bash, xvfb-run/xauth,
xdotool, ffplay, ffmpeg and ffprobe. Only the private Xvfb is ever recorded.
Run this same script with --repo pointing at each checkout to compare revisions.
Set FLOE_CAPTURE_NATIVE=1 to measure the uncapped path. CPU is user + system
seconds for the driver and its reaped children (includes ffmpeg and ffprobe;
excludes test animation, X server, Cargo, and the validation pass below).

Reference run: FFmpeg 7.1.5 on Linux/Xvfb, one moving 640x360 test pattern at
30 fps. Medians of three captures, stopped 2 seconds after Recording. Columns
are start->Recording (ms), stop->Saved (ms), and CPU seconds / media second:

    1920x1080, equal output:  328 -> 165    255 -> 122    0.69 -> 0.62
    2560x1440, default cap:   352 -> 170    320 -> 128    1.18 -> 0.76

All default runs decoded at ~30 fps (70 frames/2.333 s before; 62/2.066 s
after). The hold starts at the ready signal, so the earlier signal also means
less media in the file. The large-display row includes fewer encoded pixels;
the device still reads the entire desktop. A short opt-out run retained
2560x1440. This measures reported readiness and saving, not display-to-file
latency. For native acceptance, check cursor/click alignment at each monitor
edge, especially with negative origins and mixed DPI; these are not GDI timings.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


DRIVER = """
use floe_capture::{Recording, State};
use std::{thread::sleep, time::{Duration, Instant}};
fn main() {
    let start = Instant::now();
    let r = Recording::start(Default::default()).unwrap();
    loop {
        match r.status() {
            State::Recording(_) => break,
            State::Starting => assert!(start.elapsed().as_secs() < 30),
            other => panic!("unexpected {other:?}"),
        }
        sleep(Duration::from_millis(2));
    }
    let ready = start.elapsed();
    sleep(Duration::from_millis(std::env::args().nth(1).unwrap().parse().unwrap()));
    let stop = Instant::now();
    r.stop();
    loop {
        match r.status() {
            State::Saved(_) => break,
            State::Finalizing => assert!(stop.elapsed().as_secs() < 20),
            other => panic!("unexpected {other:?}"),
        }
        sleep(Duration::from_millis(2));
    }
    println!("ready_ms={} stop_to_saved_ms={}", ready.as_millis(), stop.elapsed().as_millis());
}
"""

RUN = """
set -eu
ffplay -v error -nostats -an -window_title FloeBench -left 0 -top 0 -f lavfi \
    -i 'testsrc2=size=640x360:rate=30' >/dev/null 2>&1 &
anim=$!
trap 'kill "$anim" 2>/dev/null || :; wait "$anim" 2>/dev/null || :' EXIT
for i in {1..100}; do
    if xdotool search --onlyvisible --name '^FloeBench$' >/dev/null; then break; fi
    kill -0 "$anim"; sleep 0.05
done
xdotool search --onlyvisible --name '^FloeBench$' >/dev/null
TIMEFORMAT='cpu_user_s=%U cpu_system_s=%S'
time "$1" "$2"
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--size', default='2560x1440')
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--hold-ms', type=int, default=2000, help='recording time after ready')
    args = parser.parse_args()
    if not re.fullmatch(r'[1-9]\d*x[1-9]\d*', args.size) or min(args.runs, args.hold_ms) < 1:
        parser.error('expected positive dimensions, runs, and hold time')
    repo = args.repo.resolve()
    with tempfile.TemporaryDirectory(prefix='floe-capture-bench-') as temp:
        tmp = Path(temp)
        dep = json.dumps(str(repo / 'crates/floe-capture'))
        (tmp / 'Cargo.toml').write_text(
            '[package]\nname="capture-bench"\nversion="0.1.0"\nedition="2024"\n'
            f'[dependencies]\nfloe-capture={{path={dep}}}\n')
        # Seed resolution with the repo lockfile; only this scratch copy can change.
        (tmp / 'Cargo.lock').write_bytes((repo / 'Cargo.lock').read_bytes())
        (tmp / 'src').mkdir()
        (tmp / 'src/main.rs').write_text(DRIVER)
        env = dict(os.environ, XDG_SESSION_TYPE='x11', SDL_VIDEODRIVER='x11', SDL_AUDIODRIVER='dummy')
        for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET'):
            env.pop(key, None)
        target = Path(env.get('CARGO_TARGET_DIR', tmp / 'target')).resolve()
        env['CARGO_TARGET_DIR'] = str(target)
        subprocess.run(['cargo', 'build', '--offline', '--manifest-path', tmp / 'Cargo.toml'],
                       cwd=repo, env=env, check=True)
        for run in range(1, args.runs + 1):
            lib = tmp / f'library-{run}'
            env['FLOE_LIBRARY'] = str(lib)
            print(f'run={run} input={args.size}', flush=True)
            subprocess.run(['xvfb-run', '-a', '-s', f'-screen 0 {args.size}x24 -nolisten tcp',
                            'bash', '-c', RUN, 'bench', target / 'debug/capture-bench',
                            str(args.hold_ms)], env=env, check=True)
            [take] = lib.glob('Take-*/take.json')
            print(subprocess.check_output([
                'ffprobe', '-v', 'error', '-count_frames', '-select_streams', 'v:0',
                '-show_entries', 'stream=width,height,nb_read_frames:format=duration',
                '-of', 'compact=p=0', take.with_name('source.mkv')], text=True).strip())
            for line in take.with_name('capture.log').read_text(errors='replace').splitlines():
                if line.startswith('floe capture:'):
                    print(line)


if __name__ == '__main__':
    main()
