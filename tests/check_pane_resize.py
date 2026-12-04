"""Windows: drag real Tern sheet header edges in an isolated, disposable preview pane."""
import argparse
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from bench_pane_navigation import ROOT, Window, until


def node(key):
    return f".xg > [data-id$='.{key}']"


def rect(win, key):
    return win.tree(node(key))[0]['rect']


def drag(win, axis, delta, zoom):
    # The selected cell is A1; resize B or row 2 without selecting either header.
    col = axis == 'col'
    key, neighbor = ('h2', '2:3') if col else ('r2', '3:2')
    pos, size = (0, 2) if col else (1, 3)
    before, cell, adjacent = (rect(win, k) for k in (key, '2:2', neighbor))
    x, y, width, height = before
    px, py = (x + width - 1, y + height / 2) if col else (x + width / 2, y + height - 1)
    grip = node(key) + ' .sf-split-handle'
    old = win.tree(grip)[0]['rect']
    assert 'sf-split-handle' in win.command(f'pick {px} {py}')['path'], (axis, before, old)
    win.command(f'down {px} {py}')
    end = f'{px + (delta if col else 0)} {py + (0 if col else delta)}'
    win.command('move ' + end)
    guide = win.tree(grip + '.held')[0]['rect']
    assert abs(guide[pos] - old[pos] - delta) <= 1, (zoom, axis, old, guide)
    assert 'sf-split-handle' in win.command('pick ' + end)['path'], (zoom, axis, end, guide)
    assert not win.tree(grip + '.held .sf-split-tip')  # no pane percentages on the workbook
    if zoom == 125 and col:
        # A captured ruler extends beyond the workbook, but must not create a
        # spurious horizontal scroll range or move the target out from under us.
        win.command('wheel 900 0')
        win.command('wait 100')
    assert rect(win, '2:2') == cell
    win.command('up ' + end)
    after = until(lambda: rect(win, key), lambda a: a[size] != before[size], timeout=3)
    endcell, endadj = rect(win, '2:2'), rect(win, neighbor)
    assert after[size] == before[size] + delta, (zoom, axis, before, after, delta)
    assert endcell[size] == cell[size] + delta and endcell[pos] == cell[pos], (cell, endcell)
    assert endadj[pos] == adjacent[pos] + delta and endadj[size] == adjacent[size], (adjacent, endadj)
    assert win.tree(node('1:1') + '.sel'), 'resize must not select the dragged header'
    print(f'{zoom}% {key} {delta:+}px: header {before} -> {after}; '
          f'B2 {cell} -> {endcell}; neighbor {adjacent} -> {endadj}')


def run(win, sample):
    win.open(sample)
    until(lambda: win.tree(node('h2') + ' .sf-split-handle'), bool)
    win.command('click ' + node('1:1'))
    until(lambda: win.tree(node('1:1') + '.sel'), bool)
    # A sub-step column drag should leave both cell geometry and selection alone.
    before = rect(win, '2:2')
    x, y, w, h = rect(win, 'h2')
    x, y = x + w - 1, y + h / 2
    win.command(f'down {x} {y}'); win.command(f'move {x + 1} {y}'); win.command(f'up {x + 1} {y}')
    assert rect(win, '2:2') == before and win.tree(node('1:1') + '.sel')
    drag(win, 'col', 40, 100)
    drag(win, 'col', -24, 100)
    drag(win, 'row', 24, 100)
    drag(win, 'row', -12, 100)
    # 125% is one of the actual dock's stops. Work from its readout rather than
    # assuming how many steps separate it from the current zoom.
    while (label := win.tree('.op-zoom')[0]['text']) != '125%':
        assert int(label[:-1]) < 125, label
        win.command("click .op-segment > button[title^='放大']")
        until(lambda: win.tree('.op-zoom')[0]['text'], lambda text: text != label, timeout=3)
    drag(win, 'col', 40, 125)
    drag(win, 'row', -10, 125)
    for key in ('h2', 'r2'):
        r = rect(win, key)
        x, y = r[0] + r[2] / 2, r[1] + r[3] / 2
        assert 'sf-split-handle' not in win.command(f'pick {x} {y}')['path']
        win.command(f'click {x} {y}')
        until(lambda: win.tree(node(key) + '.hh'), bool, timeout=3)
        assert not win.tree(node('1:1') + '.sel')
    # Scrolling over a cell should move the body while the column header sticks.
    start = rect(win, '20:2')
    win.command(f'move {start[0] + 8} {start[1] + 8}')
    win.command('wheel 0 200')
    scrolled = until(lambda: rect(win, '20:2'), lambda a: a[1] < start[1], timeout=3)
    assert abs(rect(win, 'h2')[1] - win.tree('.opv')[0]['rect'][1]) <= 1
    print('clicks selected B and row 2; vertical wheel:', start, '->', scrolled)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plugin', type=Path, default=ROOT)
    parser.add_argument('--tern', type=Path, default=shutil.which('tern.exe'))
    args = parser.parse_args()
    if not args.tern or not Path(args.tern).is_file():
        parser.error('requires Windows and tern.exe')
    source = ROOT / 'tests/fixtures/sample.xlsx'
    with TemporaryDirectory(prefix='tn-resize-', ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        sample = root / 'sample.xlsx'
        shutil.copy2(source, sample)
        initial_stat = sample.stat()
        startup = root / 'startup.txt'
        startup.touch()
        win = Window(root / 'window', args.plugin.resolve(), Path(args.tern).resolve(), startup)
        try:
            run(win, sample)
        finally:
            win.close()
        assert sample.read_bytes() == source.read_bytes() and sample.stat().st_mtime_ns == initial_stat.st_mtime_ns


if __name__ == '__main__':
    main()
