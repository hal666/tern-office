//! Excel rendering: OOXML and legacy BIFF workbooks → sheets → interactive grid parts.

mod drawing; mod eligibility; mod legacy; pub mod numfmt; pub(crate) mod sheet; mod strings; mod styles; mod table;
pub use legacy::render_xls;

use crate::{color::Theme, node::Node, out::Out, pkg::{Package, Rel, Rels}, xml::{self, attr, child, elems, is}};
use serde_json::{json, Value};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};
use strings::Strings;
use styles::{ColorCtx, Styles};
use table::{Ctx, Plan};

struct SheetOut { rows: u32, cols: u32, parts: Vec<(String, String)>, notes: Vec<String>, readonly: Option<&'static str>, has_formulas: bool }
impl SheetOut {
    fn into_meta(self, name: &str, state: &str) -> Value {
        let mut meta = json!({ "name": name, "state": state, "rows": self.rows, "cols": self.cols,
            "parts": self.parts.into_iter().map(|(file, label)| json!({ "file": file, "label": label })).collect::<Vec<_>>(), "notes": self.notes });
        if let Some(why) = if state != "visible" { Some("隐藏工作表仅供预览") } else { self.readonly } { meta["readonlyReason"] = json!(why); }
        meta
    }
}
struct Book<'a> { styles: &'a Styles, strings: &'a Strings, date1904: bool }
fn rel_of<'a>(rels: &'a Rels, suffix: &str) -> Option<&'a Rel> { rels.values().find(|r| !r.external && r.kind.ends_with(suffix)) }

pub fn render(pkg: &mut Package, out: &mut Out) -> Result<Value, String> {
    let wb_part = pkg.main().to_string();
    let text = pkg.text(&wb_part).ok_or("无法读取 workbook.xml")?;
    let doc = roxmltree::Document::parse_with_options(&text, xml::OPTS).map_err(|e| format!("workbook.xml 解析失败: {e}"))?;
    let (rels, root) = (pkg.rels(&wb_part)?, doc.root_element());
    let date1904 = child(root, "x", "workbookPr").and_then(|n| n.attribute("date1904")).is_some_and(|v| v == "1" || v == "true");
    let active: usize = child(root, "x", "bookViews").and_then(|b| child(b, "x", "workbookView")).and_then(|v| xml::num(v.attribute("activeTab"))).unwrap_or(0);
    let theme = rel_of(&rels, "/theme").and_then(|r| pkg.text(&r.target)).or_else(|| pkg.text("xl/theme/theme1.xml")).map(|t| Theme::parse(&t)).unwrap_or_default();
    let styles_part = rel_of(&rels, "/styles").map(|r| r.target.clone()).unwrap_or_else(|| "xl/styles.xml".into());
    let styles = Styles::parse(pkg.text(&styles_part).as_deref(), &theme);
    let cctx = ColorCtx { theme: &theme, indexed: &styles.indexed };
    let sst_part = rel_of(&rels, "/sharedStrings").map(|r| r.target.clone()).unwrap_or_else(|| "xl/sharedStrings.xml".into());
    let strings = pkg.bytes(&sst_part).map(|b| Strings::parse(&b, &cctx)).unwrap_or_default();
    let book = Book { styles: &styles, strings: &strings, date1904 };

    let sheets_el = child(root, "x", "sheets").ok_or("工作簿中没有工作表")?;
    let (mut sheets, mut has_formulas) = (Vec::new(), false);
    for (si, n) in elems(sheets_el).filter(|n| is(*n, "x", "sheet")).enumerate() {
        let name = n.attribute("name").unwrap_or("Sheet");
        let state = match n.attribute("state") { Some("hidden") => "hidden", Some("veryHidden") => "veryHidden", _ => "visible" };
        let res = match attr(n, "r", "id").and_then(|id| rels.get(id)) {
            None => message_sheet(pkg, out, si, "找不到此工作表的内容", None),
            Some(rel) if rel.kind.ends_with("/worksheet") => worksheet(pkg, out, si, &rel.target, &book, &cctx).or_else(|e| message_sheet(pkg, out, si, &format!("工作表解析失败：{e}"), None)),
            Some(rel) if rel.kind.ends_with("/chartsheet") => message_sheet(pkg, out, si, "这是图表工作表，不支持预览", Some(&rel.target)),
            Some(_) => message_sheet(pkg, out, si, "此类工作表（对话框 / 宏表）不支持预览", None),
        }?;
        has_formulas |= res.has_formulas; sheets.push(res.into_meta(name, state));
    }
    workbook_meta(sheets, active, has_formulas)
}

