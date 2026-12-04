"""Test the same Word paragraph IDs that Tern opens, with a disposable Office fixture."""
import json
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET

from check_edit import ROOT, command, members, pack
from check_output import visible_text

W = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
DOC = 'word/document.xml'


def walk(node):
    yield node
    for child in node.get('c', []):
        yield from walk(child)


def surface(path, cache):
    result = command('render', path, '--cache', cache)
    meta = result['meta']
    by_text = {}
    seen = set()
    for part in meta['parts']:
        tree = json.loads((Path(result['dir']) / (part['file'] + '.json')).read_text(encoding='utf8'))['node']
        for node in walk(tree):
            props = node.get('p', {})
            if props.get('actions', {}).get('dblclick') == 'word-edit':
                assert props['actions']['click'] == 'word-select' and props['key'].startswith('wp')
                addr = int(props['key'][2:])
                assert addr not in seen, 'duplicate editable paragraph anchor'
                seen.add(addr)
                by_text[visible_text(node)] = addr
    return meta, by_text


def main():
    with TemporaryDirectory(prefix='tern-word-edit-') as tmp:
        root = Path(tmp)
        cache = root / 'cache'
        path = root / '原 文档.docx'
        dest = root / '文档 副本.docx'
        shutil.copyfile(ROOT / 'tests/fixtures/sample.docx', path)
        original = path.read_bytes()
        meta, nodes = surface(path, cache)
        rev = meta['revision']
        assert not any(s in nodes for s in ('Office 预览 · 页眉', '页脚文字'))
        rich = next(s for s in nodes if '普通文字，粗体' in s)
        center = next(s for s in nodes if '居中的段落' in s)
        heading = '1. 文字样式'
        table = '设备 A'
        def inspect(paragraph):
            return command('inspect-word', path, payload=dict(revision=rev, paragraph=paragraph))['text']
        def save(changes, destination=None, success=True):
            req = dict(revision=rev, changes=[dict(paragraph=p, text=t) for p,t in changes])
            if destination is not None:
                req['destination'] = str(destination)
            return command('save-word', path, payload=req, success=success)
        assert inspect(nodes[table]) == table and inspect(nodes[heading]) == heading
        raw = inspect(nodes[rich]); assert '粗体' in raw and '斜体' in raw
        new_center = ' 保留空格 & <核对> 🧾\n第二行\t结束 '
        edits = [(nodes[center],new_center), (nodes[rich],raw.replace('普通文字', '正文说明')), (nodes[table], '设备 B-12'), (nodes[heading],'交付核对')]
        save(edits, dest)
        assert path.read_bytes() == original
        before, after = members(path), members(dest)
        assert before.keys() == after.keys() and all(after[k] == v for k,v in before.items() if k != DOC)
        assert after[DOC] != before[DOC]
        tree = ET.fromstring(after[DOC]); texts = lambda p: ''.join(t.text or '' for t in p.iter(W+'t'))
        edited = next(p for p in tree.iter(W+'p') if '保留空格' in texts(p))
        assert texts(edited).startswith(' ') and texts(edited).endswith(' ') and edited.find('.//'+W+'br') is not None and edited.find('.//'+W+'tab') is not None
        assert edited.find(W+'pPr/'+W+'jc').get(W+'val') == 'center'
        styled = next(p for p in tree.iter(W+'p') if '正文说明，粗体' in texts(p))
        assert any('粗体' in texts(r) and r.find(W+'rPr/'+W+'b') is not None for r in styled.findall(W+'r'))
        assert any('斜体' in texts(r) and r.find(W+'rPr/'+W+'i') is not None for r in styled.findall(W+'r'))
        assert any('设备 B-12' == texts(p) for tc in tree.iter(W+'tc') for p in tc.findall(W+'p'))
        save(edits, dest, success=False)
        assert members(dest) == after
        save(edits, root/'wrong.xlsx', success=False)
        assert not (root/'wrong.xlsx').exists()
        save([(nodes[heading], '不应写入'), (1, '无效段落')], success=False)
        assert path.read_bytes() == original
        save(edits)
        assert members(path) == after
        save([(nodes[heading], '过期修改')], success=False)
        assert members(path) == after
        # Same file length and timestamp, different main part bytes: cached offsets must not be reused.
        pack(path, before); rev = surface(path, cache)[0]['revision']; stat = path.stat()
        altered = dict(before); altered[DOC] = altered[DOC].replace(table.encode(), '设备 Q'.encode(), 1)
        assert altered[DOC] != before[DOC]; pack(path, altered); assert path.stat().st_size == stat.st_size
        os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns))
        external = path.read_bytes(); save([(nodes[table], '过期')], success=False)
        assert path.read_bytes() == external
        # The body still previews when Word restricts editing; neither UI anchors nor a direct CLI may bypass it.
        settings = 'word/settings.xml'; end = b'</w:settings>'
        assert end in before[settings]
        guarded = dict(before); guarded[settings] = before[settings].replace(end,b'<w:documentProtection w:edit="readOnly" w:enforcement="1"/>'+end)
        pack(path, guarded); protected = path.read_bytes(); meta, protected_nodes = surface(path, cache)
        assert meta['kind'] == 'docx' and meta['readonlyReason'] and 'revision' not in meta and not protected_nodes
        assert path.read_bytes() == protected
        print('ok  DOCX body, heading, table cells, Unicode, soft breaks/tabs, run styling, untouched parts, Save As/no clobber, atomic rejection, stale writes, protected preview')


if __name__ == '__main__':
    main()
