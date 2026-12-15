//! Read-only Office Open XML excerpts. No extraction to disk, relationship
//! fetching, macros, HTML or formula evaluation.
use super::{ReadResult, MAX_LINES, TEXT_LIMIT};
use roxmltree::{Document, Node, ParsingOptions};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const BAD: &str = "无法读取文档，请检查文件是否加密或损坏";
const LARGE: &str = "文档结构过大，请下载后查看";
const XML_LIMIT: usize = 4 * 1024 * 1024;
const PARTS: usize = 64;
struct Package<'a> {
    files: ZipArchive<Cursor<&'a [u8]>>,
    remaining: usize,
}
impl<'a> Package<'a> {
    fn open(bytes: &'a [u8]) -> ReadResult<Self> {
        // Bound the number of entries before the ZIP parser reserves the
        // central directory. ZIP64 is unnecessary at preview sizes.
        let pos = bytes
            .windows(4)
            .rposition(|s| s == b"PK\x05\x06")
            .ok_or(BAD)?;
        let end = bytes.get(pos..pos + 22).ok_or(BAD)?;
        if pos >= 20 && &bytes[pos - 20..pos - 16] == b"PK\x06\x07"
            || end[8..12]
                .as_chunks::<2>()
                .0
                .iter()
                .any(|n| u16::from_le_bytes(*n) > 4096)
        {
            return Err(LARGE);
        }
        let files = ZipArchive::new(Cursor::new(bytes)).map_err(|_| BAD)?;
        Ok(Self {
            files,
            remaining: XML_LIMIT * 2,
        })
    }
    fn read(&mut self, name: &str) -> ReadResult<String> {
        let file = self.files.by_name(name).map_err(|_| BAD)?;
        let budget = self.remaining.min(XML_LIMIT);
        if file.size() > budget as u64 {
            return Err(LARGE);
        }
        let mut s = String::new();
        file.take(budget as u64 + 1)
            .read_to_string(&mut s)
            .map_err(|_| BAD)?;
        if s.len() > budget {
            return Err(LARGE);
        }
        self.remaining -= s.len();
        Ok(s)
    }
    fn parts(&self, prefix: &str) -> Vec<(u32, String)> {
        let mut list: Vec<_> = self
            .files
            .file_names()
            .filter_map(|path| {
                let n = path
                    .strip_prefix(prefix)?
                    .strip_suffix(".xml")?
                    .parse::<u32>()
                    .ok()?;
                Some((n, path.to_owned()))
            })
            .collect();
        list.sort_unstable();
        list
    }
}
fn parse(s: &str) -> ReadResult<Document<'_>> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 80_000,
        ..Default::default()
    };
    Document::parse_with_options(s, options).map_err(|_| BAD)
}
#[derive(Default)]
struct Excerpt {
    text: String,
    lines: usize,
    truncated: bool,
}
impl Excerpt {
    fn add(&mut self, s: &str) {
        if self.truncated {
            return;
        }
        for c in s.chars() {
            if self.text.len() + c.len_utf8() > TEXT_LIMIT as usize || self.lines >= MAX_LINES {
                self.truncated = true;
                return;
            }
            if c == '\n' {
                self.lines += 1;
            }
            self.text.push(c);
        }
    }
    fn paragraphs(&mut self, doc: &Document<'_>) {
        self.visit(doc.root_element(), 0);
    }
    fn visit(&mut self, n: Node<'_, '_>, depth: u32) {
        if depth > 96 {
            self.truncated = true;
            return;
        }
        match n.tag_name().name() {
            "t" => self.add(n.text().unwrap_or("")),
            "tab" => self.add("    "),
            "br" | "cr" => self.add("\n"),
            "del" | "instrText" | "pPr" | "rPr" => return,
            _ => {
                for child in n.children().filter(Node::is_element) {
                    if self.truncated {
                        return;
                    }
                    self.visit(child, depth + 1);
                }
            }
        }
        match n.tag_name().name() {
            "p" if !n.parent().is_some_and(|p| p.has_tag_name("tc")) => self.add("\n"),
            "p" if n
                .next_sibling_element()
                .is_some_and(|p| p.has_tag_name("p")) =>
            {
                self.add("  ")
            }
            "tc" if n
                .next_sibling_element()
                .is_some_and(|p| p.has_tag_name("tc")) =>
            {
                self.add("  │  ")
            }
            "tr" => self.add("\n"),
            _ => (),
        }
    }
}
fn cell_text(n: Node<'_, '_>) -> String {
    n.descendants()
        .filter(|c| c.has_tag_name("t"))
        .filter_map(|c| c.text())
        .collect()
}

