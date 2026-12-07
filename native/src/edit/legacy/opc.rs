//! Fresh passive-value OPC packages for modernizing legacy .doc/.xls files.

use super::{ioerr, valid_chars, word::Doc, xml_escape, Edits, Res, BIG, INVALID};
use crate::xlsx::sheet::col_letters;
use calamine::{open_workbook, Data, Reader, SheetType, SheetVisible, Xls};
use std::{collections::{BTreeMap, HashMap}, fmt::Write as _, fs::File, io::{BufReader, Write}, path::Path};
use zip::{write::SimpleFileOptions, ZipWriter};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const X: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const APP: &str = "application/vnd.openxmlformats-officedocument";

fn entry(z: &mut ZipWriter<&mut File>, path: &str, s: &str) -> Res<()> {
    z.start_file(path, SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).map_err(ioerr)?;
    z.write_all(s.as_bytes()).map_err(ioerr)
}
fn types() -> String { format!(r#"<Types xmlns="{CT}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#) }
fn override_type(t: &mut String, path: &str, kind: &str) { let _ = write!(t, r#"<Override PartName="/{path}" ContentType="{APP}.{kind}+xml"/>"#); }
fn rels() -> String { format!(r#"<Relationships xmlns="{REL}">"#) }
fn relation(r: &mut String, id: &str, role: &str, path: &str) { let _ = write!(r, r#"<Relationship Id="{id}" Type="{R}/{role}" Target="{path}"/>"#); }
fn package(z: &mut ZipWriter<&mut File>, main: &str, mut t: String) -> Res<()> {
    t.push_str("</Types>"); entry(z, "[Content_Types].xml", &t)?;
    let mut root = rels(); relation(&mut root, "rId1", "officeDocument", main); root.push_str("</Relationships>");
    entry(z, "_rels/.rels", &root)
}

pub(super) fn word(out: &mut File, doc: &Doc, changes: &HashMap<usize, &str>) -> Res<()> {
    let (mut z, mut t) = (ZipWriter::new(out), types());
    override_type(&mut t, "word/document.xml", "wordprocessingml.document.main"); package(&mut z, "word/document.xml", t)?;
    let (mut xml, mut prev) = (format!(r#"<w:document xmlns:w="{W}"><w:body>"#), None::<super::word::Cell>);
    for (i, p) in doc.paras.iter().enumerate() {
        let now = p.cell;
        let st = prev.zip(now).is_some_and(|(a, b)| a.0 == b.0);
        let sr = st && prev.unwrap().1 == now.unwrap().1;
        let sc = sr && prev.unwrap().2 == now.unwrap().2;
        if prev.is_some() { if !sc { xml.push_str("</w:tc>"); } if !sr { xml.push_str("</w:tr>"); } if !st { xml.push_str("</w:tbl>"); } }
        if now.is_some() { if !st { xml.push_str("<w:tbl><w:tblPr/><w:tblGrid/>"); } if !sr { xml.push_str("<w:tr>"); } if !sc { xml.push_str("<w:tc>"); } }
        prev = now;
        xml.push_str("<w:p><w:r>");
        let mut text = changes.get(&i).copied().unwrap_or(&p.text);
        loop {
            let j = text.find(['\t', '\r', '\n']).unwrap_or(text.len());
            xml.push_str("<w:t xml:space=\"preserve\">"); xml_escape(&text[..j], &mut xml, true); xml.push_str("</w:t>");
            if j == text.len() { break; }
            let c = text.as_bytes()[j]; text = &text[j + 1..];
            if c == b'\r' { text = text.strip_prefix('\n').unwrap_or(text); }
            xml.push_str(if c == b'\t' { "<w:tab/>" } else { "<w:br/>" });
        }
        xml.push_str("</w:r></w:p>");
        if xml.len() > 32 * 1024 * 1024 { return Err(BIG.into()); }
    }
    if prev.is_some() { xml.push_str("</w:tc></w:tr></w:tbl>"); }
    xml.push_str("<w:sectPr/></w:body></w:document>");
    entry(&mut z, "word/document.xml", &xml)?; z.finish().map_err(ioerr)?; Ok(())
}

type Book = Xls<BufReader<File>>;
pub(super) fn open_book(path: &Path) -> Res<Book> { std::panic::catch_unwind(|| open_workbook::<Book, _>(path)).map_err(|_| INVALID)?.map_err(ioerr) }
fn sheet_ok(book: &Book, name: &str) -> Res<()> {
    if book.sheets_metadata().iter().any(|s| s.name == name && s.typ == SheetType::WorkSheet && s.visible == SheetVisible::Visible) { Ok(()) }
    else { Err("不能修改隐藏的或特殊类型的工作表".into()) }
}
fn allowed<'a>(range: &'a calamine::Range<Data>, merges: &[calamine::Dimensions], (row, col): (u32, u32)) -> Res<&'a Data> {
    let (r, c) = (row - 1, col - 1);
    if merges.iter().any(|m| m.start.0 <= r && r <= m.end.0 && m.start.1 <= c && c <= m.end.1) { return Err("合并单元格仅可预览".into()); }
    match range.get_value((r, c)) { Some(v @ (Data::String(_) | Data::Int(_) | Data::Float(_))) => Ok(v), _ => Err("请选择已有文本或数值单元格；日期、布尔值、空格和错误值仅供预览".into()) }
}
pub(super) fn inspect(book: &mut Book, name: &str, addr: (u32, u32)) -> Res<String> {
    sheet_ok(book, name)?;
    Ok(allowed(&book.worksheet_range(name).map_err(ioerr)?, &book.merge_cells_by_sheet_name(name).map_err(ioerr)?, addr)?.to_string())
}
pub(super) fn check_cells(book: &mut Book, name: &str, edits: &BTreeMap<(u32, u32), &str>) -> Res<()> {
    sheet_ok(book, name)?;
    let (range, merges) = (book.worksheet_range(name).map_err(ioerr)?, book.merge_cells_by_sheet_name(name).map_err(ioerr)?);
    for &addr in edits.keys() { allowed(&range, &merges, addr)?; }
    Ok(())
}
fn text_cell(xml: &mut String, v: &str) -> Res<()> {
    if !valid_chars(v) { return Err(INVALID.into()); }
    xml.push_str(" t=\"inlineStr\"><is><t xml:space=\"preserve\">"); super::super::sheet::text_xml(v, xml); xml.push_str("</t></is></c>"); Ok(())
}
pub(super) fn book(path: &Path, out: &mut File, changes: &mut Edits) -> Res<()> {
    let (mut wb, mut z, mut t, mut targets) = (open_book(path)?, ZipWriter::new(out), types(), rels());
    let main = "xl/workbook.xml"; override_type(&mut t, main, "spreadsheetml.sheet.main");
    let mut work = format!(r#"<workbook xmlns="{X}" xmlns:r="{R}"><workbookPr date1904="{}"/><sheets>"#, u8::from(wb.has_1904_epoch()));
    let (mut index, mut visible, mut budget) = (0, false, 0usize);
    for info in wb.sheets_metadata().to_vec() {
        if info.typ != SheetType::WorkSheet { continue; }
        index += 1;
        let state = match info.visible { SheetVisible::Visible => { visible = true; "visible" } SheetVisible::Hidden => "hidden", SheetVisible::VeryHidden => "veryHidden" };
        if !valid_chars(&info.name) || info.name.is_empty() || info.name.encode_utf16().count() > 31 || info.name.contains(['[', ']', ':', '/', '\\', '*', '?']) { return Err(INVALID.into()); }
        work.push_str("<sheet name=\""); xml_escape(&info.name, &mut work, true); let _ = write!(work, r#"" sheetId="{index}" state="{state}" r:id="rId{index}"/>"#);
        let (rel, path) = (format!("worksheets/sheet{index}.xml"), format!("xl/worksheets/sheet{index}.xml"));
        override_type(&mut t, &path, "spreadsheetml.worksheet"); relation(&mut targets, &format!("rId{index}"), "worksheet", &rel);
        let (range, merges) = (wb.worksheet_range(&info.name).map_err(ioerr)?, wb.merge_cells_by_sheet_name(&info.name).map_err(ioerr)?);
        let mut edits = changes.remove(info.name.as_str()).unwrap_or_default();
        if !edits.is_empty() { sheet_ok(&wb, &info.name)?; for &addr in edits.keys() { allowed(&range, &merges, addr)?; } }
        let (mut xml, (r0, c0), mut row) = (format!(r#"<worksheet xmlns="{X}"><sheetData>"#), range.start().unwrap_or((0, 0)), 0);
        for (dy, dx, value) in range.used_cells() {
            let (r, c) = (r0 + dy as u32 + 1, c0 + dx as u32 + 1);
            if r != row { if row != 0 { xml.push_str("</row>"); } let _ = write!(xml, r#"<row r="{r}">"#); row = r; }
            let _ = write!(xml, r#"<c r="{}{r}""#, col_letters(c - 1));
            if let Some(text) = edits.remove(&(r, c)) {
                if !matches!(value, Data::String(_)) && super::super::sheet::ordinary(text) { let _ = write!(xml, "><v>{}</v></c>", text.parse::<f64>().map_err(ioerr)?); }
                else { text_cell(&mut xml, text)?; }
            } else {
                match value {
                    Data::String(v) | Data::DateTimeIso(v) | Data::DurationIso(v) => text_cell(&mut xml, v)?,
                    Data::Bool(b) => { let _ = write!(xml, " t=\"b\"><v>{}</v></c>", u8::from(*b)); }
                    Data::Error(e) => { let _ = write!(xml, " t=\"e\"><v>{e}</v></c>"); }
                    Data::DateTime(d) => { let _ = write!(xml, " s=\"{}\"><v>{}</v></c>", if d.is_duration() { 2 } else { 1 }, d.as_f64()); }
                    Data::Int(v) => { let _ = write!(xml, "><v>{v}</v></c>"); }
                    Data::Float(v) if v.is_finite() => { let _ = write!(xml, "><v>{v}</v></c>"); }
                    _ => return Err(INVALID.into()),
                }
            }
            if xml.len() > 32 * 1024 * 1024 { return Err(BIG.into()); }
        }
        if row != 0 { xml.push_str("</row>"); }
        xml.push_str("</sheetData>");
        if !merges.is_empty() {
            let _ = write!(xml, "<mergeCells count=\"{}\">", merges.len());
            for m in merges { let _ = write!(xml, "<mergeCell ref=\"{}{}:{}{}\"/>", col_letters(m.start.1), m.start.0 + 1, col_letters(m.end.1), m.end.0 + 1); }
            xml.push_str("</mergeCells>");
        }
        xml.push_str("</worksheet>"); budget += xml.len();
        if budget > 128 * 1024 * 1024 { return Err(BIG.into()); }
        entry(&mut z, &path, &xml)?;
    }
    if !visible || !changes.is_empty() { return Err(INVALID.into()); }
    work.push_str("</sheets></workbook>"); entry(&mut z, main, &work)?;
    override_type(&mut t, "xl/styles.xml", "spreadsheetml.styles"); relation(&mut targets, "styles", "styles", "styles.xml");
    entry(&mut z, "xl/styles.xml", &format!(r#"<styleSheet xmlns="{X}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="22" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="46" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#))?;
    targets.push_str("</Relationships>"); entry(&mut z, "xl/_rels/workbook.xml.rels", &targets)?;
    package(&mut z, main, t)?; z.finish().map_err(ioerr)?; Ok(())
}
