"""Windows only: measure a real isolated Tern window, without opening any user files.

Run once per plugin directory, with the same Tern build, sample.docx and --rounds.
The timer includes the window control protocol and visible-tree polling, not tern ctl
process startup. Working sets are sampled for the UI and daemon (no child processes).
"""
import argparse
import ctypes
from ctypes import wintypes
import json
import math
import os
from pathlib import Path
import re
import shutil
import socket
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
import threading
import time
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
LEGACY_TEXT = 'Ledger opening balance'


def fixtures(root, case):
    startup = root / 'startup.txt'
    startup.write_text('Tern benchmark ready', encoding='utf-8')
    doc = root / 'parts.docx'
    if case != 'legacy':
        paras = ''.join(f'<w:p><w:r><w:t>Ledger entry {i:04d}</w:t></w:r></w:p>' for i in range(4200)).encode()
        with ZipFile(ROOT / 'tests/fixtures/sample.docx') as src, ZipFile(doc, 'w') as dst:
            for entry in src.infolist():
                data = src.read(entry)
                if entry.filename == 'word/document.xml':
                    assert data.count(b'<w:body>') == 1
                    data = data.replace(b'<w:body>', b'<w:body>' + paras)
                dst.writestr(entry, data)
    legacy = root / 'legacy.doc'
    if case != 'navigation':
        legacy.write_text(f'<html><head><meta charset="utf-8"></head><body><p>{LEGACY_TEXT}</p>'
                          '<p>Settlement record</p></body></html>', encoding='utf-8')
    return startup, doc, legacy


class ObservationTimeout(TimeoutError):
    """Window kept responding, but never displayed the requested state."""


def until(get, matches, timeout=18, gap=.008):
    deadline = time.monotonic() + timeout
    while True:
        result = get()
        if matches(result):
            return result
        if time.monotonic() >= deadline:
            raise ObservationTimeout(f'condition not reached; last reply: {str(result)[:320]}')
        time.sleep(gap)


def stop(child):
    if child.poll() is None:
        child.terminate()
    child.wait(timeout=5)


