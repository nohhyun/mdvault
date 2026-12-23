"""Tries updates in the real app, against servers on this Mac. Takes about a minute, and longer
the first time.
Usage: update-test.py <new work folder>

Builds two copies of the app first: a release, 0.1.9, and a preview, 0.2.0-beta.1.
Each accepts only a test key and has its own server, so both are tried at the same time."""
import http.server, json, os, plistlib, shutil, subprocess, sys, threading, time

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.dirname(here)
tauri = f"{root}/ui/node_modules/.bin/tauri"
work = os.path.abspath(sys.argv[1])
os.makedirs(work)
target = f"{root}/target/update-test"
key = f"{target}/test.key"
os.makedirs(target, exist_ok=True)
if not os.path.exists(key):
    subprocess.run([tauri, "signer", "generate", "--ci", "-p", "test", "-w", key], check=True, capture_output=True)
subprocess.run(["npm", "run", "build"], cwd=f"{root}/ui", check=True, capture_output=True)

RELEASE, PREVIEW = 8765, 8766
versions = {RELEASE: "0.1.9", PREVIEW: "0.2.0-beta.1"}
app, served = {}, {RELEASE: {}, PREVIEW: {}}

def build(port):
    """Each has its own build folder, so they can be built at the same time and quickly rebuilt."""
    server = f"http://127.0.0.1:{port}"
    config = {"version": versions[port], "build": {"beforeBuildCommand": ""}, "plugins": {
        "previews": {"list": f"{server}/releases"},
        "updater": {"endpoints": [f"{server}/latest.json"], "dangerousInsecureTransportProtocol": True,
                    "pubkey": open(f"{key}.pub").read()}}}
    return subprocess.Popen([tauri, "build", "--features", "smoke", "--config", json.dumps(config)], cwd=root,
                            stdout=subprocess.DEVNULL, env=dict(
                                os.environ, CARGO_TARGET_DIR=f"{target}/{versions[port]}",
                                # Builds faster. How fast the app is doesn't matter here.
                                CARGO_PROFILE_RELEASE_LTO="off", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="16"))

for port, building in [(port, build(port)) for port in versions]:
    if building.wait():
        sys.exit(f"{versions[port]} could not be built")
    app[port] = f"{work}/{versions[port]}/mdvault.app"
    shutil.copytree(f"{target}/{versions[port]}/release/bundle/macos/mdvault.app", app[port], symlinks=True)

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = served[self.server.server_port].get(self.path)
        self.send_response(404 if body is None else 200)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")
    def log_message(self, *_):
        pass

for port in served:
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

# The "new version" is the same app with another number, so it can report back too.
def pack(version):
    new = f"{work}/new-{version}/mdvault.app"
    shutil.copytree(app[RELEASE], new, symlinks=True)
    with open(f"{new}/Contents/Info.plist", "rb") as f:
        info = plistlib.load(f)
    info["CFBundleShortVersionString"] = version
    with open(f"{new}/Contents/Info.plist", "wb") as f:
        plistlib.dump(info, f)
    subprocess.run(["codesign", "--force", "--deep", "-s", "-", new], check=True, capture_output=True)
    archive = f"{work}/{version}.tar.gz"
    subprocess.run(["tar", "czf", archive, "-C", os.path.dirname(new), "mdvault.app"], check=True, env=dict(os.environ, COPYFILE_DISABLE="1"))
    for files in served.values():
        files[f"/{version}"] = open(archive, "rb").read()
    return archive
archive = pack("0.2.0")
env = dict(os.environ, TAURI_SIGNING_PRIVATE_KEY_PASSWORD="test")
def sign(file, version, key=key):
    subprocess.run([tauri, "signer", "sign", "-f", key, "--app-version", version, file],
                   check=True, capture_output=True, env=env)
    return open(file + ".sig").read()
good = sign(archive, "0.2.0")
other = f"{work}/other"
open(other, "w").write("something else")
wrong = sign(other, "0.2.0")
# The key changes twice. Another one never belonged to mdvault.
second, third, foreign = (f"{work}/{name}.key" for name in ["second", "third", "foreign"])
for name in [second, third, foreign]:
    subprocess.run([tauri, "signer", "generate", "--ci", "-p", "test", "-w", name],
                   check=True, capture_output=True)
