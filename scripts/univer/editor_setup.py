"""Privately build/install the Windows Word/Excel editor (Node >=22.19, Python >=3.12)."""
import argparse, base64, hashlib, io, json, os, re, shutil, subprocess, sys, tarfile, tempfile
from pathlib import Path
from urllib.request import Request, urlopen

sys.dont_write_bytecode = True
HERE, SOURCE = Path(__file__).resolve().parent, Path(__file__).resolve().parents[2] / 'editor-src'
REVISION, SDK, REGISTRY, PNPM = '98966af4524c0dda55e44b45a8efec173a10ee52', '1.6.2', 'https://registry.npmjs.org/', '11.23.0'
PINS = {'package.json': '5034760df953ecf2587c6d141a3b3263d2fa4ffd', 'pnpm-lock.yaml': '1f5734c571f623a8f0b5ce5bc9fae2839206844a'}
PNPM_SHA512 = '8ACC5bKDoZm3Tgedoo0VXACP4jL0TIoG6n3foBTs9xn8Ni95DsxnsoEG3awq+yTEmpoHkVnaVgss59Hpjv0Rrw=='
NATIVES = ('@univerjs-pro/engine-formula-rust-binding', '@univerjs-pro/exchange-node-binding')

def blocks(text):
    e = re.split(r'(?m)^  ([^ \n].*?):(?: \{\})?\n', text)[1:]
    return {k.strip("'"): v.rstrip() for k, v in zip(e[::2], e[1::2])}

def keyline(k, v): return f"  '{k}':" + ('\n' + v + '\n\n' if v else ' {}\n\n')

def project(directory, requested, original_lock):
    packages, snapshots = original_lock.split('\nsnapshots:\n'); importers, packages = packages.split('\npackages:\n')
    pkg_map, snap_map = blocks(packages), blocks(snapshots)
    root = importers.split('\n  .:\n', 1)[1].split('\n  packages/', 1)[0]
    resolved = {k.strip("'"): v.strip("'") for k, v in re.findall(r'(?m)^      (\S+):\n        specifier: [^\n]+\n        version: (\S+)$', root)}
    specs = requested.copy()
    for n, s in specs.items():
        if n not in resolved and n + '@' + s in snap_map: resolved[n] = s
    for n in NATIVES:
        m = [k.split('@')[-1] for k in pkg_map if k.startswith(n + '@')]
        if len(m) != 1: raise ValueError(f'Expected a single pinned {n} version')
        specs[n] = resolved[n] = m[0]
    deps = ''.join(f"      '{k}':\n        specifier: '{specs[k]}'\n        version: '{resolved[k]}'\n" for k in sorted(specs))
    todo, keep = [k + '@' + resolved[k] for k in specs], set()
    while todo:
        key = todo.pop()
        if key in keep: continue
        if key.startswith(('@deepseek-ai/', 'dsh-univer-')): raise ValueError(f'Forbidden host dependency: {key}')
        keep.add(key)
        for sec in re.findall(r'(?m)^    (?:optionalDependencies|dependencies):\n((?:      [^\n]+\n?)+)', snap_map[key]):
            for entry in sec.splitlines():
                name, ver = (v.strip(" '") for v in entry.split(': ', 1)); t = name + '@' + ver
                todo.append(ver if t not in snap_map and ver in snap_map else t)
    versions = {k.split('(', 1)[0] for k in keep}
    (directory / 'pnpm-lock.yaml').write_text("lockfileVersion: '9.0'\nsettings:\n  autoInstallPeers: true\n  excludeLinksFromLockfile: false\nimporters:\n  .:\n    dependencies:\n" + deps + '\npackages:\n\n' + ''.join(keyline(k, pkg_map[k]) for k in sorted(versions)) + 'snapshots:\n\n' + ''.join(keyline(k, snap_map[k]) for k in sorted(keep)), encoding='utf-8')
    (directory / 'package.json').write_text(json.dumps({'name': 'tern-office-engine', 'private': True, 'type': 'module', 'packageManager': 'pnpm@' + PNPM, 'dependencies': specs}, indent=2), encoding='utf-8')
    (directory / 'pnpm-workspace.yaml').write_text('packages: []\nminimumReleaseAge: 0\nregistry: ' + REGISTRY + '\nnodeLinker: hoisted\npackageImportMethod: copy\n', encoding='utf-8')

def cached_download(name, url, matches):
    d = Path(os.environ['LOCALAPPDATA']) / 'Tern/cache/office-editor'; f = d / name
    if f.is_file() and matches(data := f.read_bytes()): return data
    with urlopen(Request(url, headers={'User-Agent': 'tern-office-editor-builder'}), timeout=90) as r: data = r.read()
    if not matches(data): raise ValueError(f'Pinned input failed integrity verification: {name}')
    d.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=d, delete=False) as tmp: tmp.write(data)
    try: os.replace(tmp.name, f)
    finally: Path(tmp.name).unlink(missing_ok=True)
    return data

def verified_inputs(source):
    res, cand = {}, source or Path(tempfile.gettempdir()) / ('tern-office-src-' + REVISION[:12])
    for name, exp in PINS.items():
        ok = lambda b, e=exp: hashlib.sha1(b'blob %d\0' % len(b) + b).hexdigest() == e
        try:
            with (cand / name).open('rb') as h: data = h.read(2 * 1024 * 1024)
            if not ok(data): raise ValueError(f'Upstream integrity mismatch: {name}')
        except (OSError, ValueError):
            if source: raise
            data = cached_download(exp + '-' + name, f'https://raw.githubusercontent.com/dream-num/dsh-univer-office/{REVISION}/{name}', ok)
        res[name] = data.decode('utf-8')
    return json.loads(res['package.json']), res['pnpm-lock.yaml']

