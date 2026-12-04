"""Collect Windows toolchain notices and checksum-pinned crate licenses (Python 3.11+)."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tarfile
import tomllib
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent.parent


def notices(pkg):
    name, version = pkg['name'], pkg['version']
    with urlopen(f'https://static.crates.io/crates/{name}/{name}-{version}.crate', timeout=40) as response:
        data = response.read()
    if hashlib.sha256(data).hexdigest() != pkg['checksum']:
        raise ValueError(f'{name}: checksum differs from Cargo.lock')
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:
        prefix = f'{name}-{version}/'
        manifest = tomllib.loads(archive.extractfile(prefix + 'Cargo.toml').read().decode())['package']
        pieces = [f'{name} {version} — {manifest.get("license", "see license file")}']
        for member in sorted(archive.getmembers(), key=lambda entry: entry.name):
            path = PurePosixPath(member.name.removeprefix(prefix))
            if member.isfile() and (path.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'COPYRIGHT', 'NOTICE')) or str(path) == manifest.get('license-file')):
                pieces.extend([str(path), archive.extractfile(member).read().decode().strip()])
        if len(pieces) == 1:
            raise ValueError(f'{name}: no license text found in the published crate')
        return '\n\n'.join(pieces)


if __name__ == '__main__':
    packages = tomllib.loads((ROOT / 'native/Cargo.lock').read_text())['package']
    metadata = json.loads(subprocess.check_output([
        'cargo', 'metadata', '--locked', '--format-version', '1',
        '--filter-platform', 'x86_64-pc-windows-gnu', '--manifest-path', str(ROOT / 'native/Cargo.toml'),
    ]))
    windows_crates = {(p['name'], p['version']) for p in metadata['packages']}
    docs = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip()) / 'share/doc'
    output = ROOT / 'bin/THIRD-PARTY-NOTICES.txt'
    output.parent.mkdir(exist_ok=True)
    shutil.copyfile(docs / 'rust/COPYRIGHT-library.html', output.with_name('RUST-LIBRARY-LICENSES.html'))
    sections = ['Rust standard library: see RUST-LIBRARY-LICENSES.html.']
    for name in ('README.txt', 'COPYING.RUNTIME', 'COPYING3'):
        sections.append('GNU toolchain — ' + name + '\n\n' + (docs / name).read_text(encoding='utf-8').strip())
    with ThreadPoolExecutor(max_workers=8) as pool:
        sections.extend(pool.map(notices, (p for p in packages if 'checksum' in p and (p['name'], p['version']) in windows_crates)))
    text = '\n\n' + ('\n\n' + '=' * 72 + '\n\n').join(sections)
    output.write_text('Office Preview renderer — Rust dependency licenses' + text + '\n', encoding='utf-8', newline='\n')