def signed_with(name):
    copy = shutil.copy(archive, f"{name}.app")
    return sign(copy, "0.2.0", name)
def link(old, new):
    copy = shutil.copy(f"{new}.pub", f"{new}.by-{os.path.basename(old)}")
    return {"key": open(copy).read(), "signature": sign(copy, "0.0.0", old).strip()}
signatures = {version: sign(pack(version), version) for version in ["0.2.0-beta.1", "0.2.0-beta.2"]}
signatures["0.2.0"] = good

def manifest(version, signature=None, keys=[], port=RELEASE, file=None):
    signature = signature or signatures[version]
    file = file or (version if version in signatures else "0.2.0")
    return json.dumps({"version": version, "notes": "- New", "keys": keys, "platforms": {
        "darwin-aarch64": {"url": f"http://127.0.0.1:{port}/{file}", "signature": signature}}}).encode()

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

def run(name, latest, folder="Applications", interrupt=False, port=RELEASE, previews=None, include=False):
    """`previews` is what the server has as {version: manifest}. `include` chooses the menu item."""
    base = f"{work}/{name}"
    vault, data = f"{base}/vault", f"{base}/data"
    installed = f"{base}/{folder}/mdvault.app"
    shutil.copytree(app[port], installed, symlinks=True)
    os.makedirs(vault), os.makedirs(data)
    opened = os.path.realpath(vault)
    open(f"{vault}/a.md", "w").write("a")
    if interrupt:
        open(f"{vault}/interrupt.md", "w").write("x")
    json.dump({"last_vault": opened, "sessions": {opened: {"tabs": ["a.md"], "active": "a.md"}}}, open(f"{data}/settings.json", "w"))
    if include:
        open(f"{vault}/include.md", "w").write("x")
    files = served[port]
    files.pop("/latest.json", None)
    files.pop("/releases", None)
    if latest:
        files["/latest.json"] = latest
    if previews is not None:
        for version, text in previews.items():
            files[f"/info-{version}"] = text
        files["/releases"] = json.dumps([
            {"tag_name": f"v{version}", "prerelease": True, "draft": False, "assets": [
                {"name": "latest.json", "browser_download_url": f"http://127.0.0.1:{port}/info-{version}"}]}
            for version in previews]).encode()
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
        # Whether the choice is still there after all of this.
        report["kept"] = json.load(open(f"{data}/settings.json")).get("previews", False)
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


def offered(report):
    newer = (report.get("check") or {}).get("newer")
    return newer and (newer["version"], newer["preview"])

def updated(name, r, a, version):
    signed = subprocess.run(["codesign", "--verify", "--strict", a]).returncode == 0
    expect(name, r.get("install") == "ok" and version_of(a) == version and signed and r.get("restarted") == {"tabs": ["a.md"]}, r)

def nothing(name, r, a, version, good):
    """`good` is the start of the message in the green box, or None if it must not be green."""
    notice = r.get("notice", {})
    told = notice.get("good") is (good is not None) and notice.get("text", "").startswith(f"✓{good}mdvault {version}" if good else "")
    expect(name, told and r.get("check", {}).get("newer", 1) is None and refused(r, "install") and version_of(a) == version, r)

LATEST = "You are on the latest version"

