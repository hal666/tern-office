"""Exercise the distributed native renderer with inert, disposable legacy files. No Office needed."""
import hashlib
import socket
from pathlib import Path
import shutil
import struct
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from check_edit import command, members, pack, ROOT


def compound(streams):
    """A CFB v3 fixture with two regular 4 KiB streams (no mini-stream needed)."""
    free, end, fat = 0xffffffff, 0xfffffffe, 0xfffffffd
    header = bytearray(512)
    header[:8] = bytes.fromhex('d0cf11e0a1b11ae1')
    struct.pack_into('<HHHHH', header, 24, 0x3e, 3, 0xfffe, 9, 6)
    struct.pack_into('<9I', header, 40, 0, 1, 0, 0, 4096, end, 0, end, 0)
    struct.pack_into('<109I', header, 76, 1, *[free]*108)
    directory, allocation = bytearray(512), [free]*128
    allocation[:2] = [end, fat]
    def entry(i, name, typ, color, left, child, first, length):
        pos = 128*i
        name = (name+'\0').encode('utf-16-le')
        directory[pos:pos+len(name)] = name
        struct.pack_into('<HBBIII', directory, pos+64, len(name), typ, color, left, free, child)
        struct.pack_into('<IQ', directory, pos+116, first, length)
    entry(0, 'Root Entry', 5, 1, free, 1, end, 0)
    buf = bytearray()
    for i, (name, data) in enumerate(streams):
        first = 2+i*8
        entry(i+1, name, 2, int(i==0), 2 if i==0 else free, free, first, 4096)
        allocation[first:first+8] = list(range(first+1, first+8)) + [end]
        buf.extend(data.ljust(4096, b'\0'))
    return header + directory + struct.pack('<128I', *allocation) + buf


