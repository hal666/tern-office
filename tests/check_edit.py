"""Exercise the distributed renderer's editing protocol on disposable copies of our own XLSX."""
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
from zipfile import ZIP_STORED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / 'bin/windows/office-preview.exe'
SAMPLE = ROOT / 'tests/fixtures/sample.xlsx'
NS = {'x': 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
SHEET = 'xl/worksheets/sheet1.xml'
BOOK = 'xl/workbook.xml'


def command(verb, path, *args, payload=None, success=True):
    result = subprocess.run([EXE, verb, path, *args], input=json.dumps(payload, ensure_ascii=False) if payload is not None else None,
                            capture_output=True, encoding='utf-8', timeout=20)
    answer = json.loads(result.stdout)
    assert answer['ok'] is success and (result.returncode == 0) is success, (verb, answer, result.stderr)
    return answer


def members(path):
    with ZipFile(path) as archive:
        assert archive.testzip() is None
        return {name: archive.read(name) for name in archive.namelist()}


def pack(path, entries):
    with ZipFile(path, 'w', ZIP_STORED) as out:
        for name, data in entries.items():
            out.writestr(name, data)


def main():
    with TemporaryDirectory(prefix='tern-edit-test-') as tmp:
        root = Path(tmp)
        path = root / '原 工作簿.xlsx'
        dest = root / '副本.xlsx'
        cache = root / 'cache'
        original = SAMPLE.read_bytes()
        shutil.copy2(SAMPLE, path)
        def revision():
            return command('render', path, '--cache', cache)['meta']['revision']
        token = revision()
        def change(row, col, text):
            return dict(sheet='数据', row=row, col=col, text=text)
        def save(changes, output=None, success=True):
            args = dict(revision=token, changes=changes)
            if output is not None:
                args['destination'] = str(output)
            return command('save', path, payload=args, success=success)
        def cell(row, col):
            return command('inspect', path, payload=dict(revision=token, sheet='数据', row=row, col=col))['text']
        assert cell(2, 2) == '项目 1' and cell(2, 5) == '6'
        save([change(2, 2, '00123'), change(2, 5, '27.5'), change(3, 2, 'A&B <登记>'), change(4, 2, '')], dest)
        assert path.read_bytes() == original
        before, after = members(path), members(dest)
        assert before.keys() == after.keys()
        assert all(before[k] == after[k] for k in before if k not in {SHEET, BOOK, 'xl/sharedStrings.xml'})
        tree = ET.fromstring(after[SHEET])
        get = lambda addr: tree.find(f'.//x:c[@r="{addr}"]', NS)
        for addr, text in [('B2', '00123'), ('B3', 'A&B <登记>')]:
            c = get(addr)
            assert c is not None and c.get('t') in ('s', 'inlineStr') and c.find('x:f', NS) is None
            if c.get('t') == 's':
                sst = ET.fromstring(after['xl/sharedStrings.xml'])
                c = sst.findall('x:si', NS)[int(c.find('x:v', NS).text)]
            assert ''.join(t.text or '' for t in c.findall('.//x:t', NS)) == text
        assert get('E2').find('x:v', NS).text == '27.5'
        cleared = get('B4')
        assert cleared is not None and cleared.get('s') == ET.fromstring(before[SHEET]).find('.//x:c[@r="B4"]', NS).get('s')
        assert not any(e.text for e in cleared.iter() if e.tag in {f'{{{NS["x"]}}}v', f'{{{NS["x"]}}}t'})
        save([change(3, 2, '=1+2')], success=False)
        assert path.read_bytes() == original
        copy_bytes = dest.read_bytes()
        save([change(2, 2, '不可覆盖')], dest, success=False)
        assert dest.read_bytes() == copy_bytes
        save([change(2, 2, '更新 & <已核对>')])
        token = revision()
        assert cell(2, 2) == '更新 & <已核对>'
        # External application writes different same-size data and restores the original mtime.
        entries = members(path)
        pack(path, entries)
        token = revision()
        stat = path.stat()
        assert b'<v>6</v>' in entries[SHEET]
        entries[SHEET] = entries[SHEET].replace(b'<v>6</v>', b'<v>9</v>', 1)
        pack(path, entries)
        assert path.stat().st_size == stat.st_size
        os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns))
        externally_changed = path.read_bytes()
        save([change(2, 2, '过期写入')], success=False)
        assert path.read_bytes() == externally_changed and revision() != token
        print('ok  XLSX raw values, Save As, original untouched, text/numeric types, clear style, unchanged parts, no clobber, in-place save, stale revision')


if __name__ == '__main__':
    main()
