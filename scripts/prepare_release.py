#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
# SPDX-License-Identifier: MIT

"""Prepare the version files shared by all release builds."""
import argparse
import re
import subprocess

from package_release import ROOT, release_tag, version_for


def set_version(path, section, version):
    lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
    active = False
    for index, line in enumerate(lines):
        if line.lstrip().startswith("["):
            active = line.strip() == f"[{section}]"
        if active:
            updated, count = re.subn(r'^(\s*version\s*=\s*)"[^"]*"', rf'\g<1>"{version}"', line)
            if count:
                lines[index] = updated
                path.write_text("".join(lines), encoding="utf-8", newline="\n")
                return
    raise ValueError(f"Missing [{section}] version in {path}")


def prepare(root, requested):
    version = requested.removeprefix("v")
    tag = release_tag(version)
    if subprocess.check_output(["git", "tag", "--list", tag], cwd=root):
        raise ValueError(f"Tag {tag} already exists")
    set_version(root / "Cargo.toml", "package", version)
    plugin = root / "demo/addons/kyber/plugin.cfg"
    if plugin.is_file():
        set_version(plugin, "plugin", version)
    return version_for(root, tag)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    try:
        print(prepare(ROOT, parser.parse_args().version))
    except ValueError as error:
        parser.error(str(error))
