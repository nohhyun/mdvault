"""Prepares the files that go with a release.

  release.py notes <version>                          prints its part of CHANGELOG.md
  release.py manifest <version> <archive> <output>    writes the latest.json the updater reads

The manifest needs <archive>.sig, made by `tauri signer sign`.

update-keys/ holds every public key there has been: 1.pub, 2.pub and so on. The last one is in use.
From 2.pub on, each has a <n>.pub.sig, made with the key before it. They let installed copies of
any age accept the key in use."""
import base64, json, os, re, sys

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")

def notes(version):
    text = open(f"{root}/CHANGELOG.md").read()
    found = re.search(rf"^## {re.escape(version)}\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not found or not found[1].strip():
        sys.exit(f"CHANGELOG.md says nothing about {version}")
    return found[1].strip()

def key_id(encoded):
    """Of a minisign key or signature, which are Base64 inside Base64."""
    return base64.b64decode(base64.b64decode(encoded).decode().splitlines()[1])[2:10]

def links(expected):
    """What proves each key from the one before it, after checking that nothing is missing."""
    folder = f"{root}/update-keys"
    count = len([f for f in os.listdir(folder) if f.endswith(".pub")])
    keys = [open(f"{folder}/{n}.pub").read() for n in range(1, count + 1)]
    if not keys or keys[-1] != expected:
        sys.exit("the app's key isn't the last one in update-keys")
    found = []
    for n in range(2, count + 1):
        signature = open(f"{folder}/{n}.pub.sig").read().strip()
        if key_id(signature) != key_id(keys[n - 2]):
            sys.exit(f"{n}.pub isn't signed with key {n - 1}: installed copies couldn't move on to it")
        found.append({"key": keys[n - 1], "signature": signature})
    return found

def manifest(version, archive, output):
    signature = open(f"{archive}.sig").read().strip()
    expected = json.load(open(f"{root}/src-tauri/tauri.conf.json"))["plugins"]["updater"]["pubkey"]
    proof = links(expected)
    if key_id(signature) != key_id(expected):
        sys.exit("signed with a different key than the app expects: installed copies would refuse it")
    url = f"https://github.com/nohhyun/mdvault/releases/download/v{version}/{os.path.basename(archive)}"
    json.dump({"version": version, "notes": notes(version), "keys": proof,
               "platforms": {"darwin-aarch64": {"url": url, "signature": signature}}},
              open(output, "w"), indent=2, ensure_ascii=False)

match sys.argv[1:]:
    case ["notes", version]:
        print(notes(version))
    case ["manifest", version, archive, output]:
        manifest(version, archive, output)
    case _:
        sys.exit(__doc__)
