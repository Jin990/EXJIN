#!/usr/bin/env python3
"""Fail early on candidate version or settings source-contract mismatches."""
import json
from collections import Counter
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

def cargo_version(path, package):
    data = tomllib.loads((ROOT / path).read_text(encoding="utf-8"))
    entries = data["package"]
    if isinstance(entries, dict):
        if entries["name"] != package:
            raise ValueError(f"{path}: unexpected package name")
        return entries["version"]
    matches = [x["version"] for x in entries if x["name"] == package]
    if len(matches) != 1:
        raise ValueError(f"{path}: expected exactly one {package} package")
    return matches[0]

def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def array(source, header):
    return source.split(header, 1)[1].split("\n];", 1)[0]


def check_equal(label, expected, actual):
    expected, actual = Counter(expected), Counter(actual)
    if expected != actual:
        raise ValueError(f"{label}: missing={dict(expected - actual)}, "
                         f"unexpected/repeated={dict(actual - expected)}")


def check(settings, panels, catalog, profiles, legacy):
    # These mirror the current Rust membership predicates, not runtime support.
    for pattern in (
        r"fn ini_only\(&self\) -> bool\s*\{\s*false\s*\}",
        r"fn in_profiles\(&self\) -> bool\s*\{\s*!matches!\(self.page, Page::Controller\)\s*\}",
        r"fn at_launch\(&self\) -> bool\s*\{\s*matches!\(self.target, Target::OutputSize \{ \.\. \}\)\s*\}",
    ):
        if not re.search(pattern, settings):
            raise ValueError("Settings predicates changed; review this preflight")
    schema = array(settings, "pub const SETTINGS: &[Setting] = &[")
    extra = array(panels, "pub(super) const EXTRA: &[Setting] = &[")
    key_pattern = r'^\s*(?:key:\s*"([^"]+)",|untested\("([^"]+)")'
    keys = [a or b for a, b in re.findall(key_pattern, schema, re.M)]
    extras = [a or b for a, b in re.findall(key_pattern, extra, re.M)]
    if not keys or not extras or len(set(keys + extras)) != len(keys + extras):
        raise ValueError("Missing or duplicate source settings")
    definitions = re.findall(r'^\s*key: "([^"]+)",\s+page: Page::(\w+),', schema, re.M)
    untested = re.findall(r'^\s*untested\("([^"]+)"', schema, re.M)
    check_equal("Schema parser coverage", keys, [key for key, _ in definitions] + untested)
    # Resolution is the only launch-only setting in the current schema.
    if len(re.findall(r"target: Target::OutputSize\s*\{", schema)) != 1 or not re.search(
            r'key: "resolution",(?:(?!\n    Setting \{)[\s\S])*?target: Target::OutputSize', schema):
        raise ValueError("Launch-only settings changed; review this preflight")
    source_catalog = catalog.split("#[cfg(test)]", 1)[0]
    expected_menu = [key for key in keys + extras if not key.startswith("controller_remap_")]
    rows = [a or b for a, b in re.findall(
        r'Item::Option\("([^"]+)"\)|^\s*"([^"]+)"\s*=>\s*row\(',
        source_catalog, re.M)]
    check_equal("F10 setting rows", expected_menu, rows)
    before_macro, macro = source_catalog.split("\noptions! {", 1)
    for group in re.findall(r'^\s+([A-Z_]+)\("[^"]+"\) \{', macro, re.M):
        if not re.search(r"\b" + group + r"\b", before_macro):
            raise ValueError(f"F10 group {group} is not referenced")
    profile_keys = [key for key, page in definitions if page != "Controller" and key != "resolution"] + untested
    test = profiles.split("fn profiles_carry_only_reviewed_settings()", 1)[1].split("\n    }", 1)[0]
    if 'include_str!("profile_keys_0.9.1.txt")' not in test:
        raise ValueError("Legacy profile fixture changed; review this preflight")
    additions = re.findall(r"expected\.extend\(\[([^\]]*)\]\);", test)
    if len(additions) != 1:
        raise ValueError("Profile acceptance fixture changed; review this preflight")
    reviewed = legacy.splitlines() + re.findall(r'"([^"]+)"', additions[0])
    check_equal("Profile keys", profile_keys, reviewed)
    return len(keys), len(rows), len(profile_keys)


def check_settings():
    try:
        counts = check(
            read("crates/larp-game/src/settings.rs"),
            read("crates/larp-hle/src/settings/panels.rs"),
            read("crates/larp-hle/src/settings/menu/catalog.rs"),
            read("launcher/src-tauri/src/profiles.rs"),
            read("launcher/src-tauri/src/profile_keys_0.9.1.txt"),
        )
    except (ValueError, IndexError, OSError) as error:
        print(f"Settings preflight failed: {error}", file=sys.stderr)
        return 1
    print("Settings source parity: %d schema keys, %d F10 rows, %d profile keys" % counts)
    return 0


def main():
    versions = {
        "launcher/package.json": json.loads((ROOT / "launcher/package.json").read_text(encoding="utf-8"))["version"],
        "launcher/src-tauri/tauri.conf.json": json.loads((ROOT / "launcher/src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"],
        "launcher/src-tauri/Cargo.toml": cargo_version("launcher/src-tauri/Cargo.toml", "larp-launcher"),
        "launcher/src-tauri/Cargo.lock": cargo_version("launcher/src-tauri/Cargo.lock", "larp-launcher"),
        "apps/larp/Cargo.toml": cargo_version("apps/larp/Cargo.toml", "larp"),
        "Cargo.lock": cargo_version("Cargo.lock", "larp"),
    }
    expected = versions["launcher/src-tauri/Cargo.toml"]
    heading = re.search(r"(?m)^## (\d\S*)", (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
    config = json.loads((ROOT / "launcher/src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    for name, version in versions.items():
        print(f"{name}: {version}")
    if (not isinstance(expected, str) or not re.fullmatch(r"\d+\.\d+\.\d+(?:-(?:beta|rc)\.\d+)?", expected)
            or any(value != expected for value in versions.values())
            or not heading or heading.group(1) not in (expected, expected.split("-", 1)[0])
            or config.get("identifier") != "app.jin990.exjin"):
        print("Candidate version, changelog or application identity mismatch", file=sys.stderr)
        return 1
    print(f"Candidate version metadata consistent: {expected}")
    return check_settings()

if __name__ == "__main__":
    sys.exit(main())
