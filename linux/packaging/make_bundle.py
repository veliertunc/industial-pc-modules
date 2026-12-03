#!/usr/bin/env python3
"""Create and sign an IPC software update bundle.

    pip install cryptography
    # one-time: create the signing key pair (keep update-ed25519.key OFFLINE / in an HSM)
    python make_bundle.py keygen --out keys/
    # build a bundle
    python make_bundle.py build --key keys/update-ed25519.key --name ipc-stack --version 1.2.0 \
        --variant ipc-13 --variant ipc-11 \
        --deb ../target/debian/ipc-agentd_0.1.0-1_amd64.deb \
        --file ../config/agentd.toml:/etc/ipc/agentd.toml:0644 \
        --script post-install.sh \
        --restart ipc-agentd.service \
        --out ipc-stack-1.2.0.tar.gz

The device verifies manifest.sig with /etc/ipc/update-ed25519.pub (base64 raw 32-byte key),
then every payload SHA-256, before installing anything.
"""
import argparse
import base64
import hashlib
import io
import json
import os
import sys
import tarfile


def _crypto():
    try:
        from cryptography.hazmat.primitives import serialization
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    except ImportError:
        sys.exit("pip install cryptography")
    return serialization, Ed25519PrivateKey


def keygen(out_dir):
    serialization, Ed25519PrivateKey = _crypto()
    os.makedirs(out_dir, exist_ok=True)
    key = Ed25519PrivateKey.generate()
    raw_priv = key.private_bytes(serialization.Encoding.Raw, serialization.PrivateFormat.Raw,
                                 serialization.NoEncryption())
    raw_pub = key.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    priv_path = os.path.join(out_dir, "update-ed25519.key")
    with open(priv_path, "w") as f:
        f.write(base64.b64encode(raw_priv).decode() + "\n")
    os.chmod(priv_path, 0o600)
    with open(os.path.join(out_dir, "update-ed25519.pub"), "w") as f:
        f.write(base64.b64encode(raw_pub).decode() + "\n")
    print(f"wrote {priv_path} (SECRET) and update-ed25519.pub (install on devices)")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def build(a):
    serialization, Ed25519PrivateKey = _crypto()
    with open(a.key) as f:
        key = Ed25519PrivateKey.from_private_bytes(base64.b64decode(f.read().strip()))

    files, payload = [], []
    for d in a.deb or []:
        files.append((d, os.path.basename(d)))
        payload.append({"file": os.path.basename(d), "sha256": sha256(d), "kind": "deb"})
    for spec in a.file or []:
        src, dest, *mode = spec.split(":")
        name = os.path.basename(src)
        files.append((src, name))
        item = {"file": name, "sha256": sha256(src), "kind": "file", "dest": dest}
        if mode:
            item["mode"] = mode[0]
        payload.append(item)
    for s in a.script or []:
        files.append((s, os.path.basename(s)))
        payload.append({"file": os.path.basename(s), "sha256": sha256(s), "kind": "script"})

    names = [n for _, n in files]
    if len(names) != len(set(names)):
        sys.exit("payload file names must be unique")

    manifest = json.dumps({"name": a.name, "version": a.version, "variants": a.variant or [],
                           "payload": payload, "restart": a.restart or []}, indent=2).encode()
    sig = base64.b64encode(key.sign(manifest)) + b"\n"

    with tarfile.open(a.out, "w:gz") as tar:
        for name, data in (("manifest.json", manifest), ("manifest.sig", sig)):
            ti = tarfile.TarInfo(name)
            ti.size = len(data)
            ti.mode = 0o644
            tar.addfile(ti, io.BytesIO(data))
        for src, name in files:
            tar.add(src, arcname=name, recursive=False)
    print(f"{a.out}: {len(payload)} payload item(s), sha256 {sha256(a.out)}")


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    k = sub.add_parser("keygen")
    k.add_argument("--out", default="keys")
    b = sub.add_parser("build")
    b.add_argument("--key", required=True)
    b.add_argument("--name", required=True)
    b.add_argument("--version", required=True)
    b.add_argument("--variant", action="append", help="restrict to variant(s); omit for all")
    b.add_argument("--deb", action="append")
    b.add_argument("--file", action="append", help="src:/abs/dest[:mode]")
    b.add_argument("--script", action="append")
    b.add_argument("--restart", action="append")
    b.add_argument("--out", required=True)
    a = ap.parse_args()
    keygen(a.out) if a.cmd == "keygen" else build(a)


if __name__ == "__main__":
    main()