class Window:
    def __init__(self, root, plugin, tern, startup):
        config = root / 'config'
        plugins = config / 'plugins'
        plugins.mkdir(parents=True)
        (plugins / 'tern-office.path').write_text(str(plugin), encoding='utf-8')
        pipe = '\\\\.\\pipe\\' + root.parent.name + '-' + root.name
        logs = root / 'logs'
        env = dict(os.environ, TERN_CONFIG_DIR=str(config), TERN_DAEMON_SOCKET=pipe,
                   STENCIL_LOG_DIR=str(logs))
        opts = dict(env=env, cwd=root, stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.daemon = subprocess.Popen([tern, 'daemon', '--socket', pipe], **opts)
        self.ui = None
        try:
            until(lambda: ctypes.windll.kernel32.WaitNamedPipeW(pipe, 50), bool, timeout=10)
            # --control 0 picks a free loopback port inside *this* process; obtain the
            # actual address from its private log rather than choosing a port by hand.
            self.ui = subprocess.Popen([tern, '--control', '0', '--open-file', startup], **opts)
            logfile = logs / 'tern.log'
            def endpoint():
                if self.ui.poll() is not None:
                    raise RuntimeError(f'isolated Tern exited: {self.ui.returncode}')
                log = logfile.read_text(encoding='utf-8', errors='replace') if logfile.exists() else ''
                return re.search(r'control endpoint listening endpoint=127\.0\.0\.1:(\d+)', log)
            self.port = int(until(endpoint, bool).group(1))
            until(lambda: self.command('stats'), lambda r: r['frames'] > 0)
            self.command('resize 1280 800')
            until(lambda: self.command('stats'), lambda r: r['viewport'][:2] == [1280, 800])
        except BaseException:
            self.close()
            raise

    def command(self, cmd):
        if self.ui.poll() is not None or self.daemon.poll() is not None:
            raise RuntimeError(f'isolated Tern stopped: window={self.ui.returncode} daemon={self.daemon.returncode}')
        # Same request as `tern ctl --control PORT ...`: one UTF-8 scenario command,
        # followed by EOF and one newline-delimited JSON reply (the server can
        # retain the socket after replying). No global or installed Tern endpoint.
        with socket.create_connection(('127.0.0.1', self.port), timeout=8) as s:
            s.sendall(cmd.encode('utf-8'))
            s.shutdown(socket.SHUT_WR)
            with s.makefile('rb') as reply:
                result = json.loads(reply.readline())
        if not result.get('ok'):
            raise RuntimeError(f'{cmd}: {result}')
        return result

    def tree(self, selector):
        return self.command('tree ' + selector)['nodes']

    def wait_text(self, selector, pattern, timeout=18):
        return until(lambda: self.tree(selector),
                     lambda nodes: any(pattern.search(n.get('text', '')) for n in nodes), timeout=timeout)

    def open(self, path):
        self.command('open-files ' + json.dumps(path.as_posix(), ensure_ascii=False))

    def close(self):
        if self.ui is not None:
            stop(self.ui)
        stop(self.daemon)


class Memory:
    class Counters(ctypes.Structure):
        _fields_ = [('cb', wintypes.DWORD), ('PageFaultCount', wintypes.DWORD)] + [
            (key, ctypes.c_size_t) for key in ('PeakWorkingSetSize', 'WorkingSetSize',
            'QuotaPeakPagedPoolUsage', 'QuotaPagedPoolUsage', 'QuotaPeakNonPagedPoolUsage',
            'QuotaNonPagedPoolUsage', 'PagefileUsage', 'PeakPagefileUsage')]

    def __init__(self, win):
        self.handles = [wintypes.HANDLE(int(p._handle)) for p in (win.ui, win.daemon)]
        self.peak = [0, 0, 0]
        self.count = 0
        self.done = threading.Event()
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.error = None

    def run(self):
        buf = self.Counters()
        try:
            while True:
                pair = []
                for h in self.handles:
                    if not ctypes.windll.psapi.GetProcessMemoryInfo(h, ctypes.byref(buf), ctypes.sizeof(buf)):
                        raise ctypes.WinError()
                    pair.append(buf.WorkingSetSize)
                self.peak = [max(a, b) for a, b in zip(self.peak, [*pair, sum(pair)])]
                self.count += 1
                if self.done.wait(.010):
                    return
        except Exception as e:
            self.error = e

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.done.set()
        self.thread.join(timeout=1)
        if self.error:
            raise self.error


def measure(action, observed):
    start = time.perf_counter_ns()
    action()
    result = observed()
    return (time.perf_counter_ns() - start) / 1e6, result


def report(label, raw):
    values = sorted(raw)
    print(f'{label}: n={len(values)} median={median(values):.1f} ms '
          f'p95={values[math.ceil(.95 * len(values)) - 1]:.1f} ms; '
          f'samples_ms={[round(v, 1) for v in raw]}', flush=True)


PART_A, PART_B = (re.compile(rf'^部分 {n} / (?:[2-9]|\d{{2,}})$') for n in (1, 2))


def open_doc(win, doc, label):
    ms, nodes = measure(lambda: win.open(doc), lambda: win.wait_text('.op-pos', PART_A))
    print(f'{label}: {ms:.1f} ms ({nodes[0]["text"]})', flush=True)


def benchmark(win, doc, rounds):
    def label(pattern): return win.wait_text('.op-pos', pattern)
    open_doc(win, doc, 'fresh-cache open (window already interactive)')
    # Let the initial surface finish painting. A label can be observed while
    # the UI still has layout/paint work queued for that document.
    time.sleep(.5)
    idle = []
    for _ in range(12):
        ms, _ = measure(lambda: None, lambda: label(PART_A))
        idle.append(ms)
    report('unchanged label query (protocol floor; not subtracted)', idle)
    outward, back = [], []
    with Memory(win) as mem:
        def hop(key, pattern):
            # Human-paced separations are outside the stopwatch, not added to
            # key-to-observation latency. Don't time the first population of B.
            time.sleep(.25)
            return measure(lambda: win.command('key ' + key), lambda: label(pattern))[0]
        first_b, first_a = hop('Right', PART_B), hop('Left', PART_A)
        print(f'first A -> B -> A legs: {first_b:.1f} / {first_a:.1f} ms', flush=True)
        for _ in range(rounds):
            outward.append(hop('Right', PART_B))
            back.append(hop('Left', PART_A))
    report('A -> B', outward)
    report('B -> A', back)
    print(f'working set sampled every 10 ms during navigation; {mem.count} samples; '
          'peak MiB [window, daemon, max simultaneous sum]:', [round(n / 2**20, 1) for n in mem.peak], flush=True)


def legacy_edit(win, legacy, rounds):
    ms, _ = measure(lambda: win.open(legacy), lambda: win.wait_text('.opd p.sf-act', re.compile(LEGACY_TEXT)))
    print(f'legacy HTML .doc fresh-cache open: {ms:.1f} ms', flush=True)
    field = '.op-edit-tools .sf-editor.focused'
    def editor(timeout=2):
        return until(lambda: win.tree(field), lambda nodes: any(
            n.get('role') == 'textbox' and n.get('text') == LEGACY_TEXT for n in nodes), timeout=timeout)
    def escape():
        win.command('key Escape')
        until(lambda: win.tree(field), lambda nodes: not nodes)

    try:
        ms, _ = measure(lambda: win.command('dblclick ".opd p.sf-act"'), editor)
    except ObservationTimeout:
        # Older renderers offered selection but not double-click on .doc.
        print('legacy .doc double-click: did not show a focused source-valued textbox in 2 s', flush=True)
    else:
        print(f'legacy .doc double-click -> focused source-valued textbox: {ms:.1f} ms', flush=True)
        escape()
    win.command('click ".opd p.sf-act"')
    win.wait_text('.op-word-selected', re.compile(LEGACY_TEXT))
    f2 = []
    for _ in range(rounds):
        time.sleep(.1)
        ms, _ = measure(lambda: win.command('key F2'), editor)
        f2.append(ms)
        escape()  # cancel; never type or save a change to the file
    report('selected legacy .doc: F2 -> focused source-valued textbox', f2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plugin', type=Path, default=ROOT)
    parser.add_argument('--tern', type=Path, default=shutil.which('tern.exe'))
    parser.add_argument('--rounds', type=int, default=20)
    parser.add_argument('--case', choices=('navigation', 'legacy', 'all'), default='all')
    args = parser.parse_args()
    if os.name != 'nt' or not args.tern or not args.tern.is_file() or args.rounds < 1:
        parser.error('requires Windows, --tern path/to/tern.exe and at least one round')
    with TemporaryDirectory(prefix='tnb-', ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        startup, doc, legacy = fixtures(root, args.case)
        plugin, tern = args.plugin.resolve(), args.tern.resolve()
        win = Window(root / 'before', plugin, tern, startup)
        try:
            if args.case != 'legacy':
                benchmark(win, doc, args.rounds)
            if args.case != 'navigation':
                legacy_edit(win, legacy, args.rounds)
        finally:
            win.close()
        if args.case == 'legacy':
            return
        # Keep the disk cache but not live panes, plugin tables, or Tern startup
        # time. The source path/mtime are identical to the first opening above.
        cache = Path('config/plugin-data/tern-office/cache')
        warm = root / 'warm' / cache
        warm.parent.mkdir(parents=True)
        (root / 'before' / cache).rename(warm)
        win = Window(root / 'warm', plugin, tern, startup)
        try:
            open_doc(win, doc, 'disk-cached reopen (new interactive window)')
        finally:
            win.close()


if __name__ == '__main__':
    main()
