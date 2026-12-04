use super::*;
use calamine::{Data, Reader, Xlsx};
use std::{fs::{self,File}, io::Read, path::PathBuf, sync::atomic::{AtomicU64,Ordering}};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static N: AtomicU64=AtomicU64::new(0);
        loop {
            let dir=std::env::temp_dir().join(format!("tern-office-save-test-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed)));
            match fs::create_dir(&dir) {Ok(())=>return Self(dir),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>panic!("{e}")}
        }
    }
}
impl Drop for Folder { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
fn change(sheet:&str,row:u32,col:u32,text:&str)->Change { Change {sheet:sheet.into(),row,col,text:text.into()} }
fn request(path:&Path,dest:Option<&Path>,changes:Vec<Change>)->Save { Save {revision:crate::revision(path).unwrap(),destination:dest.map(|p|p.to_str().unwrap().to_owned()),changes} }
fn raw(path:&Path,name:&str,row:u32,col:u32)->Res<String> {inspect(path, Inspect { revision:crate::revision(path)?,sheet:name.into(),row,col })}
fn part(path:&Path,name:&str)->String {
    let mut zip=ZipArchive::new(File::open(path).unwrap()).unwrap(); let mut s=String::new(); zip.by_name(name).unwrap().read_to_string(&mut s).unwrap(); s
}
const SAMPLE:&[u8]=include_bytes!("../../../tests/fixtures/sample.xlsx");

#[test]
fn legacy_html_inspect_uses_source_ordinals_and_validates_the_tail() {
    let dir=Folder::new(); let path=dir.0.join("report.doc");
    let inspect=|token:&str,paragraph| word::inspect(&path,word::Inspect{revision:token.into(),paragraph});
    let text="<HTML><head><meta charset='gbk'></HEAD><body><P></p><table><tr><td></td><td><b>港湾</B> &amp; 水</td></tr></table><script>not a paragraph</script><p>最后</p></body></HTML>";
    let (bytes,_,err)=encoding_rs::GBK.encode(text); assert!(!err); fs::write(&path,bytes).unwrap();
    let rev=crate::revision(&path).unwrap();
    for (i,expected) in ["","","港湾 & 水","最后"].into_iter().enumerate() {assert_eq!(inspect(&rev,i).unwrap(),expected);}
    assert!(inspect(&rev,4).is_err());
    fs::write(&path,"<p>changed</p>").unwrap();
    assert!(inspect(&rev,0).is_err());
    for tail in ["<td title='truncated", "<p>bad &#xFFFF;</p>", "<!--unclosed"] {
        fs::write(&path,format!("<p>valid first</p>{tail}")).unwrap();
        assert!(inspect(&crate::revision(&path).unwrap(),0).is_err(),"{tail}");
    }
}

#[test]
fn original_sample_reopens_with_typed_values_style_and_unchanged_members() {
    let dir=Folder::new(); let path=dir.0.join("input.xlsx"); let dest=dir.0.join("编辑.xlsx");
    fs::write(&path,SAMPLE).unwrap();
    assert_eq!(raw(&path,"数据",2,5).unwrap(),"6");
    let label=" =1<&> \n标识";
    save(&path,request(&path,Some(&dest),vec![change("数据",4,2,label),change("数据",2,5,"5.27E+2"),change("数据",3,6,"00123"),change("数据",2,2,"")])).unwrap();
    assert_eq!(fs::read(&path).unwrap(),SAMPLE);
    let mut independent:Xlsx<_>=calamine::open_workbook(&dest).unwrap();
    let cells=independent.worksheet_range("数据").unwrap();
    assert_eq!(cells.get_value((3,1)),Some(&Data::String(label.into())));
    assert_eq!(cells.get_value((1,4)),Some(&Data::Float(527.0)));
    assert_eq!(cells.get_value((2,5)),Some(&Data::String("00123".into())));
    assert_eq!(cells.get_value((1,1)),Some(&Data::Empty));
    drop(independent);
    let before=part(&path,"xl/worksheets/sheet1.xml"); let after=part(&dest,"xl/worksheets/sheet1.xml");
    let style=|s:&str|xml(s).unwrap().descendants().find(|n|is(*n,"c") && n.attribute("r")==Some("B4")).unwrap().attribute("s").unwrap().to_owned();
    assert_eq!(style(&before),style(&after));
    let wb=part(&dest,"xl/workbook.xml"); assert_eq!(only(xml(&wb).unwrap().root_element(),"calcPr").unwrap().attribute("fullCalcOnLoad"),Some("1"));
    let mut original=ZipArchive::new(File::open(&path).unwrap()).unwrap();
    let mut edited=ZipArchive::new(File::open(&dest).unwrap()).unwrap();
    assert_eq!(original.len(),edited.len());
    for i in 0..original.len() {
        let mut f=original.by_index_raw(i).unwrap(); let name=f.name().unwrap().into_owned();
        if matches!(name.as_str(),"xl/workbook.xml"|"xl/worksheets/sheet1.xml") {continue;}
        let mut a=Vec::new();let mut b=Vec::new();f.read_to_end(&mut a).unwrap();
        let j=edited.index_for_name(&name).unwrap();edited.by_index_raw(j).unwrap().read_to_end(&mut b).unwrap();assert_eq!(a,b,"{name}");
    }
}

// Deliberately nonstandard workbook/sheet locations and qualified names: an editor
// cannot derive the part from sheetId, the display order or an assumed xl/ folder.
fn fixture(path:&Path,book_extra:&str,sheet_extra:&str,addon:Option<(&str,&str)>) {
    let mut z=ZipWriter::new(File::create(path).unwrap());
    let mut entry=|name:&str,s:&str| {z.start_file(name,SimpleFileOptions::default()).unwrap();z.write_all(s.as_bytes()).unwrap();};
    let ct="http://schemas.openxmlformats.org/package/2006/content-types";
    let rel="http://schemas.openxmlformats.org/package/2006/relationships";
    entry("[Content_Types].xml",&format!(r#"<Types xmlns="{ct}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/mix/wb.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/cells/7.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/mix/text.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#));
    entry("_rels/.rels",&format!(r#"<Relationships xmlns="{rel}"><Relationship Id="a" Type="{R}/officeDocument" Target="mix/wb.xml"/></Relationships>"#));
    entry("mix/_rels/wb.xml.rels",&format!(r#"<Relationships xmlns="{rel}"><Relationship Id="x" Type="{R}/worksheet" Target="../cells/7.xml"/><Relationship Id="s" Type="{R}/sharedStrings" Target="text.xml"/></Relationships>"#));
    entry("mix/wb.xml",&format!(r#"<x:workbook xmlns:x="{X}" xmlns:r="{R}">{book_extra}<x:sheets><x:sheet name="S" r:id="x" sheetId="42"/></x:sheets><x:extLst/></x:workbook>"#));
    entry("mix/text.xml",&format!(r#"<sst xmlns="{X}" count="3" uniqueCount="2"><si><t>_x005F_x0041_</t></si><si><r><t>rich</t></r></si></sst>"#));
    entry("cells/7.xml",&format!(r#"<x:worksheet xmlns:x="{X}"><x:dimension ref="A1:G4"/><x:sheetData><x:row r="1"><x:c r="A1" t="s"><x:v>0</x:v></x:c><x:c r="B1" t="s"><x:v>0</x:v></x:c><x:c r="C1" t="s"><x:v>1</x:v></x:c><x:c r="D1"><x:f t="shared" si="1" ref="D1:D3">A1</x:f><x:v>1</x:v></x:c><x:c r="E1"><x:f t="array" ref="E1:F2">A1</x:f><x:v>1</x:v></x:c></x:row><x:row r="2"/><x:row r="3"><x:c r="D3"><x:f t="shared" si="1"/></x:c></x:row></x:sheetData>{sheet_extra}</x:worksheet>"#));
    if let Some((n,s))=addon {entry(n,s);}
    z.finish().unwrap();
}
#[test]
fn shared_string_copy_on_write_blank_gaps_and_escaped_text() {
    let dir=Folder::new();let path=dir.0.join("book.xlsx");fixture(&path,"","",None);
    assert_eq!(raw(&path,"S",1,1).unwrap(),"_x0041_");
    let text="费用 &<\r\n_x0041_𠮷";
    save(&path,request(&path,None,vec![change("S",1,1,text),change("S",2,1,"98765432101234567"),change("S",2,3,"12.5"),change("S",1,7,"x")])).unwrap();
    assert_eq!(raw(&path,"S",1,1).unwrap(),text);
    assert_eq!(raw(&path,"S",1,2).unwrap(),"_x0041_");
    let s=part(&path,"cells/7.xml");let d=xml(&s).unwrap();
    let cell=|a:&str|d.descendants().find(|n|is(*n,"c") && n.attribute("r")==Some(a)).unwrap();
    assert_eq!(cell("A1").attribute("t"),Some("inlineStr"));
    assert_eq!(cell("A2").attribute("t"),Some("inlineStr"));
    assert_eq!(only(cell("C2"),"v").unwrap().text(),Some("12.5"));
    let sst=part(&path,"mix/text.xml");assert!(xml(&sst).unwrap().root_element().attribute("count").is_none());
    let wb=part(&path,"mix/wb.xml");let d=xml(&wb).unwrap();assert!(only(d.root_element(),"calcPr").unwrap()<only(d.root_element(),"extLst").unwrap());
}
#[test]
fn special_ranges_and_rich_cells_reject_whole_batch_without_writing() {
    let dir=Folder::new();let path=dir.0.join("book.xlsx");fixture(&path,"",r#"<x:mergeCells><x:mergeCell ref="A3:B3"/></x:mergeCells>"#,None);
    let original=fs::read(&path).unwrap();
    assert!(save(&path,request(&path,None,vec![change("S",1,1,"=SUM(1,2)")])).unwrap_err().contains("公式"));
    for (r,c) in [(1,3),(1,4),(2,4),(3,4),(2,6),(3,1),(3,2),(4,1)] {
        assert!(raw(&path,"S",r,c).is_err());
        assert!(save(&path,request(&path,None,vec![change("S",1,1,"lost"),change("S",r,c,"9")])).is_err());
    }
    assert_eq!(fs::read(&path).unwrap(),original);
    fixture(&path,"","<x:sheetProtection sheet=\"1\"/>",None);assert!(raw(&path,"S",1,1).is_err());
    fixture(&path,"<x:workbookProtection lockStructure=\"true\"/>","",None);assert!(eligible(&path).is_err());
    fixture(&path,"","",Some(("_xmlsignatures/sig1.xml","<signed/>")));assert!(eligible(&path).is_err());
    fixture(&path,"","",Some(("xl/vbaProject.bin","macro")));assert!(eligible(&path).is_err());
    fs::write(&path,include_bytes!("../../../tests/fixtures/sample.docx")).unwrap();assert!(eligible(&path).is_err());
}
#[test]
fn stale_and_save_as_collision_leave_both_destinations_untouched() {
    let dir=Folder::new();let path=dir.0.join("book.xlsx");let dest=dir.0.join("copy.xlsx");fixture(&path,"","",None);
    let before=request(&path,None,vec![change("S",1,1,"wrong version")]);
    fixture(&path,"<x:workbookPr/>","",None);let bytes=fs::read(&path).unwrap();
    assert!(save(&path,before).unwrap_err().contains("已更改"));
    fs::write(&dest,b"owned").unwrap();
    assert!(save(&path,request(&path,Some(&dest),vec![])).is_err());
    assert_eq!(fs::read(&dest).unwrap(),b"owned");assert_eq!(fs::read(&path).unwrap(),bytes);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(),2,"failed transactions should not leave locks/temps");
    let clean=dir.0.join("clean.xlsx");
    save(&path,request(&path,Some(&clean),vec![])).unwrap();
    assert_eq!(fs::read(clean).unwrap(),bytes);
}

// UTF-8 BOM, an alternate namespace prefix and an unconventional settings relationship.
// These are valid inputs for which byte offsets or hardcoded settings paths can go wrong.
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
fn word_fixture(path:&Path,body:&str,settings:&str,types:&str,rels:&str) {
    let mut z=ZipWriter::new(File::create(path).unwrap());
    let mut entry=|name:&str,s:&str| {z.start_file(name,SimpleFileOptions::default()).unwrap();z.write_all(s.as_bytes()).unwrap();};
    let ct="http://schemas.openxmlformats.org/package/2006/content-types";
    let pkg="http://schemas.openxmlformats.org/package/2006/relationships";
    entry("[Content_Types].xml",&format!(r#"<Types xmlns="{ct}"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/options/prefs.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>{types}</Types>"#));
    entry("_rels/.rels",&format!(r#"<Relationships xmlns="{pkg}"><Relationship Id="a" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>"#));
    entry("word/_rels/document.xml.rels",&format!(r#"<Relationships xmlns="{pkg}"><Relationship Id="x" Type="{R}/settings" Target="../options/prefs.xml"/>{rels}</Relationships>"#));
    entry("options/prefs.xml",&format!(r#"<q:settings xmlns:q="{W}">{settings}</q:settings>"#));
    entry("word/document.xml",&format!("\u{feff}<?xml version='1.0' encoding='UTF-8'?><q:document xmlns:q='{W}'><q:body>{body}</q:body></q:document>"));
    entry("unrelated.xml","<!-- Preserve both this exact data and its ZIP member. --><extra/>");
    z.finish().unwrap();
}
fn word_keys(path:&Path)->Vec<usize> {
    let s=part(path,"word/document.xml"); let d=xml(s.trim_start_matches('\u{feff}')).unwrap();
    d.descendants().filter(|n|n.has_tag_name((W,"p"))).map(|n|n.range().start).collect()
}
fn inspect_word(path:&Path,key:usize)->Res<String> {
    word::inspect(path,serde_json::from_value(serde_json::json!({"revision":crate::revision(path)?,"paragraph":key})).unwrap())
}
fn word_save(path:&Path,dest:Option<&Path>,changes:&[(usize,&str)])->word::Save {
    let changes: Vec<_>=changes.iter().map(|(key,text)| serde_json::json!({"paragraph":key,"text":text})).collect();
    serde_json::from_value(serde_json::json!({"revision":crate::revision(path).unwrap(),"destination":dest,"changes":changes})).unwrap()
}
#[test]
fn word_rich_runs_table_cells_and_empty_paragraphs_roundtrip_without_rewriting_neighbors() {
    let dir=Folder::new(); let path=dir.0.join("正文.docx"); let dest=dir.0.join("new.DOCX");
    let left="<q:r><q:t xml:space='preserve'>起点&#x20;</q:t></q:r>";
    let right="<q:r><q:rPr><q:i/></q:rPr><q:t xml:space='preserve'> 末𐐀</q:t></q:r>";
    let heading=format!("<q:p q:rsidR='00112233'><q:pPr><q:pStyle q:val='Heading1'/></q:pPr>{left}<q:r><q:rPr><q:b/></q:rPr><q:t>中间</q:t></q:r>{right}</q:p>");
    let tail="<q:p><q:r><q:t>untouched &amp; exact</q:t></q:r></q:p>";
    word_fixture(&path,&format!("{heading}<q:tbl><q:tr><q:tc><q:p><q:r><q:rPr><q:u/></q:rPr></q:r></q:p></q:tc></q:tr></q:tbl><q:p/>{tail}"),"","","");
    let keys=word_keys(&path); let before=fs::read(&path).unwrap();
    assert_eq!(inspect_word(&path,keys[0]).unwrap(),"起点 中间 末𐐀");
    assert!(inspect_word(&path,keys[0]+3).is_err()); // selector is BOM-less, never implicitly adjusted
    word::save(&path,word_save(&path,Some(&dest),&[(keys[0],"起点 新<&\t\r\n行 末𐐀"),(keys[1]," 表内 "),(keys[2],"新段")])).unwrap();
    assert_eq!(fs::read(&path).unwrap(),before); assert_eq!(part(&path,"unrelated.xml"),part(&dest,"unrelated.xml"));
    let result=part(&dest,"word/document.xml"); assert!(result.starts_with('\u{feff}'));
    for raw in [left,right,tail] {assert!(result.contains(raw));}
    let d=xml(result.trim_start_matches('\u{feff}')).unwrap();
    let bold=d.descendants().find(|n|n.has_tag_name((W,"b"))).unwrap().parent_element().unwrap().parent_element().unwrap();
    assert!(children(bold).any(|n|n.has_tag_name((W,"tab")))); assert!(children(bold).any(|n|n.has_tag_name((W,"br"))));
    assert_eq!(children(bold).filter(|n|n.has_tag_name((W,"t"))).filter_map(|n|n.text()).collect::<String>(),"新<&行");
    let after=word_keys(&dest);
    for (key,text) in after.iter().zip(["起点 新<&\t\n行 末𐐀"," 表内 ","新段","untouched & exact"]) { assert_eq!(inspect_word(&dest,*key).unwrap(),text); }
    let stale=word_save(&dest,None,&[(after[0],"old snapshot")]);
    word::save(&dest,word_save(&dest,None,&[(after[0],"")])).unwrap();
    assert_eq!(inspect_word(&dest,after[0]).unwrap(),"");
    assert!(word::save(&dest,stale).is_err());
    assert!(word::save(&path,word_save(&path,Some(&dest),&[])).is_err());
    assert!(word::save(&path,word_save(&path,Some(&dir.0.join("copy.xlsx")),&[])).is_err());
}
#[test]
fn word_rejects_special_selectors_atomically_but_keeps_unrelated_plain_text_editable() {
    let dir=Folder::new(); let path=dir.0.join("ranges.docx");
    let body=r#"<q:p><q:r><q:t>safe</q:t></q:r></q:p>
        <q:p><q:r><q:fldChar q:fldCharType="begin"/></q:r></q:p><q:p><q:r><q:t>computed result</q:t></q:r></q:p><q:p><q:r><q:fldChar q:fldCharType="end"/></q:r></q:p>
        <q:bookmarkStart q:id="0" q:name="marked"/><q:p><q:r><q:t>marked</q:t></q:r></q:p><q:bookmarkEnd q:id="0"/>
        <q:sdt><q:sdtPr><q:lock q:val="sdtContentLocked"/></q:sdtPr><q:sdtContent><q:p/></q:sdtContent></q:sdt>
        <q:tbl><q:tr><q:tc><q:tcPr><q:vMerge/></q:tcPr><q:p/></q:tc></q:tr></q:tbl>
        <q:p><q:r><q:drawing/></q:r></q:p><q:p><q:r><q:br q:type="page"/></q:r></q:p>"#;
    word_fixture(&path,body,"","",""); let keys=word_keys(&path); let original=fs::read(&path).unwrap();
    assert_eq!(inspect_word(&path,keys[0]).unwrap(),"safe");
    for &k in &keys[1..] {
        assert!(inspect_word(&path,k).is_err());
        assert!(word::save(&path,word_save(&path,None,&[(keys[0],"oops"),(k,"unsafe")])).is_err());
    }
    assert_eq!(fs::read(&path).unwrap(),original);
    for (b,setting,ct,rel) in [
        (body,"<q:documentProtection q:edit='readOnly' q:enforcement='1'/>","",""),
        (body,"<q:writeProtection q:recommended='1'/>","",""),
        (body,"<q:trackRevisions/>","",""),
        ("<q:p/><q:ins><q:p/></q:ins>","","",""),
        (body,"","<Override PartName='/unrelated.xml' ContentType='application/vnd.ms-office.vbaProject'/>",""),
        (body,"","","<Relationship Id='sig' Type='http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin' Target='../unrelated.xml'/>")
    ] {
        word_fixture(&path,b,setting,ct,rel);
        assert!(word::preview_body(&path).and_then(|text|word::editable_body(&text).map(|_|())).is_err());
        let protected=fs::read(&path).unwrap();
        assert!(word::save(&path,word_save(&path,None,&[(word_keys(&path)[0],"no")])).is_err());
        assert_eq!(fs::read(&path).unwrap(),protected);
    }
}

#[test]
fn word_edits_wps_documents_with_explicitly_disabled_protection_without_removing_the_setting() {
    let dir = Folder::new();
    let path = dir.0.join("wps.docx");
    let settings = "<q:documentProtection q:enforcement='0'/>";
    let cursor = "<q:bookmarkStart q:id='0' q:name='_GoBack'/><q:bookmarkEnd q:id='0'/>";
    word_fixture(&path, &format!("<q:p>{cursor}<q:r><q:t>初稿</q:t></q:r></q:p>"), settings, "", "");
    let key = word_keys(&path)[0];
    assert_eq!(inspect_word(&path, key).unwrap(), "初稿");
    let before = part(&path, "options/prefs.xml");
    word::save(&path, word_save(&path, None, &[(key, "已核对")])).unwrap();
    assert_eq!(inspect_word(&path, key).unwrap(), "已核对");
    assert_eq!(part(&path, "options/prefs.xml"), before);
    assert!(part(&path, "word/document.xml").contains(cursor));
}
