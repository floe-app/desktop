#!/usr/bin/env python3
"""Linux-only UI CPU smoke test; ALWAYS creates a private Xvfb. No host desktop input.
python bench-studio-x11.py path/to/floe
Compares mean UI CPU per wall second during recording with the studio visible.
Only measures the Floe process (not FFmpeg, the X server or other applications).
"""
import argparse, json, os, pathlib, subprocess as sp, sys, tempfile, time
P = pathlib.Path

def cli():
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('app',type=P);ap.add_argument('--isolated',action='store_true');a=ap.parse_args()
    if not a.isolated:
        e=dict(os.environ, XDG_SESSION_TYPE='x11');[e.pop(k,None) for k in ('WAYLAND_DISPLAY','WAYLAND_SOCKET','DISPLAY')]
        return sp.run(['xvfb-run','-a','-s','-screen 0 1280x800x24 -nolisten tcp',sys.executable,__file__,'--isolated',str(a.app.resolve())],env=e).returncode
    return bench(a.app)

def bench(app):
    with tempfile.TemporaryDirectory(prefix='floe-ui-bench-') as t:
        rt=P(t)/'runtime';rt.mkdir(mode=0o700);library=P(t)/'lib'; env=dict(os.environ,XDG_RUNTIME_DIR=str(rt),FLOE_LIBRARY=str(library));
        with sp.Popen([app],env=env,stdout=sp.DEVNULL,stderr=sp.DEVNULL) as proc:
            try:
                for _ in range(150):
                    w=sp.run(['xdotool','search','--onlyvisible','--name','^Floe \\| Capture studio$'],capture_output=True,text=True)
                    if w.returncode==0: break
                    if proc.poll() is not None: raise RuntimeError('app exited')
                    time.sleep(.1)
                assert w.returncode==0,'no visible studio';win=w.stdout.splitlines()[0];sp.run(['xdotool','windowfocus','--sync',win],check=True)
                time.sleep(1.5)
                def tick():
                    cols=P('/proc',str(proc.pid),'stat').read_text().rsplit(')',1)[1].split();return (int(cols[11])+int(cols[12]))/os.sysconf('SC_CLK_TCK')
                sp.run(['xdotool','key','r'],check=True);time.sleep(2);start=time.monotonic();before=tick();time.sleep(5);end=tick();wall=time.monotonic()-start
                sp.run(['xdotool','key','r'],check=True)
                for _ in range(200):
                    takes=list(library.glob('Take-*/take.json'))
                    if takes: break
                    time.sleep(.1)
                assert len(takes)==1,'take did not finalize';take=takes[0];d=json.loads(take.read_text())['duration'];assert d>4.5
                print(json.dumps(dict(app=app.name,window='1280x800 Xvfb; Floe visible; no external animation',sample_wall_s=round(wall,4),ui_cpu_s=round(end-before,4),ui_cpu_percent_of_one_core=round(100*(end-before)/wall,2),take_duration_s=d)))
            finally:
                proc.terminate()
                try: proc.wait(timeout=5)
                except sp.TimeoutExpired: proc.kill()
    return 0
if __name__=='__main__':sys.exit(cli())
