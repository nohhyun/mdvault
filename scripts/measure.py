"""Opens a vault read-only in the real app; reports launch time, memory and problems.
Usage: measure.py <vault> <work folder>"""
import json, os, re, subprocess, sys, time

here = os.path.dirname(os.path.abspath(__file__))
vault, work = sys.argv[1], sys.argv[2]
os.makedirs(work, exist_ok=True)
settings = f"{work}/settings.json"
if os.path.exists(settings):
    os.remove(settings)

def web_processes():
    out = subprocess.run(["pgrep", "-f", "com.apple.WebKit"], capture_output=True, text=True).stdout
    return set(out.split())

def footprint(pid):
    out = subprocess.run(["footprint", pid], capture_output=True, text=True).stdout
    found = re.search(r"Footprint: ([\d.]+) (KB|MB|GB)", out)
    return float(found[1]) * {"KB": 0.001, "MB": 1, "GB": 1000}[found[2]] if found else 0

before = web_processes()
script = os.environ.get("MEASURE_SCRIPT", f"{here}/measure.js")
env = dict(os.environ, MDVAULT_DATA_DIR=work, MDVAULT_SMOKE=script)
start = time.time()
app = subprocess.Popen([f"{here}/../target/smoke/release/mdvault", vault, "--read-only"], env=env)
try:
    report = None
    while report is None and time.time() - start < 40 and app.poll() is None:
        time.sleep(0.1)
        try:
            sessions = json.load(open(settings))["sessions"].values()
            report = next((json.loads(s["tabs"][0]) for s in sessions if s["tabs"] and s["tabs"][0].startswith("{")), None)
        except (OSError, ValueError):
            pass
    if report is None:
        sys.exit("no report")
    print("launch to usable: %.0f ms" % (report.pop("usableAt") - start * 1000))
    for key, value in report.items():
        print(f"{key}: {value if not isinstance(value, list) else (len(value), value[:12])}")
    pids = {str(app.pid)} | (web_processes() - before)
    time.sleep(3)
    parts = {pid: footprint(pid) for pid in pids}
    print("memory: %.0f MB total" % sum(parts.values()))
    for pid, size in sorted(parts.items(), key=lambda p: -p[1]):
        name = subprocess.run(["ps", "-o", "comm=", "-p", pid], capture_output=True, text=True).stdout.strip()
        print("  %5.0f MB  %s" % (size, os.path.basename(name)))
    def cpu_seconds():
        out = subprocess.run(["ps", "-o", "time=", "-p", ",".join(pids)], capture_output=True, text=True).stdout
        return sum(float(m) * 60 + float(sec) for m, sec in (t.split(":") for t in out.split()))
    used = cpu_seconds()
    time.sleep(5)
    print("cpu when idle: %.1f%%" % ((cpu_seconds() - used) / 5 * 100))
finally:
    app.kill()
