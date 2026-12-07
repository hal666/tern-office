//! End-to-end synthetic .docx rendering tests.

use super::*;
use serde_json::Value;
use std::{io::{Cursor, Write}, path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
static N: AtomicUsize = AtomicUsize::new(0);
struct Rendered { meta: Value, parts: Vec<Value> }

fn png() -> Vec<u8> { let mut v = Cursor::new(Vec::new()); image::RgbaImage::new(4, 2).write_to(&mut v, image::ImageFormat::Png).unwrap(); v.into_inner() }
fn build(body: &str, extra: &[(&str, &[u8])], rels: &[(&str, &str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("opv-docx-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(dir.join("out/img")).unwrap(); let path = dir.join("t.docx");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap()); let opts = zip::write::SimpleFileOptions::default();
    let mut put = |name: &str, data: &[u8]| { zip.start_file(name, opts).unwrap(); zip.write_all(data).unwrap(); };
    put("_rels/.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#).as_bytes());
    let rel_xml: String = rels.iter().map(|(id, k, t)| format!(r#"<Relationship Id="{id}" Type="{REL}/{k}" Target="{t}"{}/>"#, if t.starts_with("http") { r#" TargetMode="External""# } else { "" })).collect();
    put("word/_rels/document.xml.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rel_xml}</Relationships>"#).as_bytes());
    put("word/document.xml", format!(r#"<w:document {W}><w:body>{body}</w:body></w:document>"#).as_bytes());
    for (name, data) in extra { put(name, data); }
    zip.finish().unwrap(); path
}
fn render_path(path: &std::path::Path, revision: Option<&str>) -> Rendered {
    let dir = path.parent().unwrap().join("out"); let (mut pkg, mut out) = (Package::open(path).unwrap(), Out::new(dir.clone()));
    let meta = render(&mut pkg, &mut out, revision.map(|rev| (path, rev))).unwrap();
    let parts = meta["parts"].as_array().unwrap().iter().map(|p| serde_json::from_str::<Value>(&std::fs::read_to_string(dir.join(format!("{}.json", p["file"].as_str().unwrap()))).unwrap()).unwrap()["node"].clone()).collect();
    Rendered { meta, parts }
}
fn doc(body: &str) -> Rendered { render_path(&build(body, &[], &[]), None) }
fn doc_with(body: &str, extra: &[(&str, &[u8])], rels: &[(&str, &str, &str)]) -> Rendered { render_path(&build(body, extra, rels), None) }
fn walk<'a>(v: &'a Value, f: &mut dyn FnMut(&'a Value)) { f(v); if let Some(c) = v["c"].as_array() { for c in c { walk(c, f); } } }
fn all(v: &Value, pred: impl Fn(&Value) -> bool) -> Vec<&Value> { let mut out = Vec::new(); walk(v, &mut |n| if pred(n) { out.push(n); }); out }
fn tag<'a>(v: &'a Value, t: &'a str) -> Vec<&'a Value> { all(v, |n| n["p"]["tag"] == t) }
fn class(n: &Value) -> Vec<&str> { n["p"]["class"].as_str().unwrap_or("").split_whitespace().collect() }
fn text_of(v: &Value) -> String { let mut s = String::new(); walk(v, &mut |n| if n["k"] != "math" { if let Some(t) = n["p"]["text"].as_str() { s.push_str(t); } }); s }
fn para(style: Option<&str>, inner: &str) -> String { format!("<w:p>{}{inner}</w:p>", style.map(|s| format!(r#"<w:pPr><w:pStyle w:val="{s}"/></w:pPr>"#)).unwrap_or_default()) }
fn run(t: &str) -> String { format!("<w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r>") }

const STYLES: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:color w:val="2F5496"/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="character" w:styleId="Emph"><w:name w:val="Emph"/><w:rPr><w:i/><w:color w:val="FF0000"/></w:rPr></w:style></w:styles>"#;
fn styles_rel() -> [(&'static str, &'static str, &'static str); 1] { [("rId10", "styles", "styles.xml")] }

#[test] fn style_inheritance_reaches_classes_and_outline() {
    let body = format!("{}{}{}", para(Some("Heading1"), &run("Title")), para(None, &format!("<w:r><w:rPr><w:rStyle w:val=\"Emph\"/></w:rPr><w:t>em</w:t></w:r>{}", run(" plain"))), "<w:p><w:pPr><w:jc w:val=\"center\"/><w:ind w:left=\"720\" w:right=\"360\"/><w:spacing w:before=\"300\" w:line=\"360\" w:lineRule=\"auto\"/></w:pPr><w:r><w:t>mid</w:t></w:r></w:p>");
    let r = doc_with(&body, &[("word/styles.xml", STYLES.as_bytes())], &styles_rel()); let ps = tag(&r.parts[0], "p");
    for c in ["b","f32","c124","mt8","mb4"] { assert!(class(ps[0]).contains(&c)); }
    let ec = class(tag(ps[1], "span").into_iter().find(|s| s["p"]["text"] == "em").unwrap()); let d = class(ps[2]);
    assert!((&r.meta["outline"][0]["text"],&r.meta["outline"][0]["level"],&r.meta["outline"][0]["part"]) == (&json!("Title"),&json!(1),&json!(0)) && class(ps[1]).contains(&"f22") && ec.contains(&"i") && ec.contains(&"c700") && ["ac","pl12","pr6","mt10"].iter().all(|c| d.contains(c)) && d.iter().any(|c| c.starts_with("lh3")));
}
#[test] fn indents_hanging_and_first_line_use_spacers() {
    let r = doc("<w:p><w:pPr><w:ind w:firstLine=\"480\"/></w:pPr><w:r><w:t>first</w:t></w:r></w:p><w:p><w:pPr><w:ind w:left=\"720\" w:hanging=\"480\"/></w:pPr><w:r><w:t>hang</w:t></w:r></w:p>"); let ps = tag(&r.parts[0], "p");
    assert!(class(&ps[0]["c"][0]).contains(&"in") && class(&ps[0]["c"][0]).contains(&"w8") && !class(ps[0]).iter().any(|c| c.starts_with("pl")) && class(ps[1]).contains(&"pl12") && class(&ps[1]["c"][0]).contains(&"ml8"));
}
#[test] fn numbered_paragraphs_get_labels() {
    let numbering = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerRoman"/><w:lvlText w:val="%1.%2)"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="&#xF0B7;"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr><w:rPr><w:rFonts w:ascii="Symbol"/></w:rPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#;
    let li = |id: u32, lvl: u8, t: &str| format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr>{}</w:p>", run(t));
    let r = doc_with(&format!("{}{}{}{}{}", li(1,0,"a"),li(1,1,"b"),li(1,1,"c"),li(1,0,"d"),li(2,0,"e")), &[("word/numbering.xml", numbering.as_bytes())], &[("rId11","numbering","numbering.xml")]);
    let labels: Vec<String> = all(&r.parts[0], |n| class(n).contains(&"lbl")).iter().map(|n| n["p"]["text"].as_str().unwrap().trim().into()).collect();
    let first = tag(&r.parts[0], "p")[0];
    assert!(labels == ["1.","1.i)","1.ii)","2.","•"] && class(first).contains(&"pl12") && class(&first["c"][0]).contains(&"ml6") && class(&first["c"][0]).contains(&"w6"));
}
#[test] fn table_spans_merges_and_style_conditions() {
    let styles = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="table" w:styleId="TS"><w:name w:val="TS"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:color="FF0000"/><w:insideH w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val="clear" w:fill="D9E2F3"/></w:tcPr></w:tblStylePr><w:tblStylePr w:type="band2Horz"><w:tcPr><w:shd w:val="clear" w:fill="F2F2F2"/></w:tcPr></w:tblStylePr></w:style></w:styles>"#;
    let cell = |w: u32, extra: &str, t: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>{extra}</w:tcPr><w:p>{}</w:p></w:tc>", run(t));
    let tbl = format!("<w:tbl><w:tblPr><w:tblStyle w:val=\"TS\"/><w:tblLook w:val=\"0420\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"3000\"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}{}</w:tr><w:tr>{}{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
        cell(3000,"<w:gridSpan w:val=\"2\"/>","head"),cell(3000,"","h3"),cell(1500,"<w:vMerge w:val=\"restart\"/>","m"),cell(1500,"","x"),cell(3000,"","y"),cell(1500,"<w:vMerge/>",""),cell(1500,"","p"),cell(3000,"","q"),cell(1500,"<w:vMerge/>",""),cell(1500,"","r"),cell(3000,"","s"));
    let r = doc_with(&tbl, &[("word/styles.xml", styles.as_bytes())], &styles_rel());
    let grid = all(&r.parts[0], |n| class(n).contains(&"dg"))[0]; let cells = grid["c"].as_array().unwrap(); let c = |i: usize| class(&cells[i]);
    assert!(class(grid).contains(&"gt3") && tag(&r.parts[0],"table").is_empty() && tag(&r.parts[0],"td").is_empty() && cells.iter().map(text_of).collect::<Vec<_>>() == ["head","h3","m","x","y","p","q","r","s"] && cells.iter().all(|c| c["p"]["attrs"].is_null()) && c(0).contains(&"gs2") && c(0).contains(&"w50") && c(1).contains(&"w50") && !c(1).iter().any(|k| k.starts_with("gs")) && c(2).contains(&"gr3") && c(2).contains(&"w25") && c(0).contains(&"k667") && tag(&cells[0],"p").iter().any(|p| class(p).contains(&"b")) && c(0).contains(&"bt1") && c(0).iter().any(|k| k.starts_with("bct")) && c(0).contains(&"bb1") && !c(3).contains(&"bt1") && c(3).contains(&"bb1") && c(5).contains(&"k777") && !c(3).contains(&"k777"));
}
#[test] fn shared_edges_come_from_the_neighbour_and_gaps_get_placeholders() {
    let cell = |extra: &str, t: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"1500\" w:type=\"dxa\"/>{extra}</w:tcPr><w:p>{}</w:p></w:tc>", run(t));
    let lo = "<w:tcBorders><w:left w:val=\"single\" w:sz=\"4\"/><w:top w:val=\"single\" w:sz=\"4\"/></w:tcBorders>";
    let cells = all(&doc(&format!("<w:tbl><w:tblGrid><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"1500\"/></w:tblGrid><w:tr>{}{}{}</w:tr><w:tr><w:trPr><w:gridBefore w:val=\"1\"/></w:trPr>{}{}</w:tr></w:tbl>", cell("","a"),cell(lo,"b"),cell("","c"),cell(lo,"d"),cell("","e"))).parts[0], |n| class(n).contains(&"dg"))[0]["c"].as_array().unwrap().clone();
    assert!(cells.iter().map(text_of).collect::<Vec<_>>() == ["a","b","c","","d","e"] && class(&cells[3]).contains(&"w25") && class(&cells[0]).contains(&"br1") && !class(&cells[1]).contains(&"bl1") && class(&cells[1]).contains(&"bt1") && class(&cells[4]).contains(&"bl1") && class(&cells[1]).contains(&"bb1"));
}
#[test] fn field_results_are_shown_and_instructions_hidden() {
    let r = doc("<w:p><w:r><w:t>See </w:t></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> HYPERLINK \"https://example.com/a\" </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>the site</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r><w:r><w:t> page </w:t></w:r><w:fldSimple w:instr=\" PAGE \"><w:r><w:t>7</w:t></w:r></w:fldSimple><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> TOC \\o </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>cached</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>hidden</w:t></w:r><w:del w:id=\"1\"><w:r><w:delText>deleted</w:delText></w:r></w:del><w:ins w:id=\"2\"><w:r><w:t>inserted</w:t></w:r></w:ins></w:p>");
    let (t, link) = (text_of(&r.parts[0]), all(&r.parts[0], |n| n["p"]["href"] == "https://example.com/a"));
    assert!(t == "See the site page 7cachedinserted" && !t.contains("HYPERLINK") && !t.contains("TOC") && !t.contains("deleted") && !t.contains("hidden") && (link.len(), &link[0]["p"]["text"]) == (1, &json!("the site")));
}
#[test] fn hyperlink_elements_carry_external_urls_only() {
    let r = doc_with("<w:p><w:hyperlink r:id=\"rId40\"><w:r><w:t>ext</w:t></w:r></w:hyperlink><w:hyperlink w:anchor=\"bm\"><w:r><w:t>inner</w:t></w:r></w:hyperlink></w:p>", &[], &[("rId40","hyperlink","https://example.com/z")]);
    let links = all(&r.parts[0], |n| n["p"]["href"].is_string());
    assert_eq!((links.len(), &links[0]["p"]["href"], class(links[0]).contains(&"lnk"), text_of(&r.parts[0])), (1, &json!("https://example.com/z"), true, "extinner".into()));
}
#[test] fn math_runs_breaks_tabs_and_symbols() {
    let r = doc("<w:p><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t><w:br/><w:t>c</w:t><w:noBreakHyphen/><w:sym w:font=\"Wingdings\" w:char=\"F0FC\"/></w:r><m:oMath><m:f><m:num><m:r><m:t>1</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath></w:p><w:p><m:oMathPara><m:oMath><m:sSup><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup></m:oMath></m:oMathPara></w:p>");
    let maths = all(&r.parts[0], |n| n["k"] == "math");
    assert_eq!((text_of(tag(&r.parts[0],"p")[0]), maths.len(), &maths[0]["p"]["text"], &maths[0]["p"]["display"], &maths[1]["p"]["text"], &maths[1]["p"]["display"]), ("a\tb\nc\u{2011}✓".into(), 2, &json!("\\frac{1}{2}"), &json!(false), &json!("{x}^{2}"), &json!(true)));
}
#[test] fn page_breaks_split_paragraphs() {
    let r = doc("<w:p><w:r><w:t>before</w:t></w:r><w:r><w:br w:type=\"page\"/></w:r><w:r><w:t>after</w:t></w:r></w:p><w:p><w:r><w:br w:type=\"page\"/></w:r></w:p><w:p><w:r><w:t>end</w:t></w:r></w:p>");
    assert_eq!(r.parts[0]["c"][0]["c"].as_array().unwrap().iter().map(|n| if class(n).contains(&"pbr") { "pbr".into() } else { text_of(n) }).collect::<Vec<String>>(), ["before","pbr","after","pbr","end"]);
}
#[test] fn pictures_text_boxes_and_placeholders() {
    let png = png();
    let drawing = |inner: &str| format!("<w:r><w:drawing><wp:inline><wp:extent cx=\"952500\" cy=\"476250\"/><wp:docPr id=\"1\" name=\"p\" descr=\"alt text\"/><a:graphic><a:graphicData>{inner}</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>");
    let alt = "<w:r><mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice Requires=\"wps\"><w:drawing><wp:anchor><wp:extent cx=\"1905000\" cy=\"476250\"/><a:graphic><a:graphicData><wps:wsp xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wps:txbx><w:txbxContent><w:p><w:r><w:t>in the box</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict/></mc:Fallback></mc:AlternateContent></w:r>";
    let body = format!("<w:p>{}{}{}{}{}</w:p>", drawing("<pic:pic><pic:blipFill><a:blip r:embed=\"rId20\"/></pic:blipFill></pic:pic>"), drawing("<pic:pic><pic:blipFill><a:blip r:embed=\"rId21\"/></pic:blipFill></pic:pic>"), drawing("<c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"/>"), alt, run(" tail"));
    let r = doc_with(&body, &[("word/media/image1.png",&png),("word/media/image2.emf",&[1,0,0,0,0,0,0,0])], &[("rId20","image","media/image1.png"),("rId21","image","media/image2.emf")]);
    let (imgs, notes): (_, Vec<&str>) = (all(&r.parts[0], |n| n["k"] == "image"), r.meta["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect());
    assert!((imgs.len(),&imgs[0]["p"]["w"],&imgs[0]["p"]["h"],&imgs[0]["p"]["alt"]) == (1,&json!(100.0),&json!(50.0),&json!("alt text")) && (all(&r.parts[0],|n| class(n).contains(&"ph")).len(), all(&r.parts[0],|n| class(n).contains(&"tbx")).len()) == (2,1) && text_of(all(&r.parts[0],|n| class(n).contains(&"tbx"))[0]) == "in the box" && !text_of(tag(&r.parts[0],"p")[0]).contains("in the box") && notes.iter().any(|n| n.contains("EMF")) && notes.iter().any(|n| n.contains("图表")));
}
#[test] fn header_footer_and_footnotes() {
    let hdr = r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>HEADER</w:t></w:r></w:p></w:hdr>"#;
    let ftr = r#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>FOOTER </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#;
    let notes = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> note one</w:t></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:t>note two</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let core = r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>My Title</dc:title></cp:coreProperties>"#;
    let r = doc_with("<w:p><w:r><w:t>Body</w:t></w:r><w:r><w:footnoteReference w:id=\"2\"/></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r></w:p><w:sectPr><w:headerReference w:type=\"default\" r:id=\"rId30\"/><w:footerReference w:type=\"default\" r:id=\"rId31\"/><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:left=\"1800\" w:right=\"1800\" w:top=\"1440\" w:bottom=\"720\"/></w:sectPr>", &[("word/header1.xml",hdr.as_bytes()),("word/footer1.xml",ftr.as_bytes()),("word/footnotes.xml",notes.as_bytes()),("docProps/core.xml",core.as_bytes())], &[("rId30","header","header1.xml"),("rId31","footer","footer1.xml"),("rId32","footnotes","footnotes.xml")]);
    let root = &r.parts[0]; let pg = &root["c"][0]; let kids = pg["c"].as_array().unwrap(); let nd = all(root, |n| class(n).contains(&"notes"));
    let body_p = tag(root, "p").into_iter().find(|p| text_of(p).starts_with("Body")).unwrap();
    assert!(r.meta["title"] == "My Title" && ["pg","mw204","pl24","pr24","pt24","pb12"].iter().all(|k| class(pg).contains(k)) && class(&kids[0]).contains(&"hf") && text_of(&kids[0]) == "HEADER" && class(&kids[1]).contains(&"hfr") && class(kids.last().unwrap()).contains(&"hf") && text_of(kids.last().unwrap()) == "FOOTER 1" && nd.len() == 1 && text_of(nd[0]).starts_with("1 note two") && text_of(nd[0]).contains("2  note one") && all(body_p, |n| class(n).contains(&"sup")).iter().map(|n| n["p"]["text"].as_str().unwrap()).collect::<String>() == "12");
}
#[test] fn sections_with_different_pages_start_new_pg() {
    let r = doc("<w:p><w:r><w:t>one</w:t></w:r></w:p><w:p><w:pPr><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:left=\"1440\" w:right=\"1440\" w:top=\"1440\" w:bottom=\"1440\"/></w:sectPr></w:pPr><w:r><w:t>two</w:t></w:r></w:p><w:p><w:r><w:t>three</w:t></w:r></w:p><w:sectPr><w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/><w:pgMar w:left=\"1440\" w:right=\"1440\" w:top=\"1440\" w:bottom=\"1440\"/></w:sectPr>"); let pgs = all(&r.parts[0], |n| class(n).contains(&"pg"));
    assert!(pgs.len() == 2 && class(pgs[0]).contains(&"mw198") && class(pgs[1]).contains(&"mw281") && tag(pgs[0], "p").len() == 2);
}
fn piece(weight: usize, brk: bool, heading: u8) -> Piece { Piece { weight, brk, heading } }
#[test] fn split_prefers_headings_and_breaks_in_the_tail() {
    let mut p: Vec<Piece> = (0..8).map(|_| piece(10,false,0)).collect(); p.push(piece(10,false,1)); p.extend((0..3).map(|_| piece(10,false,0)));
    let r = split(&p, 100); assert_eq!((r[0], r[1].0, r.last().unwrap().1), ((0,8), 8, p.len()));
    let mut p = vec![piece(10,false,0),piece(10,false,0),piece(10,false,0),piece(10,false,2)]; p.extend((0..10).map(|_| piece(10,false,0))); assert_eq!(split(&p, 100)[0], (0,10));
    let mut p: Vec<Piece> = (0..8).map(|_| piece(10,false,0)).collect(); p.push(piece(5,true,0)); p.extend((0..6).map(|_| piece(10,false,0))); assert_eq!(split(&p, 100)[0], (0,9));
    let r = split(&[piece(10,false,0),piece(500,false,0),piece(10,false,0)], 100);
    assert!(r.first().unwrap().0 == 0 && r.last().unwrap().1 == 3 && r.windows(2).all(|w| w[0].1 == w[1].0) && split(&[], 100).is_empty());
}
#[test] fn outline_reuses_edit_identity_and_targets_first_text_after_page_breaks() {
    let types = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let ppr = r#"<w:pPr><w:outlineLvl w:val="1"/></w:pPr>"#;
    let path = build(&format!(r#"<w:p>{ppr}{}</w:p><w:p>{ppr}<w:r><w:br w:type="page"/><w:br w:type="page"/><w:t>重复</w:t><w:br w:type="page"/><w:t>尾</w:t></w:r></w:p>"#, run("重复")), &[("[Content_Types].xml", types)], &[]);
    let rev = crate::revision(&path).unwrap(); let r = render_path(&path, Some(&rev)); let outline = r.meta["outline"].as_array().unwrap();
    let (first, second) = (outline[0]["key"].as_str().unwrap(), outline[1]["key"].as_str().unwrap());
    let (ed, sp) = (all(&r.parts[0], |n| n["p"]["key"] == first), all(&r.parts[0], |n| n["p"]["key"] == second));
    let off: usize = first.strip_prefix("wp").unwrap().parse().unwrap();
    assert!(outline.len() == 2 && ed.len() == 1 && ed[0]["p"]["actions"]["dblclick"] == "word-edit" && crate::edit::word::inspect(&path, serde_json::from_value(json!({"revision":rev,"paragraph":off})).unwrap()).unwrap() == "重复" && sp.len() == 1 && text_of(sp[0]) == "重复" && sp[0]["p"]["actions"].is_null());
}
#[test] fn big_documents_are_split_into_parts_with_outline() {
    let mut body = String::from("<w:sdt><w:sdtContent>");
    for ch in 0..90 { body.push_str(&para(Some("Heading1"), &run(&format!("Chapter {}", ch % 3)))); for i in 0..60 { body.push_str(&para(None, &run(&format!("Paragraph {ch}.{i} with some words in it to make a line.")))); } }
    body.push_str(r#"</w:sdtContent></w:sdt><w:sectPr><w:headerReference w:type="default" r:id="h"/></w:sectPr>"#);
    let header = format!("<w:hdr {W}>{}</w:hdr>", para(Some("Heading1"), &run("Chapter 0")));
    let r = doc_with(&body, &[("word/styles.xml",STYLES.as_bytes()),("word/header.xml",header.as_bytes())], &[styles_rel()[0],("h","header","header.xml")]);
    let (parts, outline) = (r.meta["parts"].as_array().unwrap(), r.meta["outline"].as_array().unwrap());
    assert!(parts.len() >= 2 && parts[0]["label"] == "1" && parts[1]["label"] == "2" && outline.len() == 90);
    for p in &r.parts { let mut n = 0; walk(p, &mut |_| n += 1); assert!(n <= 6000); }
    let targets: Vec<_> = r.parts.iter().enumerate().flat_map(|(part, root)| all(root, |n| n["p"]["key"].is_string()).into_iter().map(move |n| (part, n))).collect();
    assert_eq!(targets.len(), outline.len());
    let mut seen = std::collections::HashSet::new();
    for ((part, node), item) in targets.into_iter().zip(outline) { let key = item["key"].as_str().unwrap(); assert!(seen.insert(key) && item["part"] == part && node["p"]["key"] == key && item["text"] == text_of(node) && node["p"]["actions"].is_null()); }
    let ps: Vec<u64> = outline.iter().map(|o| o["part"].as_u64().unwrap()).collect();
    assert!(ps.windows(2).all(|w| w[0] <= w[1]) && *ps.last().unwrap() as usize == parts.len() - 1);
    for part in r.parts.iter().skip(1) { assert!(text_of(tag(&part["c"][0], "p")[0]).starts_with("Chapter")); }
}
#[test] fn huge_tables_are_cut_between_rows() {
    let rows: String = (0..1500).map(|i| format!("<w:tr><w:tc><w:p>{}</w:p></w:tc><w:tc><w:p>{}</w:p></w:tc></w:tr>", run(&format!("a{i}")), run("b"))).collect();
    let r = doc(&format!("<w:tbl><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid>{rows}</w:tbl>"));
    assert!(r.parts.len() >= 2 && r.parts.iter().map(|p| tag(p, "p").len()).sum::<usize>() == 3000);
    for p in &r.parts { let mut n = 0; walk(p, &mut |_| n += 1); assert!(n <= 6000); }
}
#[test] fn empty_document_and_empty_paragraph() { assert!(doc("").parts.len() == 1 && text_of(&doc("<w:p/>").parts[0]) == "\u{00A0}"); }