def releases():
    r, a = run("no-release", None)
    expect("no published release is reported", refused(r, "check") and refused(r, "install") and r["notice"]["good"] is False, r)
    for version in ["0.1.9", "0.1.0"]:
        r, a = run(f"version-{version}", manifest(version, good))
        nothing(f"{version} is not offered to 0.1.9", r, a, "0.1.9", LATEST)
    r, a = run("fake", manifest("0.2.0", wrong))
    expect("a file with a wrong signature is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
    r, a = run("rotated", manifest("0.2.0", signed_with(second)))
    expect("a good file signed with another key is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
    r, a = run("introduced", manifest("0.2.0", signed_with(foreign), [link(foreign, foreign)]))
    expect("a key that wasn't signed by ours is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
    r, a = run("retired", manifest("0.2.0", good, [link(key, second)]))
    expect("once the key has changed, the old one is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
    r, a = run("two-keys-later", manifest("0.2.0", signed_with(third), [link(key, second), link(second, third)]))
    updated("two keys later, it updates straight to the latest version", r, a, "0.2.0")
    r, a = run("relabelled", manifest("0.9.0", good))
    expect("an old file announced as a new version is refused", refused(r, "download") and version_of(a) == "0.1.9", r)
    r, a = run("interrupted", manifest("0.2.0", good), interrupt=True)
    expect("an interrupted rename comes first", "interrupted" in str(r.get("download")) and refused(r, "install") and version_of(a) == "0.1.9", r)
    r, a = run("elsewhere", manifest("0.2.0", good), folder="Downloads")
    expect("a copy outside Applications isn't replaced", r["check"]["newer"]["installable"] is False and refused(r, "install") and version_of(a) == "0.1.9", r)
    r, a = run("good", manifest("0.2.0", good))
    updated("a good update installs, restarts and reopens the tabs", r, a, "0.2.0")

def with_previews():
    beta = lambda version, port=PREVIEW: {version: manifest(version, port=port)}
    r, a = run("preview", manifest("0.2.0-beta.2", port=PREVIEW), port=PREVIEW)
    nothing("a preview published as a release by mistake is not offered", r, a, "0.2.0-beta.1", None)
    r, a = run("not-included", manifest("0.1.9", good), port=PREVIEW, previews=beta("0.2.0-beta.2"))
    nothing("a preview isn't offered a newer one unless included, nor an older release", r, a, "0.2.0-beta.1", None)
    r, a = run("older", manifest("0.1.9", good), port=PREVIEW, previews=beta("0.2.0-beta.1"), include=True)
    nothing("previews included: an older release or the same preview isn't offered", r, a, "0.2.0-beta.1", "You are on the latest preview version")
    r, a = run("next-preview", manifest("0.1.9", good), port=PREVIEW, previews=beta("0.2.0-beta.1") | beta("0.2.0-beta.2"), include=True)
    expect("the newest preview is offered as one", offered(r) == ("0.2.0-beta.2", True) and r["check"]["preview"] is True, r)
    updated("a preview updates to the next one", r, a, "0.2.0-beta.2")
    expect("the choice to include previews is kept", r["kept"] is True, r)
    r, a = run("finished", manifest("0.2.0", port=PREVIEW), port=PREVIEW)
    updated("a preview updates to the release", r, a, "0.2.0")
    r, a = run("finished-included", manifest("0.2.0", port=PREVIEW), port=PREVIEW, previews=beta("0.2.0-beta.2"), include=True)
    expect("a release comes before its previews", offered(r) == ("0.2.0", False), r)
    r, a = run("unlisted", manifest("0.2.0", port=PREVIEW), port=PREVIEW, include=True)
    expect("a missing list of previews is reported", refused(r, "check"), r)
    fake = {"0.2.0-beta.2": manifest("0.2.0-beta.2", wrong, port=PREVIEW)}
    r, a = run("fake-preview", None, port=PREVIEW, previews=fake, include=True)
    expect("a preview with a wrong signature is refused", refused(r, "download") and version_of(a) == "0.2.0-beta.1", r)

def from_a_release():
    beta = {"0.2.0-beta.2": manifest("0.2.0-beta.2")}
    r, a = run("stay", manifest("0.1.9", good), previews=beta)
    nothing("a release isn't offered a preview", r, a, "0.1.9", LATEST)
    r, a = run("try-preview", manifest("0.1.9", good), previews=beta, include=True)
    updated("previews included: a release updates to a preview", r, a, "0.2.0-beta.2")
    copy = shutil.copy(f"{work}/0.2.0-beta.2.tar.gz", f"{work}/rotated-beta")
    rotated = {"0.2.0-beta.2": manifest("0.2.0-beta.2", sign(copy, "0.2.0-beta.2", second), [link(key, second)])}
    r, a = run("preview-new-key", None, previews=rotated, include=True)
    updated("a preview signed with a later key installs, without any release", r, a, "0.2.0-beta.2")

def group(*parts):
    global failed
    try:
        for part in parts:
            part()
    except Exception as e:
        failed = True
        print("FAILED", type(e).__name__, e)
groups = [threading.Thread(target=group, args=parts) for parts in [(releases, from_a_release), (with_previews,)]]
for g in groups:
    g.start()
for g in groups:
    g.join()
sys.exit(failed)