fn sheets(zip: &mut Package<'_>, out: &mut Excerpt) -> ReadResult<()> {
    let mut strings = Vec::new();
    if zip.files.file_names().any(|n| n == "xl/sharedStrings.xml") {
        let xml = zip.read("xl/sharedStrings.xml")?;
        let doc = parse(&xml)?;
        strings = doc
            .root_element()
            .children()
            .filter(|n| n.has_tag_name("si"))
            .map(cell_text)
            .collect();
    }
    let parts = zip.parts("xl/worksheets/sheet");
    if parts.is_empty() {
        return Err(BAD);
    }
    for (i, (number, name)) in parts.iter().enumerate() {
        if out.truncated || i >= PARTS {
            out.truncated = true;
            break;
        }
        let xml = zip.read(name)?;
        let doc = parse(&xml)?;
        out.add(&format!("工作表 {number}\n"));
        for row in doc.descendants().filter(|n| n.has_tag_name("row")) {
            if out.truncated {
                break;
            }
            let mut col = 0;
            for cell in row.children().filter(|n| n.has_tag_name("c")) {
                if out.truncated {
                    break;
                }
                let index = cell
                    .attribute("r")
                    .unwrap_or("")
                    .bytes()
                    .take(3)
                    .take_while(u8::is_ascii_uppercase)
                    .fold(0usize, |a, c| a * 26 + usize::from(c - b'A' + 1))
                    .max(col + 1);
                if col != 0 {
                    out.add("  │  ");
                }
                if index > col + 1 {
                    out.add("…  │  ");
                }
                col = index;
                let value = cell
                    .children()
                    .find(|n| n.has_tag_name("v"))
                    .and_then(|n| n.text())
                    .unwrap_or("");
                match cell.attribute("t") {
                    Some("s") => out.add(
                        value
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| strings.get(i))
                            .map(String::as_str)
                            .unwrap_or(""),
                    ),
                    Some("inlineStr") => out.add(&cell_text(cell)),
                    Some("b") => out.add(if value == "1" { "TRUE" } else { "FALSE" }),
                    _ => out.add(value),
                }
            }
            out.add("\n");
        }
        out.add("\n");
    }
    Ok(())
}
pub(super) fn read(bytes: &[u8], format: &str) -> ReadResult<(String, String)> {
    let mut zip = Package::open(bytes)?;
    let mut out = Excerpt::default();
    let label = match format {
        "docx" => {
            let xml = zip.read("word/document.xml")?;
            let doc = parse(&xml)?;
            if !doc.root_element().has_tag_name("document") {
                return Err(BAD);
            }
            out.paragraphs(&doc);
            "DOCX  ·  正文与表格文字"
        }
        "pptx" => {
            let parts = zip.parts("ppt/slides/slide");
            if parts.is_empty() {
                return Err(BAD);
            }
            for (i, (number, name)) in parts.iter().enumerate() {
                if out.truncated || i >= PARTS {
                    out.truncated = true;
                    break;
                }
                let xml = zip.read(name)?;
                out.add(&format!("幻灯片 {number}\n"));
                out.paragraphs(&parse(&xml)?);
                out.add("\n");
            }
            "PPTX  ·  幻灯片文字"
        }
        "xlsx" => {
            sheets(&mut zip, &mut out)?;
            "XLSX  ·  单元格内容"
        }
        _ => return Err(BAD),
    };
    if out.text.trim().is_empty() {
        return Err("未找到可预览的文字");
    }
    let tail = if out.truncated {
        "  ·  仅显示部分内容"
    } else {
        ""
    };
    Ok((out.text, format!("{label}{tail}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn package(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            w.start_file(*name, zip::write::FileOptions::default())
                .unwrap();
            w.write_all(text.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
    #[test]
    fn paragraphs_tables_and_entities() {
        let doc = package(&[(
            "word/document.xml",
            r#"<w:document xmlns:w="urn:test"><w:p><w:t>第一</w:t><w:t>行 &amp; 2</w:t><w:br/><w:t>下一行</w:t></w:p><w:tr><w:tc><w:p><w:t>A</w:t></w:p></w:tc><w:tc><w:p><w:t>B</w:t></w:p></w:tc></w:tr></w:document>"#,
        )]);
        assert_eq!(
            read(&doc, "docx").unwrap().0,
            "第一行 & 2\n下一行\nA  │  B\n"
        );
    }
    #[test]
    fn slides_sheets_and_cached_values() {
        let slides = package(&[
            ("ppt/slides/slide10.xml", "<p><t>last</t></p>"),
            ("ppt/slides/slide2.xml", "<p><t>first</t></p>"),
        ]);
        assert!(read(&slides, "pptx")
            .unwrap()
            .0
            .starts_with("幻灯片 2\nfirst"));
        let sheet = package(&[
            ("xl/sharedStrings.xml", "<sst><si><t>名称</t></si></sst>"),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><row><c t="s"><v>0</v></c><c r="B1"><f>1+1</f><v>2</v></c></row></worksheet>"#,
            ),
        ]);
        assert!(read(&sheet, "xlsx").unwrap().0.contains("名称  │  2"));
    }
    #[test]
    fn rejects_malformed_documents_entities_and_large_parts() {
        for xml in [
            "<!DOCTYPE document [<!ENTITY x 'abc'>]><document><t>&x;</t></document>",
            "<broken>",
            &"x".repeat(XML_LIMIT + 1),
        ] {
            assert!(read(&package(&[("word/document.xml", xml)]), "docx").is_err());
        }
        assert!(read(b"not a zip", "docx").is_err());
    }
}
