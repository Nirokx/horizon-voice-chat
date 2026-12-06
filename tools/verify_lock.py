"""Checks a native mod's Cargo.lock against the game's (the launcher's
native\\prebuilt-package\\Cargo.lock) the way the launcher's build does: every crates.io package
the mod locks must be one the game locks, at the same version and checksum, and its dependency
edges must be the game's or a subset of them (Cargo's `name version` qualifiers normalized).

Usage: python -I verify_lock.py MOD_LOCK GAME_LOCK      exit 0: fits, 1: doesn't (each reason)
"""
import sys, tomllib

mod = tomllib.load(open(sys.argv[1], "rb"))["package"]
game = tomllib.load(open(sys.argv[2], "rb"))["package"]
by_id = {(p["name"], p["version"]): p for p in game}


def edges(pkg, lock):
    """A package's dependencies as (name, version): a bare name means the lock's only version."""
    versions = {}
    for p in lock:
        versions.setdefault(p["name"], []).append(p["version"])
    out = set()
    for d in pkg.get("dependencies", []):
        name, _, version = d.partition(" ")
        out.add((name, version or versions.get(name, ["?"])[0]))
    return out


problems = []
for p in mod:
    if "source" not in p:
        continue  # the mod's own crates
    key = (p["name"], p["version"])
    g = by_id.get(key)
    if g is None:
        problems.append(f"{p['name']} {p['version']}: not the game's version "
                        f"({', '.join(v for n, v in by_id if n == p['name']) or 'not in the game'})")
        continue
    if p.get("checksum") != g.get("checksum"):
        problems.append(f"{p['name']} {p['version']}: checksum differs from the game's")
    extra = edges(p, mod) - edges(g, game)
    if extra:
        problems.append(f"{p['name']} {p['version']}: dependencies the game's doesn't have: "
                        + ", ".join(f"{n} {v}" for n, v in sorted(extra)))
for line in problems:
    print(line)
print(f"{len(mod)} packages checked: " + ("fits the game" if not problems else f"{len(problems)} problems"))
sys.exit(1 if problems else 0)
