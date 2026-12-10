#!/usr/bin/env python3
"""Package the mod as a source-only `.hmod`, the file Horizon's launcher installs and builds.

The archive holds the flat layout a native `.hmod` allows: `horizon-mod.toml`, `Cargo.toml`,
`Cargo.lock`, `src/**.rs|.toml` (the engine crate is in `src/engine/`) and `assets/`, with fixed dates
and modes, so the same sources always give the same bytes. The `[native]` pins in `horizon-mod.toml`
must match `compatibility.json`.

    python3 tools/package.py [--install] [--check-lock GAME_LOCK]

`--check-lock` runs tools/verify_lock.py against the game's lock (the launcher's
`native/prebuilt-package/Cargo.lock`): the build refuses any library version the game doesn't lock.
`--install` copies the file into the game folder's `horizon-native-mods/`.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
if sys.platform == 'win32':
    INSTALLED = Path(os.environ['APPDATA']) / 'horizon' / 'horizon-native-mods'
else:
    INSTALLED = Path.home() / '.local/share/horizon/horizon-native-mods'
TOP = ('horizon-mod.toml', 'Cargo.toml', 'Cargo.lock', 'icon.png')


def wanted(name):
    return (name in TOP or name.startswith(('assets/', 'data/'))
            or (name.startswith('src/') and name.endswith(('.rs', '.toml'))))


def package():
    compat = json.loads((ROOT / 'compatibility.json').read_text())
    manifest = tomllib.loads((ROOT / 'horizon-mod.toml').read_text())
    native = manifest['native']
    if (native['horizon'], native['mixins'], native['game']) != (
            compat['horizon_revision'], compat['horizon_mixins_revision'], compat['game']):
        raise SystemExit('horizon-mod.toml [native] and compatibility.json pin different builds')
    files = {}
    for path in sorted(ROOT.rglob('*')):
        name = path.relative_to(ROOT).as_posix()
        if path.is_file() and wanted(name) and not name.startswith(('target/', '.horizon/')):
            files[name] = path.read_bytes()
    for need in ('horizon-mod.toml', 'Cargo.toml', 'Cargo.lock', 'src/lib.rs'):
        if need not in files:
            raise SystemExit(f'missing {need}')
    out = ROOT / 'target' / f"horizon-voice-chat-{manifest['version']}.hmod"
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for name, content in sorted(files.items()):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.external_attr = 0o644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, content)
    digest = hashlib.sha256(out.read_bytes()).hexdigest()
    print(f'{out.relative_to(ROOT)}: {len(files)} files, sha256 {digest}')
    return out


def main(args):
    if '--check-lock' in args:
        game_lock = args[args.index('--check-lock') + 1]
        subprocess.run([sys.executable, '-I', str(ROOT / 'tools' / 'verify_lock.py'),
                        str(ROOT / 'Cargo.lock'), game_lock], check=True)
    out = package()
    if '--install' in args:
        INSTALLED.mkdir(parents=True, exist_ok=True)
        shutil.copy2(out, INSTALLED / out.name)
        print(f'installed into {INSTALLED}')


if __name__ == '__main__':
    main(sys.argv[1:])
