"""Build the portable ZIP from an already built Windows release EXE. Python 3.11+."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tomllib
import zipfile

TARGET = "x86_64-pc-windows-msvc"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
# All license alternatives (and additional terms) for the audited normal graph.
# A license change must be reviewed, not silently mapped to an arbitrary text.
LICENSES = {
    "MIT": [{"LICENSE-MIT"}],
    "MIT OR Apache-2.0": [{"LICENSE-MIT"}, {"LICENSE-APACHE", "LICENSE-APACHE-2.0"}],
    "Unlicense OR MIT": [{"UNLICENSE"}, {"LICENSE-MIT"}],
    "(MIT OR Apache-2.0) AND Unicode-3.0": [
        {"LICENSE-MIT"}, {"LICENSE-APACHE"}, {"LICENSE-UNICODE"}
    ],
}


def run(*args):
    return subprocess.check_output(args, encoding="utf-8").strip()


def require(condition, error):
    if not condition:
        raise ValueError(error)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def normal_graph(metadata):
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    seen, pending = {root}, [root]
    while pending:
        for dep in nodes[pending.pop()]["deps"]:
            if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                pending.append(dep["pkg"])
    return sorted((p for p in metadata["packages"] if p["id"] in seen - {root}),
                  key=lambda p: (p["name"], p["version"]))


def license_files(package):
    folder = Path(package["manifest_path"]).parent
    found = {f.name: f.read_bytes() for f in folder.iterdir()
             if f.is_file() and f.name.upper().startswith(
                 ("LICENSE", "LICENCE", "NOTICE", "COPYING", "COPYRIGHT", "UNLICENSE"))}
    groups = LICENSES.get(package["license"])
    require(groups and all(names.intersection(n.upper() for n in found) for names in groups)
            and all(found.values()) and not package["license_file"],
            f"Review license expression and upstream files for {package['name']} {package['version']}")
    return found


def collect(exe, tag):
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                          "--filter-platform", TARGET))
    root = next(p for p in meta["packages"] if p["id"] == meta["resolve"]["root"])
    require(tag == "v" + root["version"] and re.fullmatch(r"v\d+\.\d+\.\d+", tag),
            "Tag must match the stable package version in Cargo.toml")
    locked = Path("Cargo.lock").read_bytes()
    checksums = {(p["name"], p["version"], p.get("source")): p.get("checksum")
                 for p in tomllib.loads(locked.decode())["package"]}
    entries = {"AppLauncher.exe": exe.read_bytes()}
    require(entries["AppLauncher.exe"][:2] == b"MZ", "Missing Windows executable")
    rustc = run("rustc", "-Vv")
    require("host: " + TARGET in rustc.splitlines(), "Use the Windows x64 MSVC toolchain")
    rust_docs = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
    rust_licenses = list((rust_docs / "licenses").glob("*.txt"))
    require({"MIT.txt", "Apache-2.0.txt"} <= {f.name for f in rust_licenses},
            "Install the rust-docs component for the active compiler")
    for f in [rust_docs / "COPYRIGHT-library.html", *rust_licenses]:
        entries["licenses/rust/" + f.relative_to(rust_docs).as_posix()] = f.read_bytes()
    lines = ["Third-party notices", "", "Rust standard library: " + rustc.splitlines()[0],
             "See licenses/rust/COPYRIGHT-library.html and licenses/rust/licenses/.", "",
             "Normal Cargo dependency graph for " + TARGET + " (includes proc macros):", ""]
    packages = normal_graph(meta)
    require(packages, "No Cargo dependency notices found")
    for p in packages:
        name, version = p["name"], p["version"]
        checksum = checksums.get((name, version, p["source"]))
        require(p["source"] == REGISTRY and checksum, f"Review non-registry source for {name}")
        prefix = f"licenses/crates/{name}-{version}/"
        for filename, data in license_files(p).items():
            entries[prefix + filename] = data
        lines += [f"{name} {version}: {p['license']}", f"https://crates.io/crates/{name}/{version}",
                  "Cargo.lock package SHA-256: " + checksum, prefix, ""]
    entries["THIRD-PARTY-NOTICES.txt"] = "\n".join(lines).encode()
    commit = run("git", "rev-parse", "HEAD")
    manifest = {"tag": tag, "commit": commit, "target": TARGET, "rustc": rustc,
                "Cargo.lock SHA-256": digest(locked),
                "files": {p: digest(data) for p, data in entries.items()}}
    entries["BUILD-MANIFEST.json"] = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode()
    return entries


def verify(path, expected, tag, commit):
    require(digest(path.read_bytes()) == expected, "External ZIP SHA-256 mismatch")
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        require(len(names) == len(set(names)) and z.testzip() is None, "Duplicate entry or bad CRC")
        manifest = json.loads(z.read("BUILD-MANIFEST.json"))
        require((manifest["tag"], manifest["commit"], manifest["target"]) == (tag, commit, TARGET),
                "Unexpected source, version or target")
        files = manifest["files"]
        require(set(files) == set(names) - {"BUILD-MANIFEST.json"}, "Manifest inventory mismatch")
        require({"THIRD-PARTY-NOTICES.txt", "AppLauncher.exe", "licenses/rust/COPYRIGHT-library.html",
                 "licenses/rust/licenses/MIT.txt", "licenses/rust/licenses/Apache-2.0.txt"} <= set(files)
                and any(n.startswith("licenses/crates/") for n in files), "Required payload missing")
        for name, checksum in files.items():
            require(digest(z.read(name)) == checksum, "Payload hash mismatch: " + name)


def pack(output, exe, tag):
    entries = collect(exe, tag)
    output.mkdir(parents=True, exist_ok=True)
    path = output / f"AppLauncher-{tag}-windows-x64.zip"
    checksum_path = path.with_suffix(".zip.sha256")
    require(not path.exists() and not checksum_path.exists(), "Use a fresh output directory")
    with zipfile.ZipFile(path, "x") as z:
        for name, content in sorted(entries.items()):
            # Fixed ordering, timestamp, creator and mode; preserve upstream bytes.
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system, info.external_attr = 3, 0o100644 << 16
            z.writestr(info, content, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    expected = digest(path.read_bytes())
    verify(path, expected, tag, run("git", "rev-parse", "HEAD"))
    checksum_path.write_bytes(f"{expected}  {path.name}\n".encode("ascii"))
    print(f"{path.name}: {expected} ({len(entries)} entries verified)")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    modes = cli.add_subparsers(dest="mode", required=True)
    build = modes.add_parser("pack")
    build.add_argument("--exe", required=True, type=Path)
    build.add_argument("--out", required=True, type=Path)
    build.add_argument("--tag", required=True)
    check = modes.add_parser("verify")
    check.add_argument("zip", type=Path)
    check.add_argument("--sha256", required=True)
    check.add_argument("--tag", required=True)
    check.add_argument("--commit", required=True)
    args = cli.parse_args()
    if args.mode == "pack":
        pack(args.out, args.exe, args.tag)
    else:
        verify(args.zip, args.sha256, args.tag, args.commit)
