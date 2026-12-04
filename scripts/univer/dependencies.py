"""Project only the selected applications from the integrity-pinned upstream pnpm lock.

The file is verified before this parser runs. Keep package metadata and peer-qualified
snapshot identities verbatim; never resolve a floating range or install the DSH importer.
"""
import json
import re
from pathlib import Path

REGISTRY = 'https://registry.npmjs.org/'
PNPM = '11.23.0'
MANAGER = 'pnpm@' + PNPM
NATIVES = ('@univerjs-pro/engine-formula-rust-binding', '@univerjs-pro/exchange-node-binding')
BUILD_TOOLS = {'@base-ui/react', '@tailwindcss/vite', '@vitejs/plugin-react', 'busboy',
               'class-variance-authority', 'clsx', 'esbuild', 'jsdom', 'lucide-react', 'prismjs',
               'react', 'react-dom', 'rxjs', 'sirv', 'tailwind-merge', 'tailwindcss',
               'tw-animate-css', 'vite', 'ws'}


def blocks(text):
    entries = re.split(r'(?m)^  ([^ \n].*?):(?: \{\})?\n', text)[1:]
    return {key.strip("'"): value.rstrip() for key, value in zip(entries[::2], entries[1::2])}


def keyline(key, value):
    return f"  '{key}':" + ('\n' + value + '\n\n' if value else ' {}\n\n')


def project(directory, original_manifest, original_lock, runtime=False):
    packages, snapshots = original_lock.split('\nsnapshots:\n')
    importers, packages = packages.split('\npackages:\n')
    package_map, snapshot_map = blocks(packages), blocks(snapshots)
    root = importers.split('\n  .:\n', 1)[1].split('\n  packages/', 1)[0]
    resolved = {k.strip("'"): v.strip("'") for k, v in re.findall(
        r'(?m)^      (\S+):\n        specifier: [^\n]+\n        version: (\S+)$', root)}
    specs = original_manifest['dependencies'].copy()
    for name in NATIVES:
        matches = [key.split('@')[-1] for key in package_map if key.startswith(name + '@')]
        if len(matches) != 1:
            raise ValueError(f'Expected a single pinned {name} version')
        specs[name] = resolved[name] = matches[0]
    if not runtime:
        specs.update({k: v for k, v in original_manifest['devDependencies'].items()
                      if k in BUILD_TOOLS or k.startswith(('@univer', '@types/'))})
    dependencies = ''.join(f"      '{k}':\n        specifier: '{specs[k]}'\n        version: '{resolved[k]}'\n" for k in sorted(specs))
    todo = [k + '@' + resolved[k] for k in specs]
    keep = set()
    while todo:
        key = todo.pop()
        if key in keep:
            continue
        if key.startswith(('@deepseek-ai/', 'dsh-univer-')):
            raise ValueError(f'Forbidden host dependency: {key}')
        keep.add(key)
        for section in re.findall(r'(?m)^    (?:optionalDependencies|dependencies):\n((?:      [^\n]+\n?)+)', snapshot_map[key]):
            for entry in section.splitlines():
                name, version = (v.strip(" '") for v in entry.split(': ', 1))
                target = name + '@' + version
                if target not in snapshot_map and version in snapshot_map:
                    target = version  # pnpm alias
                todo.append(target)
    versions = {key.split('(', 1)[0] for key in keep}
    (directory / 'pnpm-lock.yaml').write_text("lockfileVersion: '9.0'\nsettings:\n  autoInstallPeers: true\n  excludeLinksFromLockfile: false\nimporters:\n  .:\n    dependencies:\n" + dependencies + '\npackages:\n\n' + ''.join(keyline(k, package_map[k]) for k in sorted(versions)) + 'snapshots:\n\n' + ''.join(keyline(k, snapshot_map[k]) for k in sorted(keep)), encoding='utf-8')
    (directory / 'package.json').write_text(json.dumps({'name': 'tern-office-engine', 'private': True,
        'type': 'module', 'packageManager': MANAGER, 'dependencies': specs}, indent=2), encoding='utf-8')
    config = 'packages: []\nminimumReleaseAge: 0\nregistry: ' + REGISTRY + '\n'
    # Keep build paths short on Windows, and produce an independent deployable runtime tree.
    (directory / 'pnpm-workspace.yaml').write_text(config + 'nodeLinker: hoisted\npackageImportMethod: copy\n', encoding='utf-8')
