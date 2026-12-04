//! Build fresh OPC packages from passive values only. No source relationships, fields,
//! formulas, drawings, macros, CSS or HTML are copied to a modernized file.
use super::{ioerr,word::Doc,Edits,Res,BIG,INVALID};
use calamine::{open_workbook,Data,Reader,SheetType,SheetVisible,Xls};
use std::{collections::{BTreeMap,HashMap}, fmt::Write as _,fs::File,io::{BufReader,Write},path::Path};
use zip::{write::SimpleFileOptions,ZipWriter};
const W:&str="http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const X:&str="http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R:&str="http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL:&str="http://schemas.openxmlformats.org/package/2006/relationships";
const CT:&str="http://schemas.openxmlformats.org/package/2006/content-types";
const APP:&str="application/vnd.openxmlformats-officedocument";
pub(super) fn valid(s:&str)->bool{!s.chars().any(|c|c<' ' && !matches!(c,'\n'|'\r'|'\t') || matches!(c,'\u{fffe}'|'\u{ffff}'))}
pub(super) fn escape(s:&str,out:&mut String){for c in s.chars(){match c {'&'=>out.push_str("&amp;"),'<'=>out.push_str("&lt;"),'>'=>out.push_str("&gt;"),'"'=>out.push_str("&quot;"),'\r'=>out.push_str("&#13;"),_=>out.push(c)}}}
fn entry(z:&mut ZipWriter<&mut File>,path:&str,s:&str)->Res<()> {z.start_file(path,SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).map_err(ioerr)?;z.write_all(s.as_bytes()).map_err(ioerr)}
fn types()->String{format!(r#"<Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#)}
fn override_type(types:&mut String,path:&str,kind:&str){write!(types,r#"<Override PartName="/{path}" ContentType="{APP}.{kind}+xml"/>"#).unwrap();}
fn rels()->String{format!(r#"<Relationships xmlns="{REL}">"#)}
fn relation(rels:&mut String,id:&str,role:&str,path:&str){write!(rels,r#"<Relationship Id="{id}" Type="{R}/{role}" Target="{path}"/>"#).unwrap();}
fn package(z:&mut ZipWriter<&mut File>,main:&str,mut types:String)->Res<()> {types.push_str("</Types>");entry(z,"[Content_Types].xml",&types)?;let mut root=rels();relation(&mut root,"rId1","officeDocument",main);root.push_str("</Relationships>");entry(z,"_rels/.rels",&root)}

pub(super) fn word(out:&mut File,doc:&Doc,changes:&HashMap<usize,&str>)->Res<()> {
    let mut z=ZipWriter::new(out);let mut types=types();override_type(&mut types,"word/document.xml","wordprocessingml.document.main");package(&mut z,"word/document.xml",types)?;
    let mut xml=format!(r#"<w:document xmlns:w="{W}"><w:body>"#);let mut prev=None::<super::word::Cell>;
    for (i,p) in doc.paras.iter().enumerate(){let now=p.cell;let st=prev.zip(now).is_some_and(|(a,b)|a.0==b.0);let sr=st && prev.unwrap().1==now.unwrap().1;let sc=sr && prev.unwrap().2==now.unwrap().2;
        if prev.is_some(){if !sc{xml.push_str("</w:tc>");}if !sr{xml.push_str("</w:tr>");}if !st{xml.push_str("</w:tbl>");}}
        if now.is_some(){if !st{xml.push_str("<w:tbl><w:tblPr/><w:tblGrid/>");}if !sr{xml.push_str("<w:tr>");}if !sc{xml.push_str("<w:tc>");}}prev=now;
        xml.push_str("<w:p><w:r>");let mut text=changes.get(&i).copied().unwrap_or(&p.text);
        loop {let j=text.find(['\t','\r','\n']).unwrap_or(text.len());xml.push_str("<w:t xml:space=\"preserve\">");escape(&text[..j],&mut xml);xml.push_str("</w:t>");if j==text.len(){break;}let c=text.as_bytes()[j];text=&text[j+1..];if c==b'\r'{text=text.strip_prefix('\n').unwrap_or(text);}xml.push_str(if c==b'\t'{"<w:tab/>"}else{"<w:br/>"});}
        xml.push_str("</w:r></w:p>");if xml.len()>32*1024*1024{return Err(BIG.into());}
    }
    if prev.is_some(){xml.push_str("</w:tc></w:tr></w:tbl>");}xml.push_str("<w:sectPr/></w:body></w:document>");entry(&mut z,"word/document.xml",&xml)?;z.finish().map_err(ioerr)?;Ok(())
}
type Book=Xls<BufReader<File>>;
pub(super) fn open_book(path:&Path)->Res<Book>{std::panic::catch_unwind(||open_workbook::<Book,_>(path)).map_err(|_|INVALID)?.map_err(ioerr)}
fn sheet_ok(book:&Book,name:&str)->Res<()> {if book.sheets_metadata().iter().any(|s|s.name==name && s.typ==SheetType::WorkSheet && s.visible==SheetVisible::Visible){Ok(())}else{Err("不能修改隐藏的或特殊类型的工作表".into())}}
fn allowed<'a>(range:&'a calamine::Range<Data>,merges:&[calamine::Dimensions],(row,col):(u32,u32))->Res<&'a Data>{
    let (r,c)=(row-1,col-1);
    if merges.iter().any(|m|m.start.0<=r && r<=m.end.0 && m.start.1<=c && c<=m.end.1){return Err("合并单元格仅可预览".into());}
    match range.get_value((r,c)){Some(v@(Data::String(_)|Data::Int(_)|Data::Float(_)))=>Ok(v),_=>Err("请选择已有文本或数值单元格；日期、布尔值、空格和错误值仅供预览".into())}
}
pub(super) fn inspect(book:&mut Book,name:&str,addr:(u32,u32))->Res<String>{sheet_ok(book,name)?;let range=book.worksheet_range(name).map_err(ioerr)?;let merges=book.merge_cells_by_sheet_name(name).map_err(ioerr)?;Ok(allowed(&range,&merges,addr)?.to_string())}
pub(super) fn check_cells(book:&mut Book,name:&str,edits:&BTreeMap<(u32,u32),&str>)->Res<()> {sheet_ok(book,name)?;let range=book.worksheet_range(name).map_err(ioerr)?;let merges=book.merge_cells_by_sheet_name(name).map_err(ioerr)?;for &addr in edits.keys(){allowed(&range,&merges,addr)?;}Ok(())}
fn col(mut n:u32)->String{let mut col=[0u8;3];let mut i=3;while n>0 {n-=1;i-=1;col[i]=b'A'+(n%26) as u8;n/=26;}String::from_utf8(col[i..].into()).unwrap()}
fn text_cell(xml:&mut String,v:&str)->Res<()>{if !valid(v){return Err(INVALID.into());}xml.push_str(" t=\"inlineStr\"><is><t xml:space=\"preserve\">");super::super::sheet::text_xml(v,xml);xml.push_str("</t></is></c>");Ok(())}
pub(super) fn book(path:&Path,out:&mut File,changes:&mut Edits)->Res<()> {
    let mut wb=open_book(path)?;let mut z=ZipWriter::new(out);let mut types=types();let mut targets=rels();
    let main="xl/workbook.xml";override_type(&mut types,main,"spreadsheetml.sheet.main");let mut work=format!(r#"<workbook xmlns="{X}" xmlns:r="{R}"><workbookPr date1904="{}"/><sheets>"#,u8::from(wb.has_1904_epoch()));
    let mut index=0;let mut visible=false;let mut budget=0usize;
    for info in wb.sheets_metadata().to_vec(){if info.typ!=SheetType::WorkSheet{continue;}index+=1;
        let state=match info.visible{SheetVisible::Visible=>{visible=true;"visible"},SheetVisible::Hidden=>"hidden",SheetVisible::VeryHidden=>"veryHidden"};
        if !valid(&info.name) || info.name.is_empty() || info.name.encode_utf16().count()>31 || info.name.contains(['[',']',':','/','\\','*','?']){return Err(INVALID.into());}
        work.push_str("<sheet name=\"");escape(&info.name,&mut work);write!(work,r#"" sheetId="{index}" state="{state}" r:id="rId{index}"/>"#).unwrap();
        let rel=format!("worksheets/sheet{index}.xml");let path=format!("xl/{rel}");override_type(&mut types,&path,"spreadsheetml.worksheet");relation(&mut targets,&format!("rId{index}"),"worksheet",&rel);
        let range=wb.worksheet_range(&info.name).map_err(ioerr)?;let merges=wb.merge_cells_by_sheet_name(&info.name).map_err(ioerr)?;let mut edits=changes.remove(info.name.as_str()).unwrap_or_default();
        if !edits.is_empty(){sheet_ok(&wb,&info.name)?;for &addr in edits.keys(){allowed(&range,&merges,addr)?;}}
        let mut xml=format!(r#"<worksheet xmlns="{X}"><sheetData>"#);let (r0,c0)=range.start().unwrap_or((0,0));let mut row=0;
        for (dy,dx,value) in range.used_cells(){let (r,c)=(r0+dy as u32+1,c0+dx as u32+1);if r!=row{if row!=0{xml.push_str("</row>");}write!(xml,r#"<row r="{r}">"#).unwrap();row=r;}
            write!(xml,r#"<c r="{}{r}""#,col(c)).unwrap();
            if let Some(text)=edits.remove(&(r,c)){if !matches!(value,Data::String(_)) && super::super::sheet::ordinary(text){write!(xml,"><v>{}</v></c>",text.parse::<f64>().map_err(ioerr)?).unwrap();}else{text_cell(&mut xml,text)?;}}
            else {match value {Data::String(v)|Data::DateTimeIso(v)|Data::DurationIso(v)=>text_cell(&mut xml,v)?,Data::Bool(b)=>write!(xml," t=\"b\"><v>{}</v></c>",u8::from(*b)).unwrap(),Data::Error(e)=>write!(xml," t=\"e\"><v>{e}</v></c>").unwrap(),Data::DateTime(d)=>write!(xml," s=\"{}\"><v>{}</v></c>",if d.is_duration(){2}else{1},d.as_f64()).unwrap(),Data::Int(v)=>write!(xml,"><v>{v}</v></c>").unwrap(),Data::Float(v) if v.is_finite()=>write!(xml,"><v>{v}</v></c>").unwrap(),_=>return Err(INVALID.into())}}
            if xml.len()>32*1024*1024{return Err(BIG.into());}
        }
        if row!=0{xml.push_str("</row>");}xml.push_str("</sheetData>");if !merges.is_empty(){write!(xml,"<mergeCells count=\"{}\">",merges.len()).unwrap();for m in merges{write!(xml,"<mergeCell ref=\"{}{}:{}{}\"/>",col(m.start.1+1),m.start.0+1,col(m.end.1+1),m.end.0+1).unwrap();}xml.push_str("</mergeCells>");}xml.push_str("</worksheet>");budget+=xml.len();if budget>128*1024*1024{return Err(BIG.into());}entry(&mut z,&path,&xml)?;
    }
    if !visible || !changes.is_empty(){return Err(INVALID.into());}work.push_str("</sheets></workbook>");entry(&mut z,main,&work)?;
    override_type(&mut types,"xl/styles.xml","spreadsheetml.styles");relation(&mut targets,"styles","styles","styles.xml");
    entry(&mut z,"xl/styles.xml",&format!(r#"<styleSheet xmlns="{X}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="22" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="46" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#))?;
    targets.push_str("</Relationships>");entry(&mut z,"xl/_rels/workbook.xml.rels",&targets)?;package(&mut z,main,types)?;z.finish().map_err(ioerr)?;Ok(())
}
