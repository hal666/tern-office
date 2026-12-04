r"""Privately build/install the Windows Word/Excel editor (new or existing engine).

PowerShell, in the installed plugin directory, with Node >=22.19 and Python >=3.12:
  py -3 -B -u scripts/univer/editor_setup.py --out "$env:LOCALAPPDATA\Tern\plugin-data\tern-office\engine"
Optionally pass --source <unmodified pinned checkout> to use its manifest and lock locally.
No DSH, global pnpm, server key, or Office process is used during the build.
"""
import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from urllib.request import Request, urlopen

sys.dont_write_bytecode = True
from dependencies import PNPM, REGISTRY, project

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[1] / 'editor-src'
REVISION = '98966af4524c0dda55e44b45a8efec173a10ee52'
SDK = '1.6.2'
PINS = {'package.json': '5034760df953ecf2587c6d141a3b3263d2fa4ffd', 'pnpm-lock.yaml': '1f5734c571f623a8f0b5ce5bc9fae2839206844a'}
PNPM_SHA512 = '8ACC5bKDoZm3Tgedoo0VXACP4jL0TIoG6n3foBTs9xn8Ni95DsxnsoEG3awq+yTEmpoHkVnaVgss59Hpjv0Rrw=='


def fetch(url):
    with urlopen(Request(url, headers={'User-Agent': 'tern-office-editor-builder'}), timeout=90) as response:
        return response.read()


def cached_download(name, url, matches):
    # Lives outside document directories. Never trust or extract a cache entry without checking the pin.
    directory = Path(os.environ['LOCALAPPDATA']) / 'Tern/cache/office-editor'
    file = directory / name
    if file.is_file():
        data = file.read_bytes()
        if matches(data):
            return data
    data = fetch(url)
    if not matches(data):
        raise ValueError(f'Pinned input failed integrity verification: {name}')
    directory.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=directory, delete=False) as tmp:
        tmp.write(data)
    try:
        os.replace(tmp.name, file)
    finally:
        Path(tmp.name).unlink(missing_ok=True)
    return data


def verified_inputs(source):
    result = {}
    candidate = source or Path(tempfile.gettempdir()) / ('tern-office-src-' + REVISION[:12])
    for name, expected in PINS.items():
        def matches(data):
            return hashlib.sha1(b'blob %d\0' % len(data) + data).hexdigest() == expected
        try:
            with (candidate / name).open('rb') as handle:
                data = handle.read(2 * 1024 * 1024)
            if not matches(data):
                raise ValueError(f'Upstream integrity mismatch: {name} (an unmodified LF checkout is required)')
        except (OSError, ValueError):
            if source:
                raise
            data = cached_download(expected + '-' + name, f'https://raw.githubusercontent.com/dream-num/dsh-univer-office/{REVISION}/{name}', matches)
        result[name] = data.decode('utf-8')
    return json.loads(result['package.json']), result['pnpm-lock.yaml']


def manager(work):
    name = f'pnpm-{PNPM}.tgz'
    digest = base64.b64decode(PNPM_SHA512)
    data = cached_download(name, f'{REGISTRY}pnpm/-/{name}', lambda raw: hashlib.sha512(raw).digest() == digest)
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:
        archive.extractall(work / 'manager', filter='data')
    return work / 'manager/package/bin/pnpm.mjs'


def source_version():
    h = hashlib.sha256()
    for file in sorted([*SOURCE.glob('*'), HERE / 'editor_build.mjs', HERE / 'editor_exchange.mjs', HERE / 'editor_setup.py', HERE / 'dependencies.py']):
        h.update(file.name.encode() + b'\0' + file.read_bytes() + b'\0')
    return h.hexdigest()


def build_project(work, original, lock):
    features = json.loads((SOURCE / 'features.json').read_text(encoding='utf-8'))
    packages = {p for group in features.values() for p in group}
    packages.update(['@univerjs/core', '@univerjs-pro/exchange-node', 'esbuild', 'vite', 'react', 'react-dom', 'rxjs', 'prismjs'])
    specs = {key: original['devDependencies'][key] for key in packages}
    # Promote the exact existing transitive XML parser to a direct build dependency. No range resolution.
    specs['saxes'] = '6.0.0'
    project(work, specs, lock)


