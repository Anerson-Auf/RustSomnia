"""Explain the lockfile findings from cargo-audit without filtering its verdict."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tomllib


def parents(packages):
    by_name = {}
    for package in packages:
        key = (package["name"], package["version"])
        by_name.setdefault(key[0], set()).add(key)
    result = {}
    for package in packages:
        for dep in package.get("dependencies", []):
            name, *rest = dep.split()
            # Cargo omits the version only if the name uniquely identifies a package.
            keys = {(name, rest[0])} if rest else by_name[name]
            for key in keys:
                result.setdefault(key, set()).add(package["name"])
    return result


def target_graph(target, offline):
    command = [
        "cargo", "tree", "--workspace", "--locked", "--all-features",
        "--target", target, "--prefix", "none", "--format", "{p}",
    ]
    if offline:
        command.append("--offline")
    graph = set()
    for line in subprocess.check_output(command, encoding="utf-8").splitlines():
        # Discard checkout paths and duplicate markers.
        words = line.split()
        if len(words) >= 2 and words[1].startswith("v"):
            graph.add((words[0], words[1][1:]))
    if not graph:
        raise ValueError("empty Cargo target graph")
    return graph


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="target triple, defaults to rustc host")
    parser.add_argument("--offline", action="store_true", help="use cached crates and advisory database")
    args = parser.parse_args()
    target = args.target
    if not target:
        info = subprocess.check_output(["rustc", "-vV"], encoding="utf-8")
        target = next(line.split()[1] for line in info.splitlines() if line.startswith("host: "))
    reverse = parents(tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))["package"])
    graph = target_graph(target, args.offline)
    command = ["cargo", "audit", "--json"]
    if args.offline:
        command.append("--no-fetch")
    audit = subprocess.run(command, stdout=subprocess.PIPE, check=False)
    report = json.loads(audit.stdout)
    vulnerabilities = report["vulnerabilities"]["list"]
    warnings = report["warnings"]
    print(f"Target {target} with all workspace features")
    print("Finding | Package | Advisory | In target tree | Direct parents in Cargo.lock")
    for kind, entries in [("vulnerability", vulnerabilities), *sorted(warnings.items())]:
        for entry in entries:
            package = entry["package"]
            key = (package["name"], package["version"])
            advisory = (entry.get("advisory") or {}).get("id", "-")
            callers = ", ".join(sorted(reverse.get(key, ()))) or "-"
            print(kind, " ".join(key), advisory, "yes" if key in graph else "no", callers, sep=" | ")
    print(f"{len(vulnerabilities)} vulnerabilities, {sum(map(len, warnings.values()))} warnings")
    return audit.returncode or int(bool(vulnerabilities))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, StopIteration, subprocess.CalledProcessError) as error:
        sys.exit(f"Could not inspect dependencies ({error})")