fn workbook_meta(sheets: Vec<Value>, active: usize, has_formulas: bool) -> Result<Value, String> {
    if sheets.is_empty() { return Err("工作簿中没有工作表".into()); }
    let vis = |i: usize| sheets.get(i).is_some_and(|s| s["state"] == "visible");
    let active = if vis(active) { active } else { (0..sheets.len()).find(|i| vis(*i)).unwrap_or(0) };
    Ok(json!({ "kind": "xlsx", "active": active, "sheets": sheets, "hasFormulas": has_formulas, "notes": Vec::<String>::new() }))
}

fn message_sheet(pkg: &mut Package, out: &mut Out, si: usize, msg: &str, part: Option<&str>) -> Result<SheetOut, String> {
    let mut nodes = Vec::new();
    if let Some(part) = part {
        if let Some(text) = pkg.text(part) {
            let rels = pkg.rels(part).unwrap_or_default();
            let rid = roxmltree::Document::parse_with_options(&text, xml::OPTS).ok()
                .and_then(|d| d.descendants().find(|n| is(*n, "x", "drawing")).and_then(|n| attr(n, "r", "id")).map(String::from));
            if let Some(rel) = rid.and_then(|id| rels.get(&id).cloned()) { nodes = drawing::nodes(&drawing::parse(pkg, &rel.target, &|_| 64.0, &|_| 20.0), pkg, out).0; }
        }
    }
    write_message(out, si, msg, nodes)
}

fn write_message(out: &Out, si: usize, msg: &str, nodes: Vec<Node>) -> Result<SheetOut, String> {
    let mut root = Node::el("div").class("opv opx").child(Node::el("div").class("xmsg").text(msg));
    for n in nodes { root.push(n); }
    let file = format!("s{si}-0"); out.write_part(&file, root)?;
    Ok(SheetOut { rows: 0, cols: 0, parts: vec![(file, "1".into())], notes: vec![msg.to_string()], readonly: Some("此工作表不能轻编辑"), has_formulas: false })
}

fn worksheet(pkg: &mut Package, out: &mut Out, si: usize, part: &str, book: &Book, cctx: &ColorCtx) -> Result<SheetOut, String> {
    let bytes = pkg.bytes(part).ok_or("缺少工作表部件")?;
    let srels = pkg.rels(part).unwrap_or_default();
    let sh = sheet::parse(&bytes, cctx, &srels, book.date1904); drop(bytes);
    let ctx = Ctx::new(&sh, book.styles, book.strings, book.date1904);
    let mut plan = Plan::build(&ctx);
    let (mut files, mut extra) = (Vec::new(), String::new());
    if let Some(rel) = sh.drawing_rid.as_ref().and_then(|id| srels.get(id)).filter(|r| !r.external) {
        let (col_px, default_row) = (|c: u32| plan.all_px.get(c as usize).copied().unwrap_or(plan.default_px), sh.default_row_ht.map_or(20.0, |h| h * 4.0 / 3.0));
        let row_px = |r: u32| match sh.rows.binary_search_by_key(&(r + 1), |x| x.r) { Ok(i) if sh.rows[i].ht > 0.0 => sh.rows[i].ht as f64 * 4.0 / 3.0, _ => default_row };
        let dr = drawing::parse(pkg, &rel.target, &col_px, &row_px);
        let (nodes, images) = drawing::nodes(&dr, pkg, out);
        files = images; let mut ignored = Vec::new();
        for (i, n) in nodes.iter().enumerate() { if i != 0 { extra.push(','); } n.write_json(&mut extra, &mut ignored); }
        if dr.shapes > 0 { plan.notes.push(format!("含 {} 个形状或文本框（未显示）", dr.shapes)); }
    }
    let mut sheet = write_parts(&ctx, plan, &extra, &files, out, si)?;
    if sh.has_cf { sheet.notes.push("含条件格式（未显示）".into()); }
    Ok(sheet)
}