def install(out, source):
    if sys.platform != 'win32' or sys.version_info < (3, 12): raise RuntimeError('Windows and Python >=3.12 required')
    node = shutil.which('node')
    if not node: raise RuntimeError('Install Node.js >=22.19 and put node.exe on PATH')
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(('UNIVER_', 'VITE_', 'NODE_', 'NPM_CONFIG_', 'PNPM_'))} | {'CI': 'true', 'COREPACK_ENABLE_PROJECT_SPEC': '0'}
    run = lambda args, cwd, **kw: subprocess.run([node, *args], cwd=cwd, env=env, check=True, **kw)
    arch = run(['-e', "const [m,n]=process.versions.node.split('.').map(Number);if(m<22||m===22&&n<19)throw Error('Node >=22.19 required');process.stdout.write(process.platform+'-'+process.arch)"], HERE, capture_output=True, text=True).stdout
    h = hashlib.sha256()
    for f in sorted([*SOURCE.glob('*'), HERE / 'editor_build.mjs', HERE / 'editor_exchange.mjs', HERE / 'editor_setup.py']): h.update(f.name.encode() + b'\0' + f.read_bytes() + b'\0')
    stamp, ui, lib, meta = h.hexdigest(), out / 'artifacts/editor', out / 'lib', out / 'editor.json'
    try:
        rec = json.loads(meta.read_text(encoding='utf-8'))
        if rec['format'] == 2 and rec['version'] == stamp and rec['platform'] == arch and (ui / 'index.html').is_file() and (lib / 'direct-exchange.mjs').is_file() and rec['assets'] and all(Path(n).name == n and (ui / 'assets' / n).stat().st_size == sz for n, sz in rec['assets'].items()):
            run(['--input-type=module', '-e', "await (await import('./lib/direct-exchange.mjs')).configureExchange({})"], out, capture_output=True); print('Local editor is already installed.'); return
    except (OSError, KeyError, TypeError, ValueError, subprocess.CalledProcessError): pass
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='tern-ed-') as build, tempfile.TemporaryDirectory(prefix='.tern-ed-', dir=out.parent) as dist:
        work, stage = Path(build), Path(dist); print('Reading pinned SDK lock...', flush=True)
        manifest, lock = verified_inputs(source)
        pkgs = {p for g in json.loads((SOURCE / 'features.json').read_text(encoding='utf-8')).values() for p in g} | {'@univerjs/core', '@univerjs-pro/exchange-node', 'esbuild', 'vite', 'react', 'react-dom', 'rxjs', 'prismjs'}
        project(work, {k: manifest['devDependencies'][k] for k in pkgs} | {'saxes': '6.0.0'}, lock)
        tgz = cached_download(f'pnpm-{PNPM}.tgz', f'{REGISTRY}pnpm/-/pnpm-{PNPM}.tgz', lambda raw: hashlib.sha512(raw).digest() == base64.b64decode(PNPM_SHA512))
        with tarfile.open(fileobj=io.BytesIO(tgz), mode='r:gz') as a: a.extractall(work / 'manager', filter='data')
        install_args = [work / 'manager/package/bin/pnpm.mjs', 'install', '--frozen-lockfile', '--ignore-scripts', '--prefer-offline', '--reporter=append-only']
        run(install_args, work); shutil.copytree(SOURCE, work / 'editor-src')
        for sc in ('editor_build.mjs', 'editor_exchange.mjs'): shutil.copyfile(HERE / sc, work / sc)
        pack = stage / 'sdk'; pack.mkdir(); run(['editor_exchange.mjs', pack / 'exchange.mjs'], work); run(['--max-old-space-size=8192', 'editor_build.mjs', stage / 'ui'], work)
        probe = "const p=require('node:path'),f=require('node:fs');for(const n of ['exchange-node-binding','engine-formula-rust-binding']){const d=p.resolve('node_modules/@univerjs-pro',n);if(JSON.parse(f.readFileSync(p.join(d,'package.json'))).version!=='1.3.1')process.exit(1);require(d)}"
        if not out.is_dir() or subprocess.run([node, '-e', probe], cwd=out, env=env, capture_output=True).returncode: project(pack, {}, lock); run(install_args, pack)
        lib.mkdir(parents=True, exist_ok=True); (ui / 'assets').mkdir(parents=True, exist_ok=True)
        rel = lib / ('editor-sdk-' + Path(dist).name.removeprefix('.tern-ed-')); pack.rename(rel)
        try: run(['--input-type=module', '-e', "const x=await import('./exchange.mjs');await x.configureExchange({});if(typeof x.SaxesParser!=='function'||typeof x.exportToBuffer!=='function')throw Error('Incomplete Exchange adapter')"], rel)
        except BaseException: shutil.rmtree(rel); raise
        assets = {f.name: f.stat().st_size for f in (stage / 'ui/assets').iterdir()}
        for n in assets: os.replace(stage / 'ui/assets' / n, ui / 'assets' / n)
        bridge = stage / 'direct-exchange.mjs'; bridge.write_text(f"export * from './{rel.name}/exchange.mjs';\n", encoding='utf-8'); os.replace(bridge, lib / bridge.name)
        os.replace(stage / 'ui/index.html', ui / 'index.html')
        marker = stage / 'editor.json'; marker.write_text(json.dumps({'format': 2, 'sdk': SDK, 'version': stamp, 'platform': arch, 'assets': assets}), encoding='utf-8'); os.replace(marker, meta)
    print(f'Private editor installed: {out}', flush=True)

if __name__ == '__main__':
    p = argparse.ArgumentParser(description='Install or upgrade the standalone local Univer Word/Excel editor')
    p.add_argument('--out', type=Path, required=True); p.add_argument('--source', type=Path)
    o = p.parse_args(); install(o.out.resolve(), o.source)