def binary_doc():
    story = '港湾账本\r参考：\x13INCLUDETEXT ignored.example\x14旧值\x15\r'
    units = story.encode('utf-16-le')
    word = bytearray(4096)
    struct.pack_into('<HH', word, 0, 0xa5ec, 0xc1)
    struct.pack_into('<H', word, 10, 4)
    struct.pack_into('<H', word, 32, 14)
    struct.pack_into('<H', word, 62, 22)
    struct.pack_into('<I', word, 76, len(units)//2)
    struct.pack_into('<H', word, 152, 93)
    struct.pack_into('<II', word, 418, 0, 21)
    word[2048:2048+len(units)] = units
    clx = struct.pack('<BIIIHIH', 2, 16, 0, len(units)//2, 0, 2048, 0)
    return compound([('WordDocument', word), ('0Table', clx)])


def part_text(answer):
    part = answer['meta']['parts'][0]['file']
    return (Path(answer['dir'])/(part+'.json')).read_text(encoding='utf-8')


def main():
    with TemporaryDirectory(prefix='tern-legacy-') as d:
        d = Path(d)
        cache = d/'cache'
        def render(path): return command('render', path, '--cache', cache)
        def para(path, token, index=0): return command('inspect-word', path, payload=dict(revision=token, paragraph=index))['text']
        def word_edit(path, token, changed, dest=None, success=True):
            p = dict(revision=token, changes=[dict(paragraph=0, text=changed)])
            if dest is not None: p['destination'] = str(dest)
            return command('save-word', path, payload=p, success=success)
        html = d/'港.doc'
        original = '<html><head><meta charset="gbk"></head><body><table><tr><td><b>潮汐 &amp; 港湾</b></td></tr></table></body></html>'.encode('gbk')
        html.write_bytes(original)
        ans = render(html); meta = ans['meta']; tok = meta['revision']
        assert not meta['saveAsOnly'] and meta['saveAsExtension']=='docx'
        assert para(html,tok)=='潮汐 & 港湾' and '"dblclick":"word-edit"' in part_text(ans)
        changed = '潮汐 <新> & 表'
        word_edit(html,tok,changed)
        assert html.read_bytes() == original.replace('潮汐 &amp; 港湾'.encode('gbk'), '潮汐 &lt;新&gt; &amp; 表'.encode('gbk'))
        word_edit(html,tok,'旧版本',success=False)
        tok = render(html)['meta']['revision']; assert para(html,tok)==changed
        dest = d/'导出.docx'
        word_edit(html,tok,'导出段落',dest)
        with ZipFile(dest) as z:
            doc = ET.fromstring(z.read('word/document.xml'))
            assert doc.find('.//{*}tc/{*}p/{*}r/{*}t').text=='导出段落'
        active = d/'外部内容.doc'
        probe = socket.socket(); probe.bind(('127.0.0.1',0)); probe.listen(); probe.setblocking(False)
        resource = 'http://127.0.0.1:'+str(probe.getsockname()[1])+'/never-fetch'
        active.write_text(f'<html><head><link rel="stylesheet" href="{resource}"><style>body {{background:url({resource})}}</style></head><body><script>if (x < y) {{variable=123}}</script><p>仅正文</p><img src="{resource}"><object data="file:///missing">ignored-object</object></body></html>',encoding='utf-8')
        saved = dest.read_bytes(); command('modernize',html,dest,success=False); assert dest.read_bytes()==saved
        untouched=active.read_bytes(); answer=render(active); assert answer['meta']['saveAsOnly']; tok=answer['meta']['revision']
        assert para(active,tok)=='仅正文' and all(x not in part_text(answer) for x in ['variable','background:url','never-fetch','ignored-object'])
        word_edit(active,tok,'x',success=False); assert active.read_bytes()==untouched
        out=d/'清洁副本.docx'; command('modernize',active,out)
        with ZipFile(out) as z:
            assert set(z.namelist())=={'word/document.xml','[Content_Types].xml','_rels/.rels'} and '仅正文' in z.read('word/document.xml').decode()
        try:
            probe.accept()
        except BlockingIOError:
            pass
        else:
            raise AssertionError('legacy HTML tried to fetch a resource')
        finally:
            probe.close()
        formatted=d/'带格式.doc'; formatted.write_text('<html><body><p>名<b>称</b>：<i>港湾</i></p></body></html>',encoding='utf-8')
        t=render(formatted)['meta']['revision']; assert para(formatted,t)=='名称：港湾'
        word_edit(formatted,t,'名称：新港湾')
        assert formatted.read_text(encoding='utf-8')=='<html><body><p>名<b>称</b>：新<i>港湾</i></p></body></html>'
        word_edit(formatted,render(formatted)['meta']['revision'],'')
        t=render(formatted)['meta']['revision']; assert para(formatted,t)==''
        word_edit(formatted,t,'重填'); assert para(formatted,render(formatted)['meta']['revision'])=='重填'
        # Original WPS-generated Chinese Word 97 streams; personal metadata omitted.
        wps=ROOT/'tests/fixtures/legacy-wps.doc'; m=render(wps)['meta']; assert para(wps,m['revision'])=='港湾账本'
        wps_copy=d/'WPS 转换.docx'; command('modernize',wps,wps_copy)
        with ZipFile(wps_copy) as z: assert ET.fromstring(z.read('word/document.xml')).find('.//{*}t').text=='港湾账本'
        # The full editor cannot replace a changed original, or import active source bytes.
        copybytes=wps_copy.read_bytes()
        conflict=command('replace-office',wps_copy,dest,'0'*64,success=False)
        assert conflict['code']=='SOURCE_CHANGED' and wps_copy.read_bytes()==copybytes
        unsafe=d/'外部模板.docx'; entries=members(dest)
        entries['word/_rels/document.xml.rels']=b'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate" Target="https://invalid.example/template" TargetMode="External"/></Relationships>'
        pack(unsafe,entries)
        rejected=command('replace-office',wps_copy,unsafe,hashlib.sha256(copybytes).hexdigest(),success=False)
        assert rejected['code']=='SAVE_FAILED' and wps_copy.read_bytes()==copybytes
        command('replace-office',wps_copy,dest,hashlib.sha256(copybytes).hexdigest())
        assert wps_copy.read_bytes()==dest.read_bytes()
        old = d/'Word 97.doc'; old.write_bytes(binary_doc()); ans=render(old); tok=ans['meta']['revision']; assert ans['meta']['saveAsOnly']
        assert para(old,tok)=='港湾账本' and para(old,tok,1)=='参考：旧值' and 'INCLUDETEXT' not in part_text(ans)
        word_edit(old,tok,'新账本',d/'Word 97 导出.docx'); word_edit(old,tok,'x',success=False); assert old.read_bytes()==binary_doc()
        print('ok  legacy Word: inert HTML/BIFF-era Word text, safe GBK same-format edit, selective export, stale/no-clobber')

        book = d/'潮汐.xls'; shutil.copy2(ROOT/'tests/fixtures/sample.xls',book)
        def inspect(tok,row,col): return command('inspect',book,payload=dict(revision=tok,sheet='潮汐记录',row=row,col=col))['text']
        def edit(tok,pairs,dest=None,success=True):
            p=dict(revision=tok,changes=[dict(sheet='潮汐记录',row=r,col=c,text=t) for r,c,t in pairs]);
            if dest is not None: p['destination']=str(dest)
            return command('save',book,payload=p,success=success)
        orig=book.read_bytes(); ans=render(book); tok=ans['meta']['revision']; assert not ans['meta']['saveAsOnly'] and ans['meta']['saveAsExtension']=='xlsx'
        assert inspect(tok,3,2)=='海岬观测站' and inspect(tok,4,3)=='17.25'
        copy=d/'值副本.xlsx'; edit(tok,[(3,2,'00123'),(4,3,'8')],copy)
        assert book.read_bytes()==orig
        with ZipFile(copy) as z:
            sheet=ET.fromstring(z.read('xl/worksheets/sheet1.xml')); assert sheet.find('.//{*}c[@r="B3"]/{*}is/{*}t').text=='00123'
            assert sheet.find('.//{*}c[@r="C4"]/{*}v').text=='8' and sheet.find('.//{*}mergeCell').get('ref')=='B6:C7'
        copytok=render(copy)['meta']['revision']; assert command('inspect',copy,payload=dict(revision=copytok,sheet='潮汐记录',row=3,col=2))['text']=='00123'
        edit(tok,[(6,2,'x')],success=False); edit(tok,[(3,2,'=1')],success=False); assert book.read_bytes()==orig
        edit(tok,[(3,2,'北岸长期观测站'),(4,3,'-4.75')]); updated=book.read_bytes(); assert updated.startswith(orig[:8])
        edit(tok,[(3,2,'stale')],success=False); assert book.read_bytes()==updated
        tok=render(book)['meta']['revision']; assert inspect(tok,3,2)=='北岸长期观测站' and inspect(tok,4,3)=='-4.75'
        command('modernize', book, d/'现代工作簿.xlsx'); command('modernize',book,d/'wrong.docx',success=False)
        # A defined but unsupported supplementary record disables the byte-preserving writer.
        # Keep all genuine cells/sheet offsets intact: change only a workbook print-setting ID.
        needle=bytes.fromhex('9c0002000e00'); assert needle in updated
        book.write_bytes(updated.replace(needle,bytes.fromhex('130802000e00'),1)); unhandled=book.read_bytes(); m=render(book)['meta']; assert m['saveAsOnly']
        edit(m['revision'],[(3,2,'安全副本')],success=False); edit(m['revision'],[(3,2,'安全副本')],d/'安全副本.xlsx'); assert book.read_bytes()==unhandled
        print('ok  BIFF: string growth and numeric edit, same-format reopen, cached values/merges, copy-only and exclusive modern export')

if __name__=='__main__': main()