def install(out, source):
    if sys.platform != 'win32' or sys.version_info < (3, 12):
        raise RuntimeError('Windows and Python >=3.12 required')
    node = shutil.which('node')
    if not node:
        raise RuntimeError('Install Node.js >=22.19 and put node.exe on PATH')
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(('UNIVER_', 'VITE_', 'NODE_', 'NPM_CONFIG_', 'PNPM_'))}
    env.update(CI='true', COREPACK_ENABLE_PROJECT_SPEC='0')
    def run(args, cwd, **kw):
        return subprocess.run([node, *args], cwd=cwd, env=env, check=True, **kw)
    arch = run(['-e', "const [m,n]=process.versions.node.split('.').map(Number);if(m<22||m===22&&n<19)throw Error('Node >=22.19 required');process.stdout.write(process.platform+'-'+process.arch)"], HERE, capture_output=True, text=True).stdout
    stamp = source_version()
    ui = out / 'artifacts/editor'
    lib = out / 'lib'
    metadata = out / 'editor.json'
    def healthy():
        try:
            record = json.loads(metadata.read_text(encoding='utf-8'))
            if not (record['format'] == 1 and record['version'] == stamp and record['platform'] == arch and (ui / 'index.html').is_file() and (lib / 'direct-exchange.mjs').is_file()):
                return False
            if not record['assets'] or not all(Path(name).name == name and (ui / 'assets' / name).stat().st_size == size for name, size in record['assets'].items()):
                return False
            run(['--input-type=module', '-e', "await (await import('./lib/direct-exchange.mjs')).configureExchange({})"], out, capture_output=True)
            return True
        except (OSError, KeyError, TypeError, ValueError, subprocess.CalledProcessError):
            return False
    if healthy():
        print('Local editor is already installed.')
        return
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='tern-ed-') as build, tempfile.TemporaryDirectory(prefix='.tern-ed-', dir=out.parent) as dist:
        work, stage = Path(build), Path(dist)
        print('Reading pinned SDK lock...', flush=True)
        manifest, lock = verified_inputs(source)
        build_project(work, manifest, lock)
        pnpm = manager(work)
        install_args = [pnpm, 'install', '--frozen-lockfile', '--ignore-scripts', '--prefer-offline', '--reporter=append-only']
        run(install_args, work)
        shutil.copytree(SOURCE, work / 'editor-src')
        for script in ['editor_build.mjs', 'editor_exchange.mjs']:
            shutil.copyfile(HERE / script, work / script)
        pack = stage / 'sdk'
        pack.mkdir()
        run(['editor_exchange.mjs', pack / 'exchange.mjs'], work)
        run(['--max-old-space-size=8192', 'editor_build.mjs', stage / 'ui'], work)
        # Either reuse the operator's matching native runtime, or install an isolated frozen closure.
        # Never mutate engine/node_modules, which may be in use by the old Viewer or another session.
        probe = "const p=require('node:path'),f=require('node:fs');for(const n of ['exchange-node-binding','engine-formula-rust-binding']){const d=p.resolve('node_modules/@univerjs-pro',n);if(JSON.parse(f.readFileSync(p.join(d,'package.json'))).version!=='1.3.1')process.exit(1);require(d)}"
        if not out.is_dir() or subprocess.run([node, '-e', probe], cwd=out, env=env, capture_output=True).returncode:
            project(pack, {}, lock)
            run(install_args, pack)
        # Versioned server modules and immutable browser chunks keep already-open editors usable.
        lib.mkdir(parents=True, exist_ok=True)
        (ui / 'assets').mkdir(parents=True, exist_ok=True)
        release = lib / ('editor-sdk-' + Path(dist).name.removeprefix('.tern-ed-'))
        pack.rename(release)
        try:
            run(['--input-type=module', '-e', "const x=await import('./exchange.mjs');await x.configureExchange({});if(typeof x.SaxesParser!=='function'||typeof x.exportToBuffer!=='function')throw Error('Incomplete Exchange adapter')"], release)
        except BaseException:
            shutil.rmtree(release)
            raise
        assets = {file.name: file.stat().st_size for file in (stage / 'ui/assets').iterdir()}
        for name in assets:
            os.replace(stage / 'ui/assets' / name, ui / 'assets' / name)
        # Publish entry points only after every asset and binding is present.
        bridge = stage / 'direct-exchange.mjs'
        bridge.write_text(f"export * from './{release.name}/exchange.mjs';\n", encoding='utf-8')
        os.replace(bridge, lib / bridge.name)
        os.replace(stage / 'ui/index.html', ui / 'index.html')
        marker = stage / 'editor.json'
        marker.write_text(json.dumps({'format': 1, 'sdk': SDK, 'version': stamp, 'platform': arch, 'assets': assets}), encoding='utf-8')
        os.replace(marker, metadata)
    print(f'Private editor installed: {out}', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description='Install or upgrade the standalone local Univer Word/Excel editor')
    parser.add_argument('--out', type=Path, required=True, help='Private engine directory')
    parser.add_argument('--source', type=Path, help=f'Optional local LF checkout of {REVISION}')
    opts = parser.parse_args()
    install(opts.out.resolve(), opts.source)