fn write_parts(ctx: &Ctx, plan: Plan, extra: &str, files: &[String], out: &Out, si: usize) -> Result<SheetOut, String> {
    let (nparts, next, errors) = (plan.parts.len().max(1), AtomicUsize::new(0), Mutex::new(Vec::<String>::new()));
    let work = || {
        let mut buf = String::with_capacity(512 * 1024);
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed); if i >= nparts { break; }
            let last = i + 1 == nparts;
            if let Err(e) = out.write_part_buf(&format!("s{si}-{i}"), if last { files } else { &[] }, &mut buf, |json| {
                plan.render_part(ctx, i, &plan.notes, if last { extra } else { "" }, ctx.sheet.no_grid, json);
            }) { if let Ok(mut v) = errors.lock() { v.push(e); } }
        }
    };
    let workers = if nparts < 2 { 1 } else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(nparts).min(8) };
    if workers == 1 { work(); } else { std::thread::scope(|s| { for _ in 0..workers { s.spawn(&work); } }); }
    if let Some(e) = errors.into_inner().ok().and_then(|v| v.into_iter().next()) { return Err(e); }
    let parts = (0..nparts).map(|i| (format!("s{si}-{i}"), if plan.parts.is_empty() { "1".into() } else { plan.label(i) })).collect();
    Ok(SheetOut { rows: plan.used_rows, cols: plan.used_cols, parts, notes: plan.notes, readonly: ctx.sheet.readonly, has_formulas: ctx.sheet.has_formulas })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::{Cursor, Write}, path::PathBuf};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("opv-xlsx-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("img")).unwrap(); d
    }
    fn write_zip(path: &std::path::Path, files: &[(&str, Vec<u8>)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, b) in files { z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(b).unwrap(); }
        z.finish().unwrap();
    }
    fn png() -> Vec<u8> { let mut c = Cursor::new(Vec::new()); image::RgbaImage::from_pixel(8, 6, image::Rgba([200, 30, 30, 255])).write_to(&mut c, image::ImageFormat::Png).unwrap(); c.into_inner() }

    const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    fn workbook_files() -> Vec<(&'static str, Vec<u8>)> {
        let (s, rel) = (|x: String| x.into_bytes(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships");
        vec![
            ("[Content_Types].xml", s("<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>".into())),
            ("_rels/.rels", s(format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#))),
            ("xl/workbook.xml", s(format!(r#"<workbook {NS}><workbookPr date1904="1"/><bookViews><workbookView activeTab="1"/></bookViews><sheets><sheet name="数据" sheetId="1" r:id="rId1"/><sheet name="隐藏" sheetId="2" state="hidden" r:id="rId2"/><sheet name="图表页" sheetId="3" r:id="rId3"/><sheet name="空" sheetId="4" r:id="rId4"/></sheets></workbook>"#))),
            ("xl/_rels/workbook.xml.rels", s(format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{rel}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="{rel}/chartsheet" Target="chartsheets/sheet1.xml"/><Relationship Id="rId4" Type="{rel}/worksheet" Target="worksheets/sheet3.xml"/><Relationship Id="rId5" Type="{rel}/styles" Target="styles.xml"/><Relationship Id="rId6" Type="{rel}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#))),
            ("xl/styles.xml", s(format!(r#"<styleSheet {NS}><fonts><font><sz val="11"/><name val="Calibri"/></font></fonts><fills><fill><patternFill patternType="none"/></fill></fills><borders><border/></borders><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="4"/></cellXfs></styleSheet>"#))),
            ("xl/sharedStrings.xml", s(format!(r#"<sst {NS}><si><t>名称</t></si><si><t>https://x.y</t></si></sst>"#))),
            ("xl/worksheets/sheet1.xml", s(format!(r#"<worksheet {NS}><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" s="1"><v>0</v></c><c r="C1" s="2"><v>1234.5</v></c></row><row r="2"><c r="A2"><f>SUM(C1:C1)</f><v></v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"/></conditionalFormatting><drawing r:id="rId1"/></worksheet>"#))),
            ("xl/worksheets/_rels/sheet1.xml.rels", s(format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#))),
            ("xl/drawings/drawing1.xml", s(r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><xdr:oneCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>3</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="1905000" cy="952500"/><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Logo" descr="标志"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/></xdr:blipFill><xdr:spPr/></xdr:pic><xdr:clientData/></xdr:oneCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="3" name="销售图"/></xdr:nvGraphicFramePr><a:graphic><a:graphicData><c:chart r:id="rId2"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="4" name="Box"/></xdr:nvSpPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#.into())),
            ("xl/drawings/_rels/drawing1.xml.rels", s(format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/image" Target="../media/image1.png"/><Relationship Id="rId2" Type="{rel}/chart" Target="../charts/chart1.xml"/></Relationships>"#))),
            ("xl/media/image1.png", png()), ("xl/worksheets/sheet2.xml", s(format!(r#"<worksheet {NS}><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#))),
            ("xl/worksheets/sheet3.xml", s(format!(r#"<worksheet {NS}><sheetData/><sheetProtection sheet="1"/></worksheet>"#))), ("xl/chartsheets/sheet1.xml", s(format!(r#"<chartsheet {NS}><drawing r:id="rId1"/></chartsheet>"#))),
        ]
    }
    #[test] fn renders_a_whole_workbook() {
        let dir = tmp("wb"); let file = dir.join("t.xlsx"); write_zip(&file, &workbook_files());
        let meta = render(&mut Package::open(&file).unwrap(), &mut Out::new(dir.clone())).unwrap();
        let sheets = meta["sheets"].as_array().unwrap();
        let notes: Vec<&str> = sheets[0]["notes"].as_array().unwrap().iter().filter_map(|n| n.as_str()).collect();
        assert!(meta["kind"] == "xlsx" && meta["hasFormulas"] == true && sheets.len() == 4 && meta["active"] == 0 && sheets[0]["name"] == "数据" && sheets[1]["state"] == "hidden" && sheets[1]["readonlyReason"] == "隐藏工作表仅供预览" && sheets[0].get("readonlyReason").is_none() && (&sheets[0]["rows"],&sheets[0]["cols"]) == (&json!(2),&json!(3)) && notes.iter().any(|n| n.contains("条件格式")) && notes.iter().any(|n| n.contains("1 个形状")) && (&sheets[0]["parts"][0]["file"],&sheets[0]["parts"][0]["label"]) == (&json!("s0-0"),&json!("1–2")));
        let part: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("s0-0.json")).unwrap()).unwrap(); let s = part["node"].to_string();
        assert!(!s.contains("含条件格式（未显示）") && s.contains("1904/1/1") && s.contains("1,234.50") && s.contains("=SUM(C1:C1)") && s.contains("图片 · 锚定于 B4") && s.contains("图表：销售图 (不支持预览)") && s.contains(r#""k":"image""#) && part["images"].as_array().unwrap().len() == 1 && part["images"][0]["mime"] == "image/png" && dir.join("img/1.png").exists());
        let c: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("s2-0.json")).unwrap()).unwrap();
        let e: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("s3-0.json")).unwrap()).unwrap();
        assert!(c["node"].to_string().contains("图表工作表") && sheets[2]["parts"].as_array().unwrap().len() == 1 && e["node"].to_string().contains("没有可显示的数据") && sheets[3]["parts"][0]["label"] == "1" && sheets[3]["readonlyReason"] == eligibility::PROTECTED);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test] fn broken_sheet_does_not_fail_the_book() {
        let dir = tmp("broken"); let file = dir.join("t.xlsx"); let mut files = workbook_files();
        files.retain(|(n, _)| *n != "xl/worksheets/sheet2.xml"); write_zip(&file, &files);
        let meta = render(&mut Package::open(&file).unwrap(), &mut Out::new(dir.clone())).unwrap();
        assert!(meta["sheets"][1]["notes"][0].as_str().unwrap().contains("解析失败"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
