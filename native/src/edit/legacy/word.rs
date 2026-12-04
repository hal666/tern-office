use super::{ioerr, opc, Res, BIG, INVALID, WORD_COPY};
use crate::{node::Node,out::Out};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, GBK};
use serde_json::{json, Value};
use std::{borrow::Cow, collections::HashMap, fs::File, io::{Read, Seek, SeekFrom, Write}, ops::Range};

pub(super) type Cell = (usize,usize,usize);
pub(super) struct Para { pub text:String, pub cell:Option<Cell>, spans:Vec<Range<usize>> }
struct Html { source:String, encoding:&'static Encoding, bom:usize, safe:bool }
pub(super) struct Doc { pub paras:Vec<Para>, html:Option<Html> }
const OLE: &[u8]=b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";
const LIMIT: usize=32*1024*1024;

// None denotes an OLE file, with the handle rewound for the binary reader.
fn html_bytes(mut f:&File)->Res<Option<Vec<u8>>> {
    f.seek(SeekFrom::Start(0)).map_err(ioerr)?;
    let mut magic=[0;8]; let n=f.read(&mut magic).map_err(ioerr)?;
    f.seek(SeekFrom::Start(0)).map_err(ioerr)?;
    if &magic[..n]==OLE {return Ok(None);}
    if f.metadata().map_err(ioerr)?.len()>LIMIT as u64 {return Err(BIG.into());}
    let mut bytes=Vec::new(); f.read_to_end(&mut bytes).map_err(ioerr)?;
    Ok(Some(bytes))
}
fn decode_html(bytes:&[u8])->Res<(Cow<'_,str>, &'static Encoding, usize)> {
    let (enc,bom)=Encoding::for_bom(bytes).unwrap_or_else(||{
        let prefix=String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
        let label=prefix.split_once("charset=").and_then(|(_,s)|s.trim_start_matches(['\'', '"']).split(|c:char|!c.is_ascii_alphanumeric() && c!='-' && c!='_').next()).and_then(|s|Encoding::for_label(s.as_bytes()));
        (label.unwrap_or_else(||if std::str::from_utf8(bytes).is_ok(){UTF_8}else{GBK}),0)
    });
    let source=enc.decode_without_bom_handling_and_without_replacement(&bytes[bom..]).ok_or("无法无损解码此 .doc 文件")?;
    let pre=source.trim_start();
    if !pre.starts_with('<') {return Err("不是支持的 Word 97–2003 或 HTML 格式 .doc 文档".into());}
    Ok((source,enc,bom))
}
pub(super) fn load(f:&File)->Res<Doc> {
    let Some(bytes)=html_bytes(f)? else {return binary(f);};
    let (source,enc,bom)=decode_html(&bytes)?;
    let (paras,safe)=html(&source,None)?;
    // Some legacy encodings have multiple byte representations for the same character.
    // Prove the retained source round-trips, or offer only modern Save As.
    let safe=safe && (enc==UTF_8 || enc==UTF_16BE || enc==UTF_16LE || {let (b,_,err)=enc.encode(&source); !err && &*b==&bytes[bom..]});
    Ok(Doc {paras,html:Some(Html {source:source.into_owned(),encoding:enc,bom,safe})})
}
pub(super) fn inspect(f:&File,index:usize)->Res<String> {
    let para=if let Some(bytes)=html_bytes(f)? {
        let (source,_,_)=decode_html(&bytes)?;
        html(&source,Some(index))?.0.pop()
    } else {
        binary(f)?.paras.into_iter().nth(index)
    };
    para.map(|p|p.text).ok_or_else(||INVALID.into())
}

fn visible(raw:&str)->Cow<'_,str> {
    if !raw.contains('&') {return Cow::Borrowed(raw);}
    let mut out=String::with_capacity(raw.len()); let mut rest=raw;
    while let Some((prefix,tail))=rest.split_once('&') {
        out.push_str(prefix);
        if let Some(i)=tail.bytes().take(20).position(|b|b==b';') {
            let (entity,suffix)=(&tail[..i],&tail[i+1..]);
            let ch=match entity {"lt"=>Some('<'),"gt"=>Some('>'),"amp"=>Some('&'),"quot"=>Some('"'),"apos"=>Some('\''),"nbsp"=>Some('\u{a0}'),"copy"=>Some('©'),"reg"=>Some('®'),"ndash"=>Some('–'),"mdash"=>Some('—'),"hellip"=>Some('…'),_=>entity.strip_prefix("#x").or_else(||entity.strip_prefix("#X")).and_then(|s|u32::from_str_radix(s,16).ok()).or_else(||entity.strip_prefix('#').and_then(|s|s.parse().ok())).and_then(char::from_u32)};
            if let Some(c)=ch.filter(|&c| c>=' ' || matches!(c,'\n'|'\r'|'\t')) {out.push(c);rest=suffix;continue;}
        }
        out.push('&');rest=tail;
    }
    out.push_str(rest);Cow::Owned(out)
}
fn tag_end(s:&str)->Option<usize> {
    let mut q=0; for (i,b) in s.bytes().enumerate(){if q!=0 {if q==b {q=0;}}else if matches!(b,b'\''|b'"'){q=b;}else if b==b'>' {return Some(i);}} None
}
// This is deliberately not an HTML renderer. Accept safe text ranges and table coordinates;
// no input tag, attribute, CSS, relationship, or URL is ever emitted into a Tern node/OOXML.
fn inert_attrs(mut attrs:&str,tag:&str)->bool {
    while !attrs.trim_start().is_empty() {
        attrs=attrs.trim_start(); let n=attrs.bytes().take_while(|b|b.is_ascii_alphanumeric() || *b==b'-').count();
        let key=attrs[..n].to_ascii_lowercase();
        if !matches!(key.as_str(),"class"|"id"|"lang"|"align"|"rowspan"|"colspan"|"width"|"height"|"border"|"cellpadding"|"cellspacing"|"valign"|"dir") && !(tag=="meta" && key=="charset") {return false;}
        let Some(val)=attrs[n..].trim_start().strip_prefix('=').map(str::trim_start) else {return false;};
        let Some(q)=val.chars().next() else{return false;};
        attrs=if matches!(q,'\''|'"') {let Some((_,tail))=val[1..].split_once(q) else{return false;}; tail}
            else {let i=val.find(char::is_whitespace).unwrap_or(val.len()); if val[..i].contains(['<','>','`','=', '\'', '"']){return false;} &val[i..]};
    }
    true
}
// Inspect still validates the entire source, including text and size/depth limits
// after the requested paragraph. Only an entire-document load needs patch spans,
// table coordinates and the proof that in-place writes are safe.
fn html(s:&str,only:Option<usize>)->Res<(Vec<Para>,bool)> {
    let mut paras=Vec::new(); let mut pos=0; let mut safe=only.is_none(); let mut recognized=false;
    let wants=|i:usize| only.is_none_or(|target|target==i);
    let mut count=0;
    let mut finish=|p:Para,n:&mut usize| {if wants(*n) {paras.push(p);} *n+=1;};
    let mut stack:Vec<&str>=Vec::new(); let mut hidden:Vec<&str>=Vec::new();
    let mut folded=String::new();
    let(mut table,mut row,mut col)=(0,0,0); let mut cell=None;
    let mut pending=None::<Para>;
    let mut opened=None;
    let mut text_nodes=0usize;
    while pos<s.len() {
        let start=pos+s[pos..].find('<').unwrap_or(s.len()-pos);
        if start>pos && hidden.is_empty() && (pending.is_some() || opened.is_some() || !s[pos..start].trim().is_empty()){
            text_nodes+=1; if text_nodes>500_000 {return Err(BIG.into());}
            let text=visible(&s[pos..start]); if !opc::valid(&text) {return Err(INVALID.into());}
            let p=pending.get_or_insert_with(||Para{text:String::new(),cell,spans:Vec::new()});
            if wants(count) {p.text.push_str(&text);}
            if only.is_none() {p.spans.push(pos..start);}
        }
        if start==s.len(){break;}
        if s[start..].starts_with("<!--") {
            let end=s[start+4..].find("-->").ok_or(INVALID)?+start+4;
            // Conditional Office comments can contain otherwise hidden active content.
            safe=false; pos=end+3;continue;
        }
        let end=tag_end(&s[start+1..]).ok_or(INVALID)?+start+1; pos=end+1;
        let raw=s[start+1..end].trim(); let closing=raw.starts_with('/'); let empty=raw.ends_with('/');
        let raw=raw.trim_start_matches('/').trim_end_matches('/').trim_end(); let n=raw.find(char::is_whitespace).unwrap_or(raw.len());
        let original=&raw[..n];
        let tag=if original.bytes().any(|b|b.is_ascii_uppercase()) {
            folded.clear();folded.push_str(original);folded.make_ascii_lowercase();folded.as_str()
        } else {original};
        if tag=="!doctype" {safe &= raw.eq_ignore_ascii_case("!doctype html");continue;}
        let hide=matches!(tag,"head"|"script"|"style"|"iframe"|"frame"|"object"|"applet"|"svg"|"math"|"textarea"|"template"|"noscript"|"xml"|"title"|"audio"|"video") || tag.contains(':');
        let void=matches!(tag,"br"|"hr"|"meta"|"img"|"link"|"input"|"base"|"embed"|"source"|"wbr"|"frame"|"col");
        safe = safe && matches!(tag,"html"|"head"|"body"|"title"|"meta"|"p"|"div"|"span"|"b"|"i"|"em"|"strong"|"u"|"br"|"hr"|"h1"|"h2"|"h3"|"h4"|"h5"|"h6"|"table"|"thead"|"tbody"|"tfoot"|"tr"|"td"|"th"|"ul"|"ol"|"li"|"pre"|"blockquote") && inert_attrs(&raw[n..],tag);
        if matches!(tag,"html"|"body"|"p"|"div"|"table") {recognized=true;}
        if !closing && matches!(tag,"script"|"style"|"textarea"|"iframe"|"title") {
            // HTML raw text may contain '<', quotes or '>'. Skip it as a single region;
            // an unterminated script/style consumes the rest, never becoming visible text.
            let marker=format!("</{tag}");
            pos=s[pos..].match_indices('<').find_map(|(at,_)| {
                let tail=&s[pos+at..];let head=tail.as_bytes().get(..marker.len())?;
                if !head.eq_ignore_ascii_case(marker.as_bytes()) || !tail.as_bytes().get(marker.len()).is_some_and(|c|*c==b'>' || c.is_ascii_whitespace()){return None;}
                tag_end(&tail[marker.len()..]).map(|end|pos+at+marker.len()+end+1)
            }).unwrap_or(s.len());
            continue;
        }
        if hide && !void { if closing {if hidden.last().is_some_and(|t|t.eq_ignore_ascii_case(original)){hidden.pop();}} else if !empty {if hidden.len()>=128{return Err(BIG.into());} hidden.push(original);} }
        if !void && !empty && !tag.starts_with(['!','?']) {if closing {if stack.last().is_some_and(|t|t.eq_ignore_ascii_case(original)){stack.pop();}else{safe=false;}} else {if stack.len()>=128 {return Err(BIG.into());} stack.push(original);}}
        if hidden.is_empty() && matches!(tag,"p"|"div"|"br"|"hr"|"table"|"tr"|"td"|"th"|"li"|"pre"|"h1"|"h2"|"h3"|"h4"|"h5"|"h6") {
            if let Some(p)=pending.take(){finish(p,&mut count);}
            if matches!(tag,"p"|"td"|"th") {
                // An empty paragraph or cell is also an editable text target.
                if closing && opened==Some(count) {
                    let spans=if only.is_none() {vec![start..start]} else {Vec::new()};
                    finish(Para{text:String::new(),cell,spans},&mut count);
                }
                opened=if closing || tag=="p" && empty {None}else{Some(count)};
            }
            if count>200_000 {return Err(BIG.into());}
        }
        if only.is_none() && hidden.is_empty() {match (closing,tag){(false,"table")=>{table+=1;row=0;col=0;cell=None;},(false,"tr")=>{row+=1;col=0;cell=None;},(false,"td"|"th")=>{col+=1;cell=Some((table,row,col));},(true,"td"|"th"|"tr"|"table")=>cell=None,_=>()}}
    }
    if let Some(p)=pending {finish(p,&mut count);}
    if !recognized || count==0 {return Err("未找到可提取的 Word/HTML 正文".into());}
    Ok((paras,safe && stack.is_empty() && hidden.is_empty()))
}

