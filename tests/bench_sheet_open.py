"""Windows: time a native Tern workbook open through a verified physical cell click.

Run once per plugin with the same tern.exe and --rounds. Each sample starts in a
new, already-responsive 1280x800 window on a private daemon. Fresh/warm refer
only to the plugin's on-disk renderer cache, not Windows' filesystem cache.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns
from zipfile import ZipFile

from bench_pane_navigation import ROOT, Window, until

ROWS, COLS = 1200, 24
CACHE = Path('config/plugin-data/tern-office/cache')
TARGET = ".xg > [data-id$='.2:2']"


def fingerprint(path):
    digest = sha256()
    with path.open('rb') as src:
        for chunk in iter(lambda: src.read(1024 * 1024), b''):
            digest.update(chunk)
    return digest.hexdigest()


def fixture(path):
    # Keep the fixture's other two small tabs. Reuse its ZipInfo records (including
    # timestamps), so independent benchmark runs get byte-identical XLSX files.
    data = ['<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>']
    values = long_labels = 0
    for row in range(1, ROWS + 1):
        data.append(f'<row r="{row}">')
        for col in range(1, COLS + 1):
            ref = f'{chr(64 + col)}{row}'
            if row % 5 == 1 and col <= 4:
                if col != 1:
                    continue
                data.append(f'<c r="{ref}" t="inlineStr"><is><t>Quarterly inventory reconciliation '
                            f'for distribution center {row:04d}: shipping and receiving totals</t></is></c>')
                long_labels += 1
            else:
                data.append(f'<c r="{ref}"><v>{(row - 1) * COLS + col}</v></c>')
            values += 1
        data.append('</row>')
    data.append('</sheetData></worksheet>')
    sheet = ''.join(data).encode()
    with ZipFile(ROOT / 'tests/fixtures/sample.xlsx') as src, ZipFile(path, 'w') as dest:
        for entry in src.infolist():
            payload = sheet if entry.filename == 'xl/worksheets/sheet1.xml' else src.read(entry)
            dest.writestr(entry, payload)
    print(f'Active sheet: {ROWS} rows x {COLS} columns, {values} populated cells; {long_labels} '
          f'long labels followed by three blanks. Two small fixture tabs retained.\n'
          f'XLSX: {path.stat().st_size} bytes, sha256={fingerprint(path)}', flush=True)


def stage(plugin, dest):
    # In particular, do not time a renderer launched from a network-backed checkout
    # against one on local disk. Stage just the native preview runtime, identically.
    dest.mkdir()
    for path in [plugin / 'plugin.toml', *plugin.glob('*.css'), *plugin.glob('*.luau')]:
        shutil.copy2(path, dest / path.name)
    shutil.copytree(plugin / 'lib', dest / 'lib')
    (dest / 'bin/windows').mkdir(parents=True)
    shutil.copy2(plugin / 'bin/windows/office-preview.exe', dest / 'bin/windows')


def sample(root, plugin, tern, startup, book):
    win = Window(root, plugin, tern, startup)
    try:
        start = perf_counter_ns()
        win.open(book)
        nodes = until(lambda: win.tree(TARGET), lambda ns: ns and all(n > 0 for n in ns[0]['rect'][2:]), timeout=30)
        x, y, w, h = nodes[0]['rect']
        cx, cy = x + w / 2, y + h / 2
        if not (0 <= cx < 1280 and 0 <= cy < 800):
            raise ValueError(f'B2 is not visible: {nodes[0]["rect"]}')
        win.command(f'click {cx} {cy}')
        win.wait_text('.op-cell', re.compile(r'^B2\s+26$'))
        return (perf_counter_ns() - start) / 1e6
    finally:
        win.close()


def manifest(cache):
    meta_path, = cache.glob('*/meta.json')
    meta = json.loads(meta_path.read_bytes())
    sheet = meta['sheets'][meta['active']]
    part = sheet['parts'][0]
    path = meta_path.with_name(part['file'] + '.json')
    return (path.relative_to(cache), path.stat().st_mtime_ns, meta_path.stat().st_mtime_ns), (
        f"{len(sheet['parts'])} active-sheet parts; first rows {part['label']}, {path.stat().st_size} bytes (part JSON)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plugin', type=Path, default=ROOT)
    parser.add_argument('--tern', type=Path, default=shutil.which('tern.exe'))
    parser.add_argument('--rounds', type=int, default=5)
    args = parser.parse_args()
    if os.name != 'nt' or not args.tern or not args.tern.is_file() or args.rounds < 1:
        parser.error('requires Windows, --tern path/to/tern.exe, and positive --rounds')
    tern = args.tern.resolve()
    print(f'Tern: {tern}; sha256={fingerprint(tern)}\nPlugin: {args.plugin.resolve()}', flush=True)
    with TemporaryDirectory(prefix='tn-sheet-') as tmp:
        root = Path(tmp)
        plugin, startup, book = root / 'plugin', root / 'startup.txt', root / 'book.xlsx'
        stage(args.plugin.resolve(), plugin)
        startup.write_text('Tern benchmark ready', encoding='utf-8')
        fixture(book)
        fresh, warm = [], []
        for i in range(1, args.rounds + 1):
            a, b = root / f'fresh-{i}', root / f'warm-{i}'
            fresh.append(sample(a, plugin, tern, startup, book))
            identity, description = manifest(a / CACHE)
            if i == 1:
                print(description, flush=True)
            # Transfer only the rendered files. No live pane, Lua table, selected
            # address, or daemon state survives from the fresh window to the warm one.
            (b / CACHE).parent.mkdir(parents=True)
            (a / CACHE).rename(b / CACHE)
            warm.append(sample(b, plugin, tern, startup, book))
            if manifest(b / CACHE)[0] != identity:
                raise ValueError('warm renderer cache was rebuilt')
            print(f'Round {i}: fresh {fresh[-1]:.1f} ms; warm {warm[-1]:.1f} ms', flush=True)
        for label, values in [('fresh', fresh), ('warm', warm)]:
            print(f'{label} renderer disk cache: n={len(values)}, median={median(values):.1f} ms', flush=True)


if __name__ == '__main__':
    main()
