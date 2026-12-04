"""Compare two Windows renderers on the same inputs; no Office, user files or third-party Python packages."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter_ns
from zipfile import ZIP_DEFLATED, ZipFile

FIXTURES = Path(__file__).resolve().parent / 'fixtures'


def replace_part(src, dst, part, data):
    with ZipFile(src) as original, ZipFile(dst, 'w', ZIP_DEFLATED) as result:
        for entry in original.namelist():
            result.writestr(entry, data if entry == part else original.read(entry))


def samples(root):
    doc = root / 'paragraphs.docx'
    paragraphs = ''.join(f'<w:p><w:r><w:t>段落 {i}</w:t></w:r><w:r><w:rPr><w:b/></w:rPr>'
                         '<w:t>Quarterly report</w:t></w:r></w:p>' for i in range(1200))
    replace_part(FIXTURES / 'sample.docx', doc, 'word/document.xml',
                 '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
                 f'<w:body>{paragraphs}</w:body></w:document>')
    book = root / 'cells.xlsx'
    rows = []
    for r in range(1, 801):
        cells = ''.join(f'<c r="{chr(65 + c)}{r}"><v>{r * 24 + c}</v></c>' for c in range(24))
        rows.append(f'<row r="{r}">{cells}</row>')
    replace_part(FIXTURES / 'sample.xlsx', book, 'xl/worksheets/sheet1.xml',
                 '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
                 f'<sheetData>{"".join(rows)}</sheetData></worksheet>')
    return [(doc, 'fresh'), (book, 'fresh'), (FIXTURES / 'sample.xls', 'fresh'), (book, 'cached')]


def render(exe, path, cache):
    start = perf_counter_ns()
    result = subprocess.run([exe, 'render', path, '--cache', cache], check=True, capture_output=True)
    ms = (perf_counter_ns() - start) / 1e6
    reply = json.loads(result.stdout)
    if not reply['ok']:
        raise RuntimeError(reply)
    return ms, reply


def equivalent(a, b):
    if a['meta'] != b['meta']:
        raise ValueError('renderer metadata differs')
    roots = [Path(reply['dir']) for reply in (a, b)]
    paths = [{p.relative_to(root) for p in root.rglob('*') if p.is_file()} for root in roots]
    if paths[0] != paths[1]:
        raise ValueError('cache file lists differ')
    for path in paths[0]:
        old, new = [(root / path).read_bytes() for root in roots]
        if old != new and (path.suffix != '.json' or json.loads(old) != json.loads(new)):
            raise ValueError(f'rendered output differs: {path}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('baseline', type=Path)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('--rounds', type=int, default=8)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error('--rounds must be positive')
    exes = [args.baseline.resolve(), args.candidate.resolve()]
    print('EXE bytes (baseline / candidate):', *(exe.stat().st_size for exe in exes))
    with TemporaryDirectory(prefix='office-bench-') as tmp:
        root = Path(tmp)
        for path, mode in samples(root):
            with TemporaryDirectory(dir=root) as scratch:
                caches = [Path(scratch) / str(i) for i in range(2)]
                warm = [render(exe, path, cache)[1] for exe, cache in zip(exes, caches)]
                equivalent(*warm)
                times = [[], []]
                for n in range(args.rounds):
                    # Alternate order; every fresh call gets an empty renderer cache. OS cache stays warm.
                    for i in ((0, 1) if n % 2 == 0 else (1, 0)):
                        cache = caches[i] if mode == 'cached' else caches[i] / f'run-{n}'
                        times[i].append(render(exes[i], path, cache)[0])
                old, new = map(median, times)
                print(f'{path.name} {mode}: {old:.1f} -> {new:.1f} ms ({(new / old - 1):+.1%})', flush=True)


if __name__ == '__main__':
    main()
