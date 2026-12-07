"""Collect Windows toolchain notices and checksum-pinned crate licenses (Python 3.11+)."""
from concurrent.futures import ThreadPoolExecutor
import hashlib, io, json, shutil, subprocess, tarfile, tomllib
from pathlib import Path, PurePosixPath
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent.parent

def notices(pkg):
    name, ver = pkg['name'], pkg['version']
    with urlopen(f'https://static.crates.io/crates/{name}/{name}-{ver}.crate', timeout=40) as r: data = r.read()
    if hashlib.sha256(data).hexdigest() != pkg['checksum']: raise ValueError(f'{name}: checksum differs from Cargo.lock')
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as a:
        pre = f'{name}-{ver}/'
        mf = tomllib.loads(a.extractfile(pre + 'Cargo.toml').read().decode())['package']
        parts = [f'{name} {ver} — {mf.get("license", "see license file")}']
        for m in sorted(a.getmembers(), key=lambda e: e.name):
            p = PurePosixPath(m.name.removeprefix(pre))
            if m.isfile() and (p.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'COPYRIGHT', 'NOTICE')) or str(p) == mf.get('license-file')):
                parts.extend([str(p), a.extractfile(m).read().decode().strip()])
        if len(parts) == 1: raise ValueError(f'{name}: no license text found')
        return '\n\n'.join(parts)

if __name__ == '__main__':
    pkgs = tomllib.loads((ROOT / 'native/Cargo.lock').read_text())['package']
    meta = json.loads(subprocess.check_output(['cargo', 'metadata', '--locked', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-gnu', '--manifest-path', str(ROOT / 'native/Cargo.toml')]))
    win = {(p['name'], p['version']) for p in meta['packages']}
    docs = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip()) / 'share/doc'
    out = ROOT / 'bin/THIRD-PARTY-NOTICES.txt'; out.parent.mkdir(exist_ok=True)
    shutil.copyfile(docs / 'rust/COPYRIGHT-library.html', out.with_name('RUST-LIBRARY-LICENSES.html'))
    secs = ['Rust standard library: see RUST-LIBRARY-LICENSES.html.'] + [f'GNU toolchain — {n}\n\n' + (docs / n).read_text(encoding='utf-8').strip() for n in ('README.txt', 'COPYING.RUNTIME', 'COPYING3')]
    with ThreadPoolExecutor(max_workers=8) as pool:
        secs.extend(pool.map(notices, (p for p in pkgs if 'checksum' in p and (p['name'], p['version']) in win)))
    out.write_text('Office Preview renderer — Rust dependency licenses\n\n' + ('\n\n' + '=' * 72 + '\n\n').join(secs) + '\n', encoding='utf-8', newline='\n')