fn u16at(b:&[u8],o:usize)->Res<u16>{Ok(u16::from_le_bytes(b.get(o..o+2).ok_or(INVALID)?.try_into().unwrap()))}
fn u32at(b:&[u8],o:usize)->Res<u32>{Ok(u32::from_le_bytes(b.get(o..o+4).ok_or(INVALID)?.try_into().unwrap()))}
fn stream(c:&mut cfb::CompoundFile<&File>,name:&str)->Res<Vec<u8>>{
    let mut s=c.open_stream(name).map_err(ioerr)?;if s.len()>LIMIT as u64{return Err(BIG.into());} let mut b=Vec::with_capacity(s.len() as usize);s.read_to_end(&mut b).map_err(ioerr)?;Ok(b)
}
fn binary(f:&File)->Res<Doc>{
    let mut c=cfb::CompoundFile::open(f).map_err(ioerr)?;
    let w=stream(&mut c,"WordDocument")?;
    if u16at(&w,0)?!=0xa5ec || u16at(&w,2)?<0xc1 {return Err("仅支持 Word 97–2003 二进制 .doc 或 HTML 文档".into());}
    let flags=u16at(&w,10)?; if flags&0x8100!=0 {return Err("不能读取加密或混淆的 Word 文档".into());}
    let table=stream(&mut c,if flags&0x0200!=0 {"1Table"}else{"0Table"})?;
    let lw=34+2*u16at(&w,32)? as usize;
    let fc=lw+2+4*u16at(&w,lw)? as usize;
    if u16at(&w,fc)?<=33 || u16at(&w,lw)?<4 {return Err(INVALID.into());}
    let story=u32at(&w,lw+2+12)? as usize;if story>LIMIT/2{return Err(BIG.into());}
    let start=u32at(&w,fc+2+8*33)? as usize; let len=u32at(&w,fc+2+8*33+4)? as usize;
    let mut clx=table.get(start..start+len).ok_or(INVALID)?;
    while clx.first()==Some(&1){clx=clx.get(3+u16at(clx,1)? as usize..).ok_or(INVALID)?;}
    if clx.first()!=Some(&2){return Err(INVALID.into());}
    let p=clx.get(5..5+u32at(clx,1)? as usize).ok_or(INVALID)?;
    if p.len()<16 || (p.len()-4)%12!=0 {return Err(INVALID.into());}
    let n=(p.len()-4)/12;if u32at(p,0)?!=0 || (u32at(p,4*n)? as usize)<story {return Err(INVALID.into());}
    let mut units=Vec::with_capacity(story);
    for i in 0..n {
        let a=u32at(p,4*i)? as usize; if a>=story{break;}
        let b=(u32at(p,4*i+4)? as usize).min(story);if a!=units.len() || b<=a {return Err(INVALID.into());}
        let packed=u32at(p,4*(n+1)+8*i+2)?; let compressed=packed&0x40000000!=0; let pos=(packed&0x3fffffff) as usize;
        if compressed {let off=pos/2;let data=w.get(off..off+b-a).ok_or(INVALID)?;
            // MS-DOC FcCompressed text uses the Word single-byte map (CP1252 punctuation).
            units.extend(encoding_rs::WINDOWS_1252.decode_without_bom_handling(data).0.encode_utf16());
        } else {let data=w.get(pos..pos+2*(b-a)).ok_or(INVALID)?;units.extend(data.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])));}
    }
    if units.len()!=story{return Err(INVALID.into());}
    let text=String::from_utf16(&units).map_err(|_|INVALID)?;let mut paras=Vec::new();let mut para=String::new(); let mut field=Vec::new();let mut instructions=0usize;
    for ch in text.chars(){match ch {
        '\u{13}'=>{if field.len()>=128{return Err(BIG.into());}field.push(true);instructions+=1;},
        '\u{14}'=>{let b=field.last_mut().ok_or(INVALID)?; if *b {instructions-=1;*b=false;}},'\u{15}'=>{if field.pop().ok_or(INVALID)? {instructions-=1;}},
        _ if instructions>0=>(), '\r'|'\u{7}'|'\u{c}'=>{if paras.len()>=200_000{return Err(BIG.into());}paras.push(Para{text:std::mem::take(&mut para),cell:None,spans:Vec::new()});},
        '\t'=>para.push('\t'),'\u{b}'=>para.push('\n'), _ if ch>=' ' && !matches!(ch,'\u{fffe}'|'\u{ffff}')=>para.push(ch),_=>()
    }}
    if !field.is_empty(){return Err(INVALID.into());} if !para.is_empty(){paras.push(Para{text:para,cell:None,spans:Vec::new()});} if paras.is_empty(){return Err("未找到可提取的 Word 正文".into());}
    Ok(Doc{paras,html:None})
}
impl Doc {
    pub fn in_place(&self)->bool{self.html.as_ref().is_some_and(|h|h.safe)}
    pub fn render(&self,out:&Out)->Res<Value>{
        let mut parts=Vec::new();
        for (pi,chunk) in self.paras.chunks(500).enumerate(){
            let mut pg=Node::el("div").class("pg");let mut table=None::<(usize,Node)>;let mut row=None::<(usize,Node)>;let mut cell=None::<(usize,Node)>;
            for (j,p) in chunk.iter().enumerate(){
                let n=Node::el("p").prop("key",format!("wp{}",pi*500+j)).prop("actions",json!({"click":"word-select","dblclick":"word-edit"})).child(Node::el("span").text(&p.text));
                let new=p.cell;
                let same_table=table.as_ref().is_some_and(|(id,_)|new.is_some_and(|v|v.0==*id));let same_row=same_table && row.as_ref().is_some_and(|(id,_)|new.unwrap().1==*id);
                if !same_row || cell.as_ref().is_some_and(|(id,_)|new.unwrap().2!=*id) {if let Some((_,v))=cell.take(){row.as_mut().unwrap().1.push(v);}}
                if !same_row {if let Some((_,v))=row.take(){table.as_mut().unwrap().1.push(v);}}
                if !same_table {if let Some((_,v))=table.take(){pg.push(v);}}
                if let Some((t,r,c))=new {table.get_or_insert_with(||(t,Node::el("table")));row.get_or_insert_with(||(r,Node::el("tr")));cell.get_or_insert_with(||(c,Node::el("td"))).1.push(n);}else{pg.push(n);}
            }
            if let Some((_,v))=cell{row.as_mut().unwrap().1.push(v);}if let Some((_,v))=row{table.as_mut().unwrap().1.push(v);}if let Some((_,v))=table{pg.push(v);}
            let name=format!("part-{pi}");out.write_part(&name,Node::el("div").class("opv opd").child(pg))?;parts.push(json!({"file":name,"label":(pi+1).to_string()}));
        }
        Ok(json!({"kind":"docx","title":"","parts":parts,"outline":[]}))
    }
    pub fn patch(&self,out:&mut File,changes:&HashMap<usize,&str>)->Res<()> {
        let h=self.html.as_ref().filter(|h|h.safe).ok_or(WORD_COPY)?;let mut result=String::new();let mut pos=0;
        for (i,p) in self.paras.iter().enumerate(){
            let Some(&text)=changes.get(&i) else {continue;};
            if text==p.text {continue;}
            let start:usize=p.text.chars().zip(text.chars()).take_while(|(a,b)|a==b).map(|(a,_)|a.len_utf8()).sum();
            let suffix:usize=p.text[start..].chars().rev().zip(text[start..].chars().rev()).take_while(|(a,b)|a==b).map(|(a,_)|a.len_utf8()).sum();
            let end=p.text.len()-suffix;let middle=&text[start..text.len()-suffix];let mut offset=0;let mut inserted=false;
            for r in &p.spans {
                let old=visible(&h.source[r.clone()]);let lo=offset;offset+=old.len();
                let intersects=lo<end && offset>start;
                let anchor=!inserted && (intersects || start==end && lo<=start && start<=offset);
                if !intersects && !anchor {continue;}
                result.push_str(&h.source[pos..r.start]);opc::escape(&old[..start.saturating_sub(lo).min(old.len())],&mut result);
                if anchor {opc::escape(middle,&mut result);inserted=true;}
                opc::escape(&old[end.saturating_sub(lo).min(old.len())..],&mut result);pos=r.end;
            }
        }
        result.push_str(&h.source[pos..]);
        if h.encoding==UTF_16LE || h.encoding==UTF_16BE {let le=h.encoding==UTF_16LE;let mut buf=std::io::BufWriter::new(out);if h.bom!=0 {buf.write_all(if le {b"\xff\xfe"}else{b"\xfe\xff"}).map_err(ioerr)?;}for u in result.encode_utf16(){buf.write_all(&if le {u.to_le_bytes()}else{u.to_be_bytes()}).map_err(ioerr)?;}buf.flush().map_err(ioerr)}
        else {if h.bom!=0 {out.write_all(b"\xef\xbb\xbf").map_err(ioerr)?;}let (bytes,_,_)=h.encoding.encode(&result);out.write_all(&bytes).map_err(ioerr)}
    }
}
