use super::*;
use calamine::{Data, Reader, Xlsx};
use std::{fs::{self, File}, io::Read, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!("tern-office-save-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            match fs::create_dir(&dir) { Ok(()) => return Self(dir), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue, Err(e) => panic!("{e}") }
        }
    }
}
impl Drop for Folder { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
fn chg(sheet: &str, row: u32, col: u32, text: &str) -> Change { Change { sheet: sheet.into(), row, col, text: text.into() } }
fn req(path: &Path, dest: Option<&Path>, changes: Vec<Change>) -> Save { Save { revision: crate::revision(path).unwrap(), destination: dest.map(|p| p.to_str().unwrap().into()), changes } }
fn raw(path: &Path, name: &str, row: u32, col: u32) -> Res<String> { inspect(path, Inspect { revision: crate::revision(path)?, sheet: name.into(), row, col }) }
fn part(path: &Path, name: &str) -> String { let mut s = String::new(); ZipArchive::new(File::open(path).unwrap()).unwrap().by_name(name).unwrap().read_to_string(&mut s).unwrap(); s }
const SAMPLE: &[u8] = include_bytes!("../../../tests/fixtures/sample.xlsx");

#[test]
fn legacy_html_inspect_uses_source_ordinals_and_validates_the_tail() {
    let dir = Folder::new(); let path = dir.0.join("report.doc");
    let insp = |tok: &str, paragraph| word::inspect(&path, word::Inspect { revision: tok.into(), paragraph });
    let (bytes, _, err) = encoding_rs::GBK.encode("<HTML><head><meta charset='gbk'></HEAD><body><P></p><table><tr><td></td><td><b>港湾</B> &amp; 水</td></tr></table><script>not a paragraph</script><p>最后</p></body></HTML>");
    assert!(!err); fs::write(&path, bytes).unwrap();
    let rev = crate::revision(&path).unwrap();
    for (i, exp) in ["", "", "港湾 & 水", "最后"].into_iter().enumerate() { assert_eq!(insp(&rev, i).unwrap(), exp); }
    assert!(insp(&rev, 4).is_err());
    fs::write(&path, "<p>changed</p>").unwrap(); assert!(insp(&rev, 0).is_err());
    for tail in ["<td title='truncated", "<p>bad &#xFFFF;</p>", "<!--unclosed"] {
        fs::write(&path, format!("<p>valid first</p>{tail}")).unwrap();
        assert!(insp(&crate::revision(&path).unwrap(), 0).is_err(), "{tail}");
    }
}

#[test]
fn original_sample_reopens_with_typed_values_style_and_unchanged_members() {
    let dir = Folder::new(); let (path, dest) = (dir.0.join("input.xlsx"), dir.0.join("编辑.xlsx"));
    fs::write(&path, SAMPLE).unwrap(); assert_eq!(raw(&path, "数据", 2, 5).unwrap(), "6");
    let label = " =1<&> \n标识";
    save(&path, req(&path, Some(&dest), vec![chg("数据", 4, 2, label), chg("数据", 2, 5, "5.27E+2"), chg("数据", 3, 6, "00123"), chg("数据", 2, 2, "")])).unwrap();
    assert_eq!(fs::read(&path).unwrap(), SAMPLE);
    {
        let mut ind: Xlsx<_> = calamine::open_workbook(&dest).unwrap();
        let cells = ind.worksheet_range("数据").unwrap();
        assert_eq!((cells.get_value((3, 1)), cells.get_value((1, 4)), cells.get_value((2, 5)), cells.get_value((1, 1))),
            (Some(&Data::String(label.into())), Some(&Data::Float(527.0)), Some(&Data::String("00123".into())), Some(&Data::Empty)));
    }
    let style = |s: &str| xml(s).unwrap().descendants().find(|n| is(*n, "c") && n.attribute("r") == Some("B4")).unwrap().attribute("s").unwrap().to_owned();
    assert_eq!(style(&part(&path, "xl/worksheets/sheet1.xml")), style(&part(&dest, "xl/worksheets/sheet1.xml")));
    assert_eq!(only(xml(&part(&dest, "xl/workbook.xml")).unwrap().root_element(), "calcPr").unwrap().attribute("fullCalcOnLoad"), Some("1"));
    let (mut orig, mut ed) = (ZipArchive::new(File::open(&path).unwrap()).unwrap(), ZipArchive::new(File::open(&dest).unwrap()).unwrap());
    assert_eq!(orig.len(), ed.len());
    for i in 0..orig.len() {
        let mut f = orig.by_index_raw(i).unwrap(); let name = f.name().unwrap().into_owned();
        if matches!(name.as_str(), "xl/workbook.xml" | "xl/worksheets/sheet1.xml") { continue; }
        let (mut a, mut b) = (Vec::new(), Vec::new()); f.read_to_end(&mut a).unwrap();
        let j = ed.index_for_name(&name).unwrap(); ed.by_index_raw(j).unwrap().read_to_end(&mut b).unwrap(); assert_eq!(a, b, "{name}");
    }
}

fn fixture(path: &Path, book_extra: &str, sheet_extra: &str, addon: Option<(&str, &str)>) {
    let mut z = ZipWriter::new(File::create(path).unwrap());
    let mut put = |n: &str, s: &str| { z.start_file(n, SimpleFileOptions::default()).unwrap(); z.write_all(s.as_bytes()).unwrap(); };
    let (ct, rel) = ("http://schemas.openxmlformats.org/package/2006/content-types", "http://schemas.openxmlformats.org/package/2006/relationships");
    put("[Content_Types].xml", &format!(r#"<Types xmlns="{ct}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/mix/wb.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/cells/7.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/mix/text.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#));
    put("_rels/.rels", &format!(r#"<Relationships xmlns="{rel}"><Relationship Id="a" Type="{R}/officeDocument" Target="mix/wb.xml"/></Relationships>"#));
    put("mix/_rels/wb.xml.rels", &format!(r#"<Relationships xmlns="{rel}"><Relationship Id="x" Type="{R}/worksheet" Target="../cells/7.xml"/><Relationship Id="s" Type="{R}/sharedStrings" Target="text.xml"/></Relationships>"#));
    put("mix/wb.xml", &format!(r#"<x:workbook xmlns:x="{X}" xmlns:r="{R}">{book_extra}<x:sheets><x:sheet name="S" r:id="x" sheetId="42"/></x:sheets><x:extLst/></x:workbook>"#));
    put("mix/text.xml", &format!(r#"<sst xmlns="{X}" count="3" uniqueCount="2"><si><t>_x005F_x0041_</t></si><si><r><t>rich</t></r></si></sst>"#));
    put("cells/7.xml", &format!(r#"<x:worksheet xmlns:x="{X}"><x:dimension ref="A1:G4"/><x:sheetData><x:row r="1"><x:c r="A1" t="s"><x:v>0</x:v></x:c><x:c r="B1" t="s"><x:v>0</x:v></x:c><x:c r="C1" t="s"><x:v>1</x:v></x:c><x:c r="D1"><x:f t="shared" si="1" ref="D1:D3">A1</x:f><x:v>1</x:v></x:c><x:c r="E1"><x:f t="array" ref="E1:F2">A1</x:f><x:v>1</x:v></x:c></x:row><x:row r="2"/><x:row r="3"><x:c r="D3"><x:f t="shared" si="1"/></x:c></x:row></x:sheetData>{sheet_extra}</x:worksheet>"#));
    if let Some((n, s)) = addon { put(n, s); }
    z.finish().unwrap();
}

#[test]
fn shared_string_copy_on_write_blank_gaps_and_escaped_text() {
    let dir = Folder::new(); let path = dir.0.join("book.xlsx"); fixture(&path, "", "", None);
    assert_eq!(raw(&path, "S", 1, 1).unwrap(), "_x0041_");
    let text = "费用 &<\r\n_x0041_𠮷";
    save(&path, req(&path, None, vec![chg("S", 1, 1, text), chg("S", 2, 1, "98765432101234567"), chg("S", 2, 3, "12.5"), chg("S", 1, 7, "x")])).unwrap();
    assert_eq!((raw(&path, "S", 1, 1).unwrap(), raw(&path, "S", 1, 2).unwrap()), (text.into(), "_x0041_".into()));
    let s = part(&path, "cells/7.xml"); let d = xml(&s).unwrap();
    let cell = |a: &str| d.descendants().find(|n| is(*n, "c") && n.attribute("r") == Some(a)).unwrap();
    assert_eq!((cell("A1").attribute("t"), cell("A2").attribute("t"), only(cell("C2"), "v").unwrap().text()), (Some("inlineStr"), Some("inlineStr"), Some("12.5")));
    assert!(xml(&part(&path, "mix/text.xml")).unwrap().root_element().attribute("count").is_none());
    let wb = part(&path, "mix/wb.xml"); let d = xml(&wb).unwrap();
    assert!(only(d.root_element(), "calcPr").unwrap() < only(d.root_element(), "extLst").unwrap());
}

#[test]
fn special_ranges_and_rich_cells_reject_whole_batch_without_writing() {
    let dir = Folder::new(); let path = dir.0.join("book.xlsx"); fixture(&path, "", r#"<x:mergeCells><x:mergeCell ref="A3:B3"/></x:mergeCells>"#, None);
    let original = fs::read(&path).unwrap();
    assert!(save(&path, req(&path, None, vec![chg("S", 1, 1, "=SUM(1,2)")])).unwrap_err().contains("公式"));
    for (r, c) in [(1, 3), (1, 4), (2, 4), (3, 4), (2, 6), (3, 1), (3, 2), (4, 1)] {
        assert!(raw(&path, "S", r, c).is_err() && save(&path, req(&path, None, vec![chg("S", 1, 1, "lost"), chg("S", r, c, "9")])).is_err());
    }
    assert_eq!(fs::read(&path).unwrap(), original);
    fixture(&path, "", "<x:sheetProtection sheet=\"1\"/>", None); assert!(raw(&path, "S", 1, 1).is_err());
    fixture(&path, "<x:workbookProtection lockStructure=\"true\"/>", "", None); assert!(eligible(&path).is_err());
    fixture(&path, "", "", Some(("_xmlsignatures/sig1.xml", "<signed/>"))); assert!(eligible(&path).is_err());
    fixture(&path, "", "", Some(("xl/vbaProject.bin", "macro"))); assert!(eligible(&path).is_err());
    fs::write(&path, include_bytes!("../../../tests/fixtures/sample.docx")).unwrap(); assert!(eligible(&path).is_err());
}

#[test]
fn stale_and_save_as_collision_leave_both_destinations_untouched() {
    let dir = Folder::new(); let (path, dest) = (dir.0.join("book.xlsx"), dir.0.join("copy.xlsx")); fixture(&path, "", "", None);
    let before = req(&path, None, vec![chg("S", 1, 1, "wrong version")]);
    fixture(&path, "<x:workbookPr/>", "", None); let bytes = fs::read(&path).unwrap();
    assert!(save(&path, before).unwrap_err().contains("已更改"));
    fs::write(&dest, b"owned").unwrap();
    assert!(save(&path, req(&path, Some(&dest), vec![])).is_err());
    assert_eq!((fs::read(&dest).unwrap(), fs::read(&path).unwrap(), fs::read_dir(&dir.0).unwrap().count()), (b"owned".to_vec(), bytes.clone(), 2));
    let clean = dir.0.join("clean.xlsx");
    save(&path, req(&path, Some(&clean), vec![])).unwrap(); assert_eq!(fs::read(clean).unwrap(), bytes);
}

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
fn word_fixture(path: &Path, body: &str, settings: &str, types: &str, rels: &str) {
    let mut z = ZipWriter::new(File::create(path).unwrap());
    let mut put = |n: &str, s: &str| { z.start_file(n, SimpleFileOptions::default()).unwrap(); z.write_all(s.as_bytes()).unwrap(); };
    let (ct, pkg) = ("http://schemas.openxmlformats.org/package/2006/content-types", "http://schemas.openxmlformats.org/package/2006/relationships");
    put("[Content_Types].xml", &format!(r#"<Types xmlns="{ct}"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/options/prefs.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>{types}</Types>"#));
    put("_rels/.rels", &format!(r#"<Relationships xmlns="{pkg}"><Relationship Id="a" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>"#));
    put("word/_rels/document.xml.rels", &format!(r#"<Relationships xmlns="{pkg}"><Relationship Id="x" Type="{R}/settings" Target="../options/prefs.xml"/>{rels}</Relationships>"#));
    put("options/prefs.xml", &format!(r#"<q:settings xmlns:q="{W}">{settings}</q:settings>"#));
    put("word/document.xml", &format!("\u{feff}<?xml version='1.0' encoding='UTF-8'?><q:document xmlns:q='{W}'><q:body>{body}</q:body></q:document>"));
    put("unrelated.xml", "<!-- Preserve both this exact data and its ZIP member. --><extra/>");
    z.finish().unwrap();
}
fn word_keys(path: &Path) -> Vec<usize> {
    let s = part(path, "word/document.xml");
    xml(s.trim_start_matches('\u{feff}')).unwrap().descendants().filter(|n| n.has_tag_name((W, "p"))).map(|n| n.range().start).collect()
}
fn inspect_word(path: &Path, paragraph: usize) -> Res<String> { word::inspect(path, word::Inspect { revision: crate::revision(path)?, paragraph }) }
fn word_save(path: &Path, dest: Option<&Path>, changes: &[(usize, &str)]) -> word::Save {
    word::Save { revision: crate::revision(path).unwrap(), destination: dest.map(|p| p.to_str().unwrap().into()), changes: changes.iter().map(|&(paragraph, text)| word::Change { paragraph, text: text.into() }).collect() }
}

#[test]
fn word_rich_runs_table_cells_and_empty_paragraphs_roundtrip_without_rewriting_neighbors() {
    let dir = Folder::new(); let (path, dest) = (dir.0.join("正文.docx"), dir.0.join("new.DOCX"));
    let (left, right, tail) = ("<q:r><q:t xml:space='preserve'>起点&#x20;</q:t></q:r>", "<q:r><q:rPr><q:i/></q:rPr><q:t xml:space='preserve'> 末𐐀</q:t></q:r>", "<q:p><q:r><q:t>untouched &amp; exact</q:t></q:r></q:p>");
    let heading = format!("<q:p q:rsidR='00112233'><q:pPr><q:pStyle q:val='Heading1'/></q:pPr>{left}<q:r><q:rPr><q:b/></q:rPr><q:t>中间</q:t></q:r>{right}</q:p>");
    word_fixture(&path, &format!("{heading}<q:tbl><q:tr><q:tc><q:p><q:r><q:rPr><q:u/></q:rPr></q:r></q:p></q:tc></q:tr></q:tbl><q:p/>{tail}"), "", "", "");
    let (keys, before) = (word_keys(&path), fs::read(&path).unwrap());
    assert!(inspect_word(&path, keys[0]).unwrap() == "起点 中间 末𐐀" && inspect_word(&path, keys[0] + 3).is_err());
    word::save(&path, word_save(&path, Some(&dest), &[(keys[0], "起点 新<&\t\r\n行 末𐐀"), (keys[1], " 表内 "), (keys[2], "新段")])).unwrap();
    assert!(fs::read(&path).unwrap() == before && part(&path, "unrelated.xml") == part(&dest, "unrelated.xml"));
    let result = part(&dest, "word/document.xml"); assert!(result.starts_with('\u{feff}') && [left, right, tail].iter().all(|r| result.contains(r)));
    let d = xml(result.trim_start_matches('\u{feff}')).unwrap();
    let bold = d.descendants().find(|n| n.has_tag_name((W, "b"))).unwrap().parent_element().unwrap().parent_element().unwrap();
    assert!(children(bold).any(|n| n.has_tag_name((W, "tab"))) && children(bold).any(|n| n.has_tag_name((W, "br"))) && children(bold).filter(|n| n.has_tag_name((W, "t"))).filter_map(|n| n.text()).collect::<String>() == "新<&行");
    let after = word_keys(&dest);
    for (k, txt) in after.iter().zip(["起点 新<&\t\n行 末𐐀", " 表内 ", "新段", "untouched & exact"]) { assert_eq!(inspect_word(&dest, *k).unwrap(), txt); }
    let stale = word_save(&dest, None, &[(after[0], "old snapshot")]);
    word::save(&dest, word_save(&dest, None, &[(after[0], "")])).unwrap();
    assert!(inspect_word(&dest, after[0]).unwrap().is_empty() && word::save(&dest, stale).is_err() && word::save(&path, word_save(&path, Some(&dest), &[])).is_err() && word::save(&path, word_save(&path, Some(&dir.0.join("copy.xlsx")), &[])).is_err());
}

#[test]
fn word_rejects_special_selectors_atomically_but_keeps_unrelated_plain_text_editable() {
    let dir = Folder::new(); let path = dir.0.join("ranges.docx");
    let body = r#"<q:p><q:r><q:t>safe</q:t></q:r></q:p><q:p><q:r><q:fldChar q:fldCharType="begin"/></q:r></q:p><q:p><q:r><q:t>computed result</q:t></q:r></q:p><q:p><q:r><q:fldChar q:fldCharType="end"/></q:r></q:p><q:bookmarkStart q:id="0" q:name="marked"/><q:p><q:r><q:t>marked</q:t></q:r></q:p><q:bookmarkEnd q:id="0"/><q:sdt><q:sdtPr><q:lock q:val="sdtContentLocked"/></q:sdtPr><q:sdtContent><q:p/></q:sdtContent></q:sdt><q:tbl><q:tr><q:tc><q:tcPr><q:vMerge/></q:tcPr><q:p/></q:tc></q:tr></q:tbl><q:p><q:r><q:drawing/></q:r></q:p><q:p><q:r><q:br q:type="page"/></q:r></q:p>"#;
    word_fixture(&path, body, "", "", ""); let (keys, original) = (word_keys(&path), fs::read(&path).unwrap());
    assert_eq!(inspect_word(&path, keys[0]).unwrap(), "safe");
    for &k in &keys[1..] { assert!(inspect_word(&path, k).is_err() && word::save(&path, word_save(&path, None, &[(keys[0], "oops"), (k, "unsafe")])).is_err()); }
    assert_eq!(fs::read(&path).unwrap(), original);
    for (b, s, ct, rel) in [
        (body, "<q:documentProtection q:edit='readOnly' q:enforcement='1'/>", "", ""), (body, "<q:writeProtection q:recommended='1'/>", "", ""),
        (body, "<q:trackRevisions/>", "", ""), ("<q:p/><q:ins><q:p/></q:ins>", "", "", ""),
        (body, "", "<Override PartName='/unrelated.xml' ContentType='application/vnd.ms-office.vbaProject'/>", ""),
        (body, "", "", "<Relationship Id='sig' Type='http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin' Target='../unrelated.xml'/>"),
    ] {
        word_fixture(&path, b, s, ct, rel);
        assert!(word::preview_body(&path).and_then(|t| word::editable_body(&t).map(|_| ())).is_err());
        let prot = fs::read(&path).unwrap();
        assert!(word::save(&path, word_save(&path, None, &[(word_keys(&path)[0], "no")])).is_err() && fs::read(&path).unwrap() == prot);
    }
}

#[test]
fn word_edits_wps_documents_with_explicitly_disabled_protection_without_removing_the_setting() {
    let dir = Folder::new(); let path = dir.0.join("wps.docx");
    let cursor = "<q:bookmarkStart q:id='0' q:name='_GoBack'/><q:bookmarkEnd q:id='0'/>";
    word_fixture(&path, &format!("<q:p>{cursor}<q:r><q:t>初稿</q:t></q:r></q:p>"), "<q:documentProtection q:enforcement='0'/>", "", "");
    let (key, before) = (word_keys(&path)[0], part(&path, "options/prefs.xml"));
    assert_eq!(inspect_word(&path, key).unwrap(), "初稿");
    word::save(&path, word_save(&path, None, &[(key, "已核对")])).unwrap();
    assert!(inspect_word(&path, key).unwrap() == "已核对" && part(&path, "options/prefs.xml") == before && part(&path, "word/document.xml").contains(cursor));
}
