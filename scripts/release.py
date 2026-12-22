"""Prepares the files that go with a release.

  release.py notes <version>                          prints its part of CHANGELOG.md
  release.py manifest <version> <archive> <output>    writes the latest.json the updater reads

The manifest needs <archive>.sig, made by `tauri signer sign`.

It has to be signed with the key that the app expects. While changing to a new key, one release
is signed with the old key instead: put the old public key in scripts/previous-key.pub for that
release, and delete the file after it."""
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

def manifest(version, archive, output):
    signature = open(f"{archive}.sig").read().strip()
    expected = json.load(open(f"{root}/src-tauri/tauri.conf.json"))["plugins"]["updater"]["pubkey"]
    previous = f"{root}/scripts/previous-key.pub"
    if os.path.exists(previous):
        expected = open(previous).read().strip()
        print("signed with the previous key, so that installed apps accept this release")
    if key_id(signature) != key_id(expected):
        sys.exit("signed with a different key than the app expects: installed apps would refuse it")
    url = f"https://github.com/nohhyun/mdvault/releases/download/v{version}/{os.path.basename(archive)}"
    json.dump({"version": version, "notes": notes(version),
               "platforms": {"darwin-aarch64": {"url": url, "signature": signature}}},
              open(output, "w"), indent=2, ensure_ascii=False)

match sys.argv[1:]:
    case ["notes", version]:
        print(notes(version))
    case ["manifest", version, archive, output]:
        manifest(version, archive, output)
    case _:
        sys.exit(__doc__)
