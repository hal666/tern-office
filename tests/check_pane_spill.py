"""Windows: overflow text may paint into B2, but only B2 may be selected or written there."""
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from bench_pane_navigation import ROOT, Window, until
from check_edit import NS, SAMPLE, SHEET, command, members, pack
from check_pane_resize import node, rect


TEXT = 'Ledger opening balance for April'


def fixture(path):
    entries = members(SAMPLE)
    entries[SHEET] = f'''<worksheet xmlns="{NS['x']}"><sheetData>
<row r="1"><c r="A1"><v>1</v></c><c r="D1"><v>4</v></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>{TEXT}</t></is></c><c r="D2"><v>4</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>Merged</t></is></c></row>
</sheetData><mergeCells count="1"><mergeCell ref="A3:B3"/></mergeCells></worksheet>'''.encode()
    pack(path, entries)


def point(win, col, row):
    # Real coordinates, not an action sent to a node id: an overlapping glyph mustn't steal the hit.
    x, _, _, _ = rect(win, f'h{col}')
    _, y, _, h = rect(win, f'r{row}')
    return f'{x + 10} {y + h / 2}'


def select(win, col, row, address):
    win.command('click ' + point(win, col, row))
    until(lambda: win.tree('.op-cell'), lambda ns: ns and ns[0].get('text', '').strip().split(' ')[:1] == [address])


def resize_a(win, delta):
    x, y, w, h = rect(win, 'h1')
    x, y = x + w - 1, y + h / 2
    win.command(f'down {x} {y}'); win.command(f'move {x + delta} {y}'); win.command(f'up {x + delta} {y}')
    until(lambda: rect(win, 'h1')[2], lambda width: width == w + delta)


def button(win, action):
    selector = f".op-edit-tools button[data-id$='.{action}']:not(.off)"
    until(lambda: win.tree(selector), bool)
    win.command('click ' + selector)


def run(win, source):
    win.open(source)
    until(lambda: win.tree(node('h1') + ' .sf-split-handle'), bool)
    select(win, 2, 3, 'A3')  # A true merge still resolves to its top-left anchor.
    select(win, 2, 2, 'B2')  # A2 initially paints into B2, which is blank in the workbook.
    win.command('key Right'); until(lambda: win.tree(node('2:3') + '.sel'), bool)
    resize_a(win, 256)
    select(win, 2, 2, 'B2')
    win.command('dblclick ' + point(win, 2, 2))
    until(lambda: win.tree(".op-edit-tools button[data-id$='.apply']"), bool)
    win.command('type 731'); button(win, 'apply')
    until(lambda: win.tree(node('2:2') + ' .op-dirty-value'), lambda ns: ns and ns[0]['text'] == '731')
    resize_a(win, -256)
    button(win, 'undo'); until(lambda: win.tree(node('2:2') + ' .op-dirty-value'), lambda ns: not ns)
    select(win, 2, 2, 'B2'); button(win, 'redo'); button(win, 'save-file')
    # Wait for the successful save AND reload, not just the click leaving the control endpoint.
    until(lambda: win.tree(node('2:2')), lambda ns: ns and ns[0].get('text') == '731' and not win.tree('.op-dirty-value'))
    with ZipFile(source) as z:
        xml = ET.fromstring(z.read(SHEET))
    assert xml.find(".//x:c[@r='A2']/x:is/x:t", NS).text == TEXT
    assert xml.find(".//x:c[@r='B2']/x:v", NS).text == '731'
    assert xml.find(".//x:c[@r='C2']", NS) is None
    assert xml.find(".//x:mergeCell[@ref='A3:B3']", NS) is not None
    # The optional dimension is absent: infer the used range, never create a row/column outside it.
    meta = command('render', source, '--cache', source.parent / 'check-cache')['meta']
    for row, col in [(2, 5), (4, 2)]:
        error = command('inspect', source, payload=dict(revision=meta['revision'],
                        sheet=meta['sheets'][0]['name'], row=row, col=col), success=False)
        assert '不能新增行或列' in error['error']


if __name__ == '__main__':
    with TemporaryDirectory(prefix='tn-spill-', ignore_cleanup_errors=True) as tmp:
        root = Path(tmp); startup = root / 'start.txt'; startup.touch()
        source = root / 'spill.xlsx'; fixture(source)
        win = Window(root / 'window', ROOT, Path(shutil.which('tern.exe')), startup)
        try:
            run(win, source)
        finally:
            win.close()
    print('ok: actual B2 hit, keyboard navigation, widen/edit/narrow, undo/redo and saved B2; A2 and true merge preserved')
