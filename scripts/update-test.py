"""Tries updates in the real app, against a server on this Mac. Takes about half a minute.
Usage: update-test.py <test app> <test key, password "test"> <new work folder>

The test app is built with the smoke feature, version 0.1.9, the endpoint
http://127.0.0.1:8765/latest.json and the public half of the test key. See README.md."""
import http.server, json, os, plistlib, shutil, subprocess, sys, tarfile, threading, time

here = os.path.dirname(os.path.abspath(__file__))
app, key, work = map(os.path.abspath, sys.argv[1:4])
os.makedirs(work)
served = {}

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = served.get(self.path)
        self.send_response(404 if body is None else 200)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")
    def log_message(self, *_):
        pass

server = http.server.ThreadingHTTPServer(("127.0.0.1", 8765), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()

# The "new version" is the same app with another number, so it can report back too.
new = f"{work}/new/mdvault.app"
shutil.copytree(app, new, symlinks=True)
with open(f"{new}/Contents/Info.plist", "rb") as f:
    info = plistlib.load(f)
info["CFBundleShortVersionString"] = "0.2.0"
with open(f"{new}/Contents/Info.plist", "wb") as f:
    plistlib.dump(info, f)
subprocess.run(["codesign", "--force", "--deep", "-s", "-", new], check=True, capture_output=True)
archive = f"{work}/mdvault.app.tar.gz"
subprocess.run(["tar", "czf", archive, "-C", f"{work}/new", "mdvault.app"], check=True, env=dict(os.environ, COPYFILE_DISABLE="1"))
env = dict(os.environ, TAURI_SIGNING_PRIVATE_KEY_PASSWORD="test")
def sign(file, version, key=key):
    subprocess.run([f"{here}/../ui/node_modules/.bin/tauri", "signer", "sign", "-f", key, "--app-version", version, file],
                   check=True, capture_output=True, env=env)
    return open(file + ".sig").read()
good = sign(archive, "0.2.0")
other = f"{work}/other"
open(other, "w").write("something else")
wrong = sign(other, "0.2.0")
# The key changes twice. Another one never belonged to mdvault.
second, third, foreign = (f"{work}/{name}.key" for name in ["second", "third", "foreign"])
for name in [second, third, foreign]:
    subprocess.run([f"{here}/../ui/node_modules/.bin/tauri", "signer", "generate", "--ci", "-p", "test", "-w", name],
                   check=True, capture_output=True)
def signed_with(name):
    copy = shutil.copy(archive, f"{name}.app")
    return sign(copy, "0.2.0", name)
def link(old, new):
    copy = shutil.copy(f"{new}.pub", f"{new}.by-{os.path.basename(old)}")
    return {"key": open(copy).read(), "signature": sign(copy, "0.0.0", old).strip()}
served["/app"] = open(archive, "rb").read()

def manifest(version, signature, keys=[]):
    return json.dumps({"version": version, "notes": "- New", "keys": keys, "platforms": {
        "darwin-aarch64": {"url": "http://127.0.0.1:8765/app", "signature": signature}}}).encode()

def version_of(bundle):
    with open(f"{bundle}/Contents/Info.plist", "rb") as f:
        return plistlib.load(f)["CFBundleShortVersionString"]

def wait(path, process=None, seconds=15):
    end = time.time() + seconds
    while time.time() < end:
        if os.path.exists(path) and os.path.getsize(path):
            return True
        time.sleep(0.05)
    return False

def run(name, latest, folder="Applications", interrupt=False):
    base = f"{work}/{name}"
    vault, data = f"{base}/vault", f"{base}/data"
    installed = f"{base}/{folder}/mdvault.app"
    shutil.copytree(app, installed, symlinks=True)
    os.makedirs(vault), os.makedirs(data)
    root = os.path.realpath(vault)
    open(f"{vault}/a.md", "w").write("a")
    if interrupt:
        open(f"{vault}/interrupt.md", "w").write("x")
    json.dump({"last_vault": root, "sessions": {root: {"tabs": ["a.md"], "active": "a.md"}}}, open(f"{data}/settings.json", "w"))
    served.pop("/latest.json", None)
    if latest:
        served["/latest.json"] = latest
    executable = f"{installed}/Contents/MacOS/mdvault"
    process = subprocess.Popen([executable], env=dict(os.environ, MDVAULT_DATA_DIR=data, MDVAULT_SMOKE=f"{here}/update-test.js"))
    try:
        if interrupt:
            end = time.time() + 10
            record = None
            while time.time() < end and not record:
                for folder_, _, files in os.walk(f"{data}/journal"):
                    if "rename.json" in files:
                        text = open(f"{folder_}/rename.json").read()
                        if '"done":true' in text:
                            record = f"{folder_}/rename.json"
                time.sleep(0.05)
            open(record, "w").write(text.replace('"done":true', '"done":false'))
            open(f"{vault}/go.md", "w").write("x")
        if not wait(f"{vault}/report.md"):
            return {"error": "no report"}, installed
        report = json.load(open(f"{vault}/report.md"))
        if report["install"] == "ok":
            report["restarted"] = json.load(open(f"{vault}/restarted.md")) if wait(f"{vault}/restarted.md") else None
        return report, installed
    finally:
        # Also the copy that started itself again. Its path is unique to this test.
        subprocess.run(["pkill", "-f", executable])
        process.wait()

failed = False
def expect(name, ok, report):
    global failed
    failed |= not ok
    print("ok" if ok else "FAILED", name, "" if ok else json.dumps(report))

def refused(report, step):
    return str(report.get(step)).startswith("refused")

r, a = run("no-release", None)
expect("no published release is reported", refused(r, "check") and refused(r, "install"), r)
for version in ["0.1.9", "0.1.0"]:
    r, a = run(f"version-{version}", manifest(version, good))
    expect(f"{version} is not offered to 0.1.9", r.get("check", {}).get("newer", 1) is None and refused(r, "install"), r)
r, a = run("fake", manifest("0.2.0", wrong))
expect("a file with a wrong signature is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
r, a = run("rotated", manifest("0.2.0", signed_with(second)))
expect("a good file signed with another key is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
r, a = run("introduced", manifest("0.2.0", signed_with(foreign), [link(foreign, foreign)]))
expect("a key that wasn't signed by ours is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
r, a = run("retired", manifest("0.2.0", good, [link(key, second)]))
expect("once the key has changed, the old one is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
r, a = run("two-keys-later", manifest("0.2.0", signed_with(third), [link(key, second), link(second, third)]))
expect("two keys later, it updates straight to the latest version",
       r.get("install") == "ok" and version_of(a) == "0.2.0" and r.get("restarted") == {"tabs": ["a.md"]}, r)
r, a = run("relabelled", manifest("0.9.0", good))
expect("an old file announced as a new version is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
r, a = run("interrupted", manifest("0.2.0", good), interrupt=True)
expect("an interrupted rename comes first", "interrupted" in str(r.get("download")) and refused(r, "install") and version_of(a) == "0.1.9", r)
r, a = run("elsewhere", manifest("0.2.0", good), folder="Downloads")
expect("a copy outside Applications isn't replaced", r["check"]["newer"]["installable"] is False and refused(r, "install") and version_of(a) == "0.1.9", r)
r, a = run("good", manifest("0.2.0", good))
signed = subprocess.run(["codesign", "--verify", "--strict", a]).returncode == 0
expect("a good update installs, restarts and reopens the tabs",
       r.get("install") == "ok" and version_of(a) == "0.2.0" and signed and r.get("restarted") == {"tabs": ["a.md"]}, r)
sys.exit(failed)
