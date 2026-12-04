"""Build a private platform-specific engine: python scripts/univer/build.py --out PATH

Only allowlisted, Git-blob-verified source files are opened (never the upstream
credential modules or a release package). --source accepts a local source checkout.
"""
import argparse
import base64
import concurrent.futures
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

sys.dont_write_bytecode = True  # A build must not modify the installed plugin.
from adapt import adapt
from dependencies import PNPM, REGISTRY, project

HERE = Path(__file__).resolve().parent
UPSTREAM = '98966af4524c0dda55e44b45a8efec173a10ee52'
RAW = f'https://raw.githubusercontent.com/dream-num/dsh-univer-office/{UPSTREAM}/'
PNPM_INTEGRITY = '8ACC5bKDoZm3Tgedoo0VXACP4jL0TIoG6n3foBTs9xn8Ni95DsxnsoEG3awq+yTEmpoHkVnaVgss59Hpjv0Rrw=='


def download(url):
    try:
        with urlopen(Request(url, headers={'User-Agent': 'tern-office-engine-builder'}), timeout=90) as res:
            return res.read()
    except OSError as exc:
        raise RuntimeError(f'Cannot fetch {url}: {exc}') from exc


def stage(work, source):
    def copy(entry):
        sha, name = entry.split('  ', 1)
        data = (source / name).read_bytes() if source else download(RAW + name)
        digest = hashlib.sha1(b'blob %d\0' % len(data))
        digest.update(data)
        if digest.hexdigest() != sha:
            raise ValueError(f'Upstream integrity mismatch: {name} (use an unmodified LF checkout)')
        dest = work / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(copy, (HERE / 'inputs.lock').read_text().splitlines()))


def manager(work):
    url = REGISTRY + f'pnpm/-/pnpm-{PNPM}.tgz'
    data = download(url)
    if hashlib.sha512(data).digest() != base64.b64decode(PNPM_INTEGRITY):
        raise ValueError(f'Package manager integrity mismatch: {url}')
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:
        archive.extractall(work / 'manager', filter='data')
    return work / 'manager/package/bin/pnpm.mjs'


def build(source, out):
    if out.exists():
        raise ValueError(f'Output must not already exist: {out}')
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='tern-engine-build-') as name, tempfile.TemporaryDirectory(prefix='.tern-office-', dir=out.parent) as dest:
        work = Path(name)
        output = Path(dest) / 'engine'
        output.mkdir()
        stage(work, source)
        manifest = json.loads((work / 'package.json').read_text(encoding='utf-8'))
        lock = (work / 'pnpm-lock.yaml').read_text(encoding='utf-8')
        adapt(work)
        project(work, manifest, lock)
        project(output, manifest, lock, runtime=True)
        node = shutil.which('node')
        if not node:
            raise RuntimeError('Install Node.js >=22.19 and put node on PATH')
        env = {k: os.environ[k] for k in os.environ if not k.upper().startswith(('UNIVER_LICENSE', 'VITE_', 'NODE_OPTIONS'))}
        env['CI'] = 'true'
        env['COREPACK_ENABLE_PROJECT_SPEC'] = '0'
        subprocess.run([node, '-e', "const [m,n]=process.versions.node.split('.').map(Number);if(m<22||m===22&&n<19)throw Error('Node >=22.19 required')"], check=True, env=env)
        pnpm = manager(work)
        def install(root):
            subprocess.run([node, pnpm, 'install', '--frozen-lockfile', '--ignore-scripts', '--reporter=append-only'], cwd=root, env=env, check=True)
        install(work)
        for target in ['lib', 'worker', 'gateway', 'render', 'viewer']:
            subprocess.run([node, '--max-old-space-size=8192', 'scripts/build.mjs', target], cwd=work, env=env, check=True)
        install(output)
        for folder in ['lib', 'artifacts']:
            shutil.move(work / folder, output / folder)
        shutil.copyfile(work / 'LICENSE', output / 'UPSTREAM-LICENSE')
        finish(node, output, env)
        output.rename(out)
    print(f'Built private local engine: {out}')


def finish(node, output, env):
    for name in ['lib/worker-child.mjs', 'lib/tern-provider.mjs', 'artifacts/gateway.cjs', 'artifacts/unit-content-worker.mjs', 'artifacts/collaboration-runtime-worker.mjs', 'artifacts/viewer/index.html', 'artifacts/render-machine/index.html']:
        if not (output / name).is_file() or not (output / name).stat().st_size:
            raise ValueError(f'Incomplete engine: missing {name}')
    for chunks in ['artifacts/worker-chunks/*.mjs', 'artifacts/viewer/assets/*.js', 'artifacts/render-machine/assets/*.js']:
        if next(output.glob(chunks), None) is None:
            raise ValueError(f'Incomplete engine: missing {chunks}')
    # The SDK bindings must actually load, not just have a package.json for another platform.
    arch = subprocess.check_output([node, '--input-type=module', '-e', '''import { createRequire } from 'node:module';
const require=createRequire(import.meta.url);require('@univerjs-pro/exchange-node-binding');require('@univerjs-pro/engine-formula-rust-binding');require.resolve('@univerjs-pro/cli-assets/manifest.json');await import('puppeteer-core');
if(typeof (await import('./lib/tern-provider.mjs')).createOfficeService!=='function') throw Error('Missing provider');process.stdout.write(process.platform+'-'+process.arch);
'''], cwd=output, env=env, text=True)
    (output / 'engine.json').write_text(json.dumps({'format': 1, 'upstream': UPSTREAM, 'version': '0.6.2', 'platform': arch}, indent=2) + '\n', encoding='utf-8')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--out', required=True, type=Path)
    p.add_argument('--source', type=Path, help='Optional LF source tree at the pinned commit')
    args = p.parse_args()
    build(args.source, args.out.resolve())
