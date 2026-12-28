#!/usr/bin/env python3
"""Add a player's disc to the internal data of a development build without starting VR."""
import argparse
import hashlib
import os
from pathlib import Path
import shlex
import subprocess
import tarfile
import tempfile
import uuid

PKG = "io.github.nfs5vr"
ROOT = Path(__file__).resolve().parents[1]


def digest(file):
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def disc_files(image):
    if not image.is_file() or image.suffix.lower() not in (".iso", ".bin"):
        raise SystemExit("Choose an ISO or the BIN of a single-track BIN/CUE pair")
    yield image
    if image.suffix.lower() == ".bin":
        for cue in image.parent.iterdir():
            if cue.name.lower() == image.with_suffix(".cue").name.lower() and cue.is_file():
                yield cue
                break


def plan(game, image, current):
    # Preserve the installed language, patch level, custom files and saves.
    existing = {name.lower(): sha for name, sha in current.items()}
    missing = {}
    for path in game.rglob("*"):
        if path.is_file():
            name = "game/" + path.relative_to(game).as_posix()
            if name.lower() not in existing:
                missing[name] = path
    for path in disc_files(image):
        name = "disc/" + path.name
        if name.lower() in existing:
            if existing[name.lower()] != digest(path):
                raise SystemExit("Another image already uses " + name)
        else:
            missing[name] = path
    return missing


def app(command, **kwargs):
    return subprocess.run(["adb", "shell", "-T", "run-as", PKG, "sh", "-c",
                           shlex.quote("set -e; " + command)], check=True,
                          stdout=subprocess.PIPE, **kwargs).stdout.decode().strip()


def inventory(root):
    result = {}
    for line in app("cd " + root + "; for d in game disc .local/share/PorscheUnleashed/SaveData; do "
                    'if [ -d "$d" ]; then find "$d" -type f -print0 | xargs -0 -r sha256sum; fi; done').splitlines():
        sha, name = line.split(None, 1)
        result[name] = sha
    return result


def check_device():
    def shell(*args):
        return subprocess.check_output(["adb", "shell", *args], text=True).strip()
    if shell("getprop", "ro.product.model") not in ("Quest 3", "Quest 3S", "Quest 2"):
        raise SystemExit("Select the Quest with ANDROID_SERIAL")
    if any(name.strip() == PKG or name.strip().startswith(PKG + ":") for name in shell("ps", "-A", "-o", "NAME").splitlines()):
        raise SystemExit("NFS5 VR is running. No changes made.")
    if app("if [ -d /sdcard/Android/data/" + PKG + "/files/game/GameData ]; then echo external; fi"):
        raise SystemExit("This installation uses external storage. Use the headset importer instead.")
    app("test -d files/game/GameData && test -d files/game/FEData || exit 1")


def push(missing, before):
    if not missing:
        print("All disc files are already present")
        return
    stage = "cache/disc-" + uuid.uuid4().hex
    expected = {name: digest(path) for name, path in missing.items()}
    check_device()
    app("mkdir -p " + stage)
    try:
        # Stage only new files. A disconnected USB cable cannot truncate the installed game.
        command = "run-as " + PKG + " tar -xf - -C " + stage
        with subprocess.Popen(["adb", "shell", "-T", command], stdin=subprocess.PIPE) as proc:
            with proc.stdin, tarfile.open(fileobj=proc.stdin, mode="w|", format=tarfile.GNU_FORMAT) as tar:
                for name, path in missing.items():
                    tar.add(path, arcname=name, recursive=False)
            if proc.wait():
                raise SystemExit("Copy failed")
        if inventory(stage) != expected:
            raise SystemExit("Staged disc checksum mismatch")
        check_device()
        if inventory("files") != before:
            raise SystemExit("Installation changed during transfer")
        # Quest's Toybox cp -rl can fail between cache and files. Move the
        # verified files in bounded batches, preserving existing destinations.
        groups = {}
        for name in missing:
            groups.setdefault(Path(name).parent, []).append(stage + "/" + name)
        for parent, paths in groups.items():
            dest = shlex.quote("files/" + parent.as_posix() + "/")
            app("mkdir -p " + dest)
            for start in range(0, len(paths), 48):
                sources = " ".join(map(shlex.quote, paths[start:start + 48]))
                app("mv -n " + sources + " " + dest)
        if inventory("files") != {**before, **expected}:
            raise SystemExit("Installed data or save checksum mismatch")
        print("Disc, original installation and saves verified")
    finally:
        app("rm -rf " + stage)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("--plan", type=Path, metavar="PC_GAME", help="compare locally without using ADB")
    args = parser.parse_args()
    image = args.image.resolve()
    if args.plan:
        if not (args.plan / "GameData").is_dir() or not (args.plan / "FEData").is_dir():
            raise SystemExit("Select a folder containing GameData and FEData")
        before = {"game/" + p.relative_to(args.plan).as_posix(): digest(p)
                  for p in args.plan.rglob("*") if p.is_file()}
    else:
        check_device()
        before = inventory("files")
    with tempfile.TemporaryDirectory(prefix="nfs5-disc-") as tmp:
        game = Path(tmp) / "game"
        target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target")
        subprocess.run([target / "debug/open-unleashed", "--import", image, game], check=True)
        missing = plan(game, image, before)
        print(sum(n.startswith("game/") for n in missing), "new game files,",
              sum(n.startswith("disc/") for n in missing), "disc files,",
              sum(p.stat().st_size for p in missing.values()), "bytes total")
        if not args.plan:
            push(missing, before)


if __name__ == "__main__":
    main()
