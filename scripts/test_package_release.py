# SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
# SPDX-License-Identifier: MIT

"""Check distribution layout and reject incomplete or mismatched build artifacts."""
import hashlib
import json
import pathlib
import subprocess
import tempfile
import tomllib
import unittest
import zipfile

from package_release import BINARIES, ROOT, package, version_for
from prepare_release import prepare


class ReleaseVersion(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = pathlib.Path(temporary.name)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        self.manifest = self.root / "Cargo.toml"
        self.manifest.write_text(
            '[package]\nname = "godot-kyber"\nversion = "0.1.0"\nedition = "2024"\n'
            '[package.metadata]\nversion = "1.2.3"\n', encoding="utf-8")
        (self.root / "src").mkdir()
        (self.root / "src/lib.rs").touch()

    def test_next_version_builds_with_a_matching_lockfile(self):
        gut = self.root / "demo/addons/gut/plugin.cfg"
        gut.parent.mkdir(parents=True)
        gut.write_text('[plugin]\nversion="9.6.1"\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, check=True)
        self.assertEqual(prepare(self.root, "0.2.0"), "v0.2.0")
        subprocess.run(["cargo", "update", "--workspace", "--offline"], cwd=self.root, check=True)
        lock = tomllib.loads((self.root / "Cargo.lock").read_text())
        self.assertEqual(lock["package"][0]["version"], "0.2.0")
        self.assertEqual(version_for(self.root, "v0.2.0"), "v0.2.0")
        self.assertIn('version = "1.2.3"', self.manifest.read_text())
        self.assertEqual(gut.read_text(), '[plugin]\nversion="9.6.1"\n')
        self.assertFalse((self.root / "demo/addons/kyber/plugin.cfg").exists())

    def test_prefixed_prerelease_updates_the_kyber_plugin_if_present(self):
        plugin = self.root / "demo/addons/kyber/plugin.cfg"
        plugin.parent.mkdir(parents=True)
        plugin.write_text('[plugin]\nversion="0.1.0"\n')
        for value in ("v0.2.0-rc.1", "0.2.0-rc.1"):
            self.assertEqual(prepare(self.root, value), "v0.2.0-rc.1")
            self.assertEqual(plugin.read_text(), '[plugin]\nversion="0.2.0-rc.1"\n')

    def test_existing_tag_and_invalid_input_leave_the_manifest_unchanged(self):
        subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                        "-c", "commit.gpgSign=false", "commit", "-q", "--allow-empty", "-m", "Test"],
                       cwd=self.root, check=True)
        subprocess.run(["git", "tag", "v0.2.0"], cwd=self.root, check=True)
        before = self.manifest.read_bytes()
        for value in ("0.2.0", "v0.2.0", "", "v1.2", "vv0.3.0", "0.3.0\nx=1", "01.0.0", "1.0.0-rc..1"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                prepare(self.root, value)
            self.assertEqual(self.manifest.read_bytes(), before)


class ReleasePackages(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.work = pathlib.Path(self.temporary.name)
        self.staged = self.work / "staged"
        for platform, (relative, architecture) in BINARIES.items():
            addon = self.staged / ("addon-" + platform)
            binary = addon / "bin" / relative
            binary.parent.mkdir(parents=True)
            binary.write_bytes(("fixture-" + platform).encode())
            if platform == "ios":
                (binary.parent / "Info.plist").write_text("fixture")
            (addon / "bin/build-info.json").write_text(json.dumps({
                "backend": "native", "platform": platform, "architecture": architecture,
                "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            }))
            (addon / "runtime-manifest.json").write_text('{"files":{}}')
            (addon / "licenses").mkdir()
            (addon / "licenses/NOTICE").write_text(platform)
            (addon / "licenses/kyber-sdk").mkdir()
            for name in ("COPYING.md", "COPYING.AGPLv3"):
                (addon / "licenses/kyber-sdk" / name).write_text("upstream-fixture-" + platform + name)

    def test_archives_contain_all_platforms_and_share_the_same_addon(self):
        addon_path, demo_path = package(ROOT, self.staged, self.work / "packages")
        with zipfile.ZipFile(addon_path) as addon, zipfile.ZipFile(demo_path) as demo:
            self.assertTrue(all(name.startswith("addons/kyber/") for name in addon.namelist()))
            prefix = demo_path.stem + "/"
            for name in addon.namelist():
                self.assertEqual(addon.read(name), demo.read(prefix + name))
            for relative, _ in BINARIES.values():
                self.assertIn("addons/kyber/bin/" + relative, addon.namelist())
            self.assertIn("addons/kyber/LICENSE", addon.namelist())
            self.assertIn(b"MIT License", addon.read("addons/kyber/LICENSE"))
            self.assertIn(b"GNU AFFERO GENERAL PUBLIC LICENSE", addon.read("addons/kyber/licenses/godot-kyber/LICENSES/AGPL-3.0-or-later.txt"))
            self.assertIn(b"does not grant or sublicense Kyber commercial rights", addon.read("addons/kyber/NOTICE.md"))
            self.assertIn(b"a valid commercial license agreement with Kyber SAS", addon.read("addons/kyber/BINARY_LICENSE.md"))
            for platform in BINARIES:
                for name in ("COPYING.md", "COPYING.AGPLv3"):
                    self.assertEqual(addon.read(f"addons/kyber/licenses/{platform}/kyber-sdk/{name}"),
                                     ("upstream-fixture-" + platform + name).encode())
            for name in ("BINARY_LICENSE.md", "NOTICE.md", "REUSE.toml", "LICENSES/MIT.txt", "LICENSES/AGPL-3.0-or-later.txt"):
                self.assertIn(prefix + name, demo.namelist())
            self.assertEqual(addon.read("addons/kyber/icon.svg"), (ROOT / "demo/addons/kyber/icon.svg").read_bytes())
            self.assertIn("addons/kyber/input_relay.gd", addon.namelist())
            self.assertIn("addons/kyber/input_relay.gd.uid", addon.namelist())
            settings = demo.read(prefix + "project.godot").decode()
            self.assertNotIn("addons/gut/plugin.cfg", settings)
            self.assertIn(prefix + "demo.tscn", demo.namelist())
            self.assertFalse(any(".godothub" in name or "/tests/" in name for name in demo.namelist()))
            self.assertEqual(demo.read(prefix + ".godot/extension_list.cfg"), b"res://addons/kyber/kyber.gdextension\n")

    def test_missing_platform_is_rejected(self):
        (self.staged / "addon-android/bin/android/libgodot_kyber.so").unlink()
        with self.assertRaises(FileNotFoundError):
            package(ROOT, self.staged, self.work / "packages")

    def test_missing_sdk_notices_are_rejected(self):
        for name in ("COPYING.md", "COPYING.AGPLv3"):
            path = self.staged / "addon-windows/licenses/kyber-sdk" / name
            content = path.read_bytes()
            path.unlink()
            with self.assertRaisesRegex(ValueError, "Missing Kyber SDK notice"):
                package(ROOT, self.staged, self.work / "packages")
            path.write_bytes(content)

    def test_changed_binary_is_rejected(self):
        (self.staged / "addon-windows/bin/godot_kyber.dll").write_bytes(b"changed")
        with self.assertRaises(ValueError):
            package(ROOT, self.staged, self.work / "packages")

    def test_mock_binary_is_rejected(self):
        path = self.staged / "addon-linux/bin/build-info.json"
        info = json.loads(path.read_text())
        info["backend"] = "mock"
        path.write_text(json.dumps(info))
        with self.assertRaises(ValueError):
            package(ROOT, self.staged, self.work / "packages")

    def test_unmatched_release_version_is_rejected(self):
        with self.assertRaises(ValueError):
            package(ROOT, self.staged, self.work / "packages", "v9999.0.0")


if __name__ == "__main__":
    unittest.main()
