from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import package_release as release


class PackageTests(unittest.TestCase):
    def test_normal_graph_deduplicates_and_excludes_build_and_dev(self):
        def dep(id_, kind):
            return {"pkg": id_, "dep_kinds": [{"kind": kind}]}
        graph = {"app": [dep("a", None), dep("b", "dev"), dep("c", "build")],
                 "a": [dep("d", None), dep("d", None)], "d": []}
        metadata = {"resolve": {"root": "app", "nodes": [
            {"id": key, "deps": ds} for key, ds in graph.items()]},
            "packages": [{"id": name, "name": name, "version": "1"} for name in "abcd"]}
        self.assertEqual(["a", "d"], [p["id"] for p in release.normal_graph(metadata)])

    def test_unicode_and_unknown_licenses_fail_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("LICENSE-MIT", "LICENSE-APACHE"):
                (root / name).write_bytes(b"fixture")
            package = {"name": "a", "manifest_path": str(root / "Cargo.toml"), "version": "1",
                       "license_file": None, "license": "(MIT OR Apache-2.0) AND Unicode-3.0"}
            with self.assertRaises(ValueError):
                release.license_files(package)
            (root / "LICENSE-UNICODE").write_bytes(b"unicode")
            self.assertEqual(3, len(release.license_files(package)))
            package["license"] = "Unreviewed"
            with self.assertRaises(ValueError):
                release.license_files(package)

    def test_real_graph_roundtrip_determinism_and_tamper(self):
        # The EXE here is a marker; the CI step after this uses the actual MSVC build.
        version = release.tomllib.loads(Path("Cargo.toml").read_text("utf-8"))["package"]["version"]
        tag, commit = "v" + version, release.run("git", "rev-parse", "HEAD")
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe = base / "AppLauncher.exe"
            exe.write_bytes(b"MZ test fixture, never executed")
            with self.assertRaisesRegex(ValueError, "Tag"):
                release.collect(exe, "v0.0.0-invalid")
            # Resolve upstream inputs once. Package them twice and compare all bytes.
            entries = release.collect(exe, tag)
            with patch.object(release, "collect", return_value=entries):
                for folder in ("first", "second"):
                    release.pack(base / folder, exe, tag)
                with self.assertRaisesRegex(ValueError, "fresh"):
                    release.pack(base / "first", exe, tag)
            first, second = [next((base / name).glob("*.zip")) for name in ("first", "second")]
            self.assertEqual(first.read_bytes(), second.read_bytes())
            with self.assertRaisesRegex(ValueError, "External ZIP SHA"):
                release.verify(first, "0" * 64, tag, commit)
            with zipfile.ZipFile(first, "r") as z:
                self.assertIn(b"Cargo.lock package SHA-256:", z.read("THIRD-PARTY-NOTICES.txt"))
                self.assertEqual(exe.read_bytes(), z.read("AppLauncher.exe"))
            entries["AppLauncher.exe"] += b"modified"
            with zipfile.ZipFile(first, "w") as z:
                for name, payload in entries.items():
                    z.writestr(name, payload)
            with self.assertRaisesRegex(ValueError, "Payload hash mismatch"):
                release.verify(first, release.digest(first.read_bytes()), tag, commit)
