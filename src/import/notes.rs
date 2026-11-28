//! Typed notes from other apps: Evernote (.enex), Google Keep (Google Takeout), Word (.docx),
//! OpenDocument (.odt), Markdown, plain text and HTML. They become text on pages; checklists stay
//! checklists, headings stay headings.

use super::xml::{self, El, Node};
use crate::zip;

/// Base64 (pictures inside Evernote and Xournal++ files); line breaks and spaces are ignored.
pub fn b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD_PAD_INDIFFERENT.decode(clean.as_bytes()).ok()
}

/// Text in whatever encoding a text file is in: UTF-8 (with or without a BOM), UTF-16, or the
/// Windows encoding older notes use.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    let utf16 = |b: &[u8], le: bool| {
        let units: Vec<u16> = b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(b, true);
    }
    if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(b, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes
            .iter()
            .map(|&b| match b {
                0x80 => '\u{20ac}',
                0x85 => '\u{2026}',
                0x91 => '\u{2018}',
                0x92 => '\u{2019}',
                0x93 => '\u{201c}',
                0x94 => '\u{201d}',
                0x95 => '\u{2022}',
                0x96 => '\u{2013}',
                0x97 => '\u{2014}',
                b => b as char,
            })
            .collect(),
    }
}

// ------------------------------------------------------------------ Markdown

/// Markdown made readable as plain text: headings, lists and checkboxes stay (Pen Notes shows them),
/// emphasis marks go, links show their address, front matter and code fences are dropped.
pub fn markdown(s: &str) -> String {
    let s = s.replace("\r\n", "\n");
    let mut lines: Vec<&str> = s.split('\n').collect();
    // YAML front matter ("---" … "---") at the top.
    if lines.first().is_some_and(|l| l.trim() == "---") {
        if let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---" || l.trim() == "...") {
            lines.drain(..end + 2);
        }
    }
    let mut out = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            continue;
        }
        // Table rules ("|---|:--:|") and plain rules ("---", "***").
        if t.starts_with('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
            continue;
        }
        if t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_')) {
            out.push("\u{2014}\u{2014}\u{2014}".to_owned());
            continue;
        }
        let mut l = line.to_owned();
        if let Some(rest) = t.strip_prefix("####") {
            l = format!("### {}", rest.trim_start_matches('#').trim());
        }
        if let Some(rest) = t.strip_prefix("> ") {
            l = rest.to_owned();
        }
        if t.starts_with('|') {
            l = t.trim_matches('|').split('|').map(str::trim).collect::<Vec<_>>().join("  |  ");
        }
        out.push(inline_markdown(&l));
    }
    xml::tidy_text(&out.join("\n"))
}

/// "**bold**", "`code`", "[text](address)" and "![picture](file)" in one line.
fn inline_markdown(line: &str) -> String {
    let mut s = String::with_capacity(line.len());
    let b = line;
    let mut i = 0;
    let mut code = false;
    // Where a single "*" or "_" closes an emphasis opened earlier on the line.
    let mut closers: Vec<usize> = Vec::new();
    while i < b.len() {
        let rest = &b[i..];
        // `code` keeps its text exactly as written.
        if rest.starts_with('`') {
            code = !code;
            i += 1;
            continue;
        }
        if code {
            let ch = rest.chars().next().unwrap();
            s.push(ch);
            i += ch.len_utf8();
            continue;
        }
        // Pictures: their description, if any.
        if rest.starts_with("![") {
            if let Some((text, _, len)) = link(&rest[1..]) {
                s.push_str(text);
                i += 1 + len;
                continue;
            }
        }
        if rest.starts_with('[') && !rest.starts_with("[ ]") && !rest.starts_with("[x]") && !rest.starts_with("[X]") {
            if let Some((text, url, len)) = link(rest) {
                if text == url || url.is_empty() {
                    s.push_str(text);
                } else if text.is_empty() {
                    s.push_str(url);
                } else {
                    s.push_str(&format!("{text} ({url})"));
                }
                i += len;
                continue;
            }
        }
        if rest.starts_with("**") || rest.starts_with("__") || rest.starts_with("~~") {
            i += 2;
            continue;
        }
        if closers.contains(&i) {
            i += 1;
            continue;
        }
        if let Some(end) = emphasis_end(b, i) {
            closers.push(end);
            i += 1;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        s.push(ch);
        i += ch.len_utf8();
    }
    s
}

/// If a single "*" or "_" at `i` opens an emphasis ("*ways*", "_really_") that closes later on
/// the same line, where it closes. "2 * 3", "snake_case" and list bullets are left alone.
fn emphasis_end(line: &str, i: usize) -> Option<usize> {
    let b = line.as_bytes();
    let m = *b.get(i)?;
    if m != b'*' && m != b'_' {
        return None;
    }
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    match line[i + 1..].chars().next() {
        Some(c) if !c.is_whitespace() && c != m as char => {}
        _ => return None,
    }
    if m == b'_' && word(line[..i].chars().next_back()) {
        return None;
    }
    let mut j = i + 2;
    while j < b.len() {
        if b[j] == m {
            if b.get(j + 1) == Some(&m) {
                j += 2;
                continue;
            }
            let before = line[..j].chars().next_back();
            if !before.is_some_and(char::is_whitespace) && !(m == b'_' && word(line[j + 1..].chars().next())) {
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

/// "[text](url)" at the start of `s`: (text, url, length).
fn link(s: &str) -> Option<(&str, &str, usize)> {
    let close = s.find("](")?;
    let text = &s[1..close];
    if text.contains('\n') {
        return None;
    }
    let end = s[close + 2..].find(')')? + close + 2;
    let url = s[close + 2..end].split_whitespace().next().unwrap_or("");
    Some((text, url, end + 1))
}

// ------------------------------------------------------------------ HTML

/// The page's title (if any) and its text.
pub fn html(bytes: &[u8]) -> (Option<String>, String) {
    let s = decode_text(bytes);
    let lower = s.to_lowercase();
    let title = lower.find("<title").and_then(|i| {
        let start = i + lower[i..].find('>')? + 1;
        let end = start + lower[start..].find("</title")?;
        Some(xml::html_to_text(&s[start..end]))
    });
    (title.filter(|t| !t.trim().is_empty()), xml::html_to_text(&s))
}

// ------------------------------------------------------------------ Evernote

pub struct EnexNote {
    pub title: String,
    pub text: String,
    /// (file name, type, contents)
    pub attachments: Vec<(String, String, Vec<u8>)>,
}

/// The notes of an Evernote export (.enex): title, text and attachments.
pub fn enex(bytes: &[u8]) -> Result<Vec<EnexNote>, String> {
    let root = xml::parse(bytes)?;
    if root.name != "en-export" {
        return Err("This isn't an Evernote export (.enex).".into());
    }
    let mut out = Vec::new();
    for note in root.elements().filter(|e| e.name == "note") {
        let title = note.child("title").map(|t| t.text()).unwrap_or_default().trim().to_owned();
        let content = note.child("content").map(|c| c.text()).unwrap_or_default();
        let text = xml::html_to_text(&content);
        let mut attachments = Vec::new();
        for r in note.elements().filter(|e| e.name == "resource") {
            let mime = r.child("mime").map(|m| m.text().trim().to_owned()).unwrap_or_default();
            let name = r.child("resource-attributes").and_then(|a| a.child("file-name")).map(|f| f.text().trim().to_owned()).unwrap_or_default();
            if let Some(data) = r.child("data").and_then(|d| b64(&d.text())) {
                attachments.push((name, mime, data));
            }
        }
        out.push(EnexNote { title, text, attachments });
    }
    Ok(out)
}

// ------------------------------------------------------------------ Google Keep

pub struct KeepNote {
    pub title: String,
    pub text: String,
    /// Checklist items: (text, ticked).
    pub list: Vec<(String, bool)>,
    pub labels: Vec<String>,
    /// When it was last changed (microseconds since 1970).
    pub edited: i64,
    /// Pictures and recordings, by file name (next to the note in the export).
    pub attachments: Vec<String>,
    pub trashed: bool,
}

impl KeepNote {
    pub fn as_text(&self) -> String {
        let mut s = String::new();
        if !self.title.trim().is_empty() {
            s.push_str("# ");
            s.push_str(self.title.trim());
            s.push_str("\n\n");
        }
        if !self.text.trim().is_empty() {
            s.push_str(self.text.trim());
            s.push('\n');
        }
        for (t, done) in &self.list {
            s.push_str(if *done { "[x] " } else { "[ ] " });
            s.push_str(t.trim());
            s.push('\n');
        }
        let s = s.trim_end().to_owned();
        if s.is_empty() { "(empty note)".to_owned() } else { s }
    }
}

/// A note of a Google Keep export (Google Takeout), or None if the JSON is something else.
pub fn keep_note(bytes: &[u8]) -> Option<KeepNote> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let o = v.as_object()?;
    let is_keep = (o.contains_key("textContent") || o.contains_key("listContent")) && (o.contains_key("userEditedTimestampUsec") || o.contains_key("isTrashed"));
    if !is_keep {
        return None;
    }
    let s = |k: &str| o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    let list = o
        .get("listContent")
        .and_then(|l| l.as_array())
        .map(|a| a.iter().map(|i| (i.get("text").and_then(|t| t.as_str()).unwrap_or("").to_owned(), i.get("isChecked").and_then(|c| c.as_bool()).unwrap_or(false))).collect())
        .unwrap_or_default();
    let labels = o
        .get("labels")
        .and_then(|l| l.as_array())
        .map(|a| a.iter().filter_map(|l| l.get("name").and_then(|n| n.as_str()).map(str::to_owned)).collect())
        .unwrap_or_default();
    let attachments = o
        .get("attachments")
        .and_then(|l| l.as_array())
        .map(|a| {
            a.iter()
                .filter(|x| x.get("mimetype").and_then(|m| m.as_str()).is_none_or(|m| m.starts_with("image/")))
                .filter_map(|x| x.get("filePath").and_then(|f| f.as_str()).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Some(KeepNote {
        title: s("title"),
        text: s("textContent"),
        list,
        labels,
        edited: o.get("userEditedTimestampUsec").and_then(|t| t.as_i64()).unwrap_or(0),
        attachments,
        trashed: o.get("isTrashed").and_then(|t| t.as_bool()).unwrap_or(false),
    })
}

// ------------------------------------------------------------------ Word and OpenDocument

fn pictures_in(a: &mut zip::Archive, folder: &str) -> Vec<Vec<u8>> {
    let idx: Vec<usize> = a
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name.starts_with(folder) && matches!(super::extension(&e.name).as_str(), "png" | "jpg" | "jpeg"))
        .map(|(i, _)| i)
        .collect();
    idx.into_iter().filter_map(|i| a.read(i).ok()).collect()
}

/// The text of a Word document (headings and lists kept) and its pictures.
pub fn docx(bytes: Vec<u8>) -> Result<(String, Vec<Vec<u8>>), String> {
    let mut a = zip::Archive::from_bytes(bytes).map_err(|_| "This Word file is damaged.".to_owned())?;
    let i = a.find("word/document.xml").ok_or("This isn't a Word document.")?;
    let doc = xml::parse(&a.read(i)?)?;
    let body = doc.child("body").ok_or("The document is empty.")?;
    let mut out = String::new();
    docx_block(body, &mut out);
    let pictures = pictures_in(&mut a, "word/media/");
    Ok((xml::tidy_text(&out), pictures))
}

fn docx_block(el: &El, out: &mut String) {
    for c in el.elements() {
        match c.name.as_str() {
            "p" => {
                out.push_str(&docx_paragraph(c));
                out.push('\n');
            }
            "tbl" => {
                for tr in c.elements().filter(|e| e.name == "tr") {
                    let cells: Vec<String> = tr
                        .elements()
                        .filter(|e| e.name == "tc")
                        .map(|tc| {
                            let mut s = String::new();
                            docx_block(tc, &mut s);
                            s.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
                        })
                        .collect();
                    out.push_str(&cells.join("  |  "));
                    out.push('\n');
                }
                out.push('\n');
            }
            "sdt" | "sdtContent" | "customXml" | "smartTag" | "ins" => docx_block(c, out),
            _ => {}
        }
    }
}

fn heading_level(style: &str) -> Option<usize> {
    let s = style.to_lowercase();
    if s == "title" {
        return Some(1);
    }
    if ["heading", "titolo", "berschrift", "titre", "titulo", "título", "kop"].iter().any(|w| s.contains(w)) {
        let digits: String = s.chars().filter(char::is_ascii_digit).collect();
        return Some(digits.parse::<usize>().unwrap_or(1).clamp(1, 3));
    }
    None
}

fn docx_paragraph(p: &El) -> String {
    fn runs(el: &El, out: &mut String) {
        for c in el.elements() {
            match c.name.as_str() {
                "t" => out.push_str(&c.text()),
                "tab" => out.push('\t'),
                "br" | "cr" => out.push('\n'),
                "pPr" | "rPr" | "del" | "delText" | "instrText" | "fldChar" | "Fallback" | "commentReference" | "footnoteReference" | "endnoteReference" => {}
                _ => runs(c, out),
            }
        }
    }
    let mut text = String::new();
    runs(p, &mut text);
    if text.trim().is_empty() {
        return String::new();
    }
    let ppr = p.child("pPr");
    let style = ppr.and_then(|x| x.child("pStyle")).and_then(|s| s.attr("val")).unwrap_or("");
    if let Some(level) = heading_level(style) {
        return format!("{} {}", "#".repeat(level), text.trim());
    }
    if ppr.and_then(|x| x.child("numPr")).is_some() || style.to_lowercase().contains("list") {
        return format!("- {}", text.trim());
    }
    text
}

/// The text of an OpenDocument text (LibreOffice, Google Docs, Pages) and its pictures.
pub fn odt(bytes: Vec<u8>) -> Result<(String, Vec<Vec<u8>>), String> {
    let mut a = zip::Archive::from_bytes(bytes).map_err(|_| "This OpenDocument file is damaged.".to_owned())?;
    let i = a.find("content.xml").ok_or("This isn't an OpenDocument text.")?;
    let doc = xml::parse(&a.read(i)?)?;
    let mut bodies = Vec::new();
    doc.descendants("text", &mut bodies);
    let body = bodies.first().ok_or("The document is empty.")?;
    let mut out = String::new();
    odt_block(body, &mut out);
    let pictures = pictures_in(&mut a, "Pictures/");
    Ok((xml::tidy_text(&out), pictures))
}

fn odt_block(el: &El, out: &mut String) {
    for c in el.elements() {
        match c.name.as_str() {
            "h" => {
                let level = c.attr("outline-level").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 3);
                out.push_str(&"#".repeat(level));
                out.push(' ');
                odt_inline(c, out);
                out.push('\n');
            }
            "p" => {
                odt_inline(c, out);
                out.push('\n');
            }
            "list" => {
                for item in c.elements().filter(|e| e.name == "list-item" || e.name == "list-header") {
                    let mut s = String::new();
                    odt_block(item, &mut s);
                    for (k, line) in s.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                        if k == 0 && !line.starts_with("- ") {
                            out.push_str("- ");
                        }
                        out.push_str(line);
                        out.push('\n');
                    }
                }
            }
            "table" => {
                odt_table(c, out);
                out.push('\n');
            }
            "section" | "index-body" | "table-of-content" => odt_block(c, out),
            _ => {}
        }
    }
}

/// Table rows as "cell  |  cell" lines (header rows and row groups included).
fn odt_table(el: &El, out: &mut String) {
    for row in el.elements() {
        match row.name.as_str() {
            "table-row" => {
                let cells: Vec<String> = row
                    .elements()
                    .filter(|e| e.name == "table-cell")
                    .map(|cell| {
                        let mut s = String::new();
                        odt_block(cell, &mut s);
                        s.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
                    })
                    .collect();
                out.push_str(&cells.join("  |  "));
                out.push('\n');
            }
            "table-header-rows" | "table-rows" | "table-row-group" => odt_table(row, out),
            _ => {}
        }
    }
}

fn odt_inline(el: &El, out: &mut String) {
    for c in &el.children {
        match c {
            Node::Text(t) => out.push_str(t),
            Node::El(e) => match e.name.as_str() {
                "s" => {
                    let n = e.attr("c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                    out.push_str(&" ".repeat(n.min(40)));
                }
                "tab" => out.push('\t'),
                "line-break" => out.push('\n'),
                "note" | "annotation" | "annotation-end" | "bookmark" | "bookmark-start" | "bookmark-end" | "soft-page-break" => {}
                _ => odt_inline(e, out),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_reads_well() {
        let md = "---\ntitle: x\n---\n# Week\n\n**Bold** and `code`, see [the site](https://example.com) or [https://a.b](https://a.b).\n![a cat](cat.png)\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```\nlet x = 1;\n```\n- [ ] todo";
        assert_eq!(markdown(md), "# Week\n\nBold and code, see the site (https://example.com) or https://a.b.\na cat\n\nA  |  B\n1  |  2\n\nlet x = 1;\n- [ ] todo");
    }

    #[test]
    fn emphasis_marks_go_but_stars_stay() {
        assert_eq!(inline_markdown("- Heat and work are *ways* of moving _energy_."), "- Heat and work are ways of moving energy.");
        assert_eq!(inline_markdown("* item with ***both*** marks"), "* item with both marks");
        assert_eq!(inline_markdown("2 * 3 * 4 and my_file_name.txt"), "2 * 3 * 4 and my_file_name.txt");
        assert_eq!(inline_markdown("`a*b*c` stays"), "a*b*c stays");
        assert_eq!(inline_markdown("a lone * star"), "a lone * star");
    }

    #[test]
    fn text_in_any_encoding() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFciao"), "ciao");
        assert_eq!(decode_text(b"perch\xe9 \x93s\xec\x94"), "perch\u{e9} \u{201c}s\u{ec}\u{201d}");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
    }

    #[test]
    fn evernote_notes_with_attachments() {
        let png = {
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
            let mut out = Vec::new();
            image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
            out
        };
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(&png);
        let export = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE en-export SYSTEM "http://xml.evernote.com/pub/evernote-export4.dtd">
<en-export application="Evernote" version="10.0">
<note><title>Trip &amp; plans</title><content><![CDATA[<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE en-note SYSTEM "http://xml.evernote.com/pub/enml2.dtd"><en-note><div>Pack <b>boots</b></div><div><en-todo checked="true"/>book train</div><en-media hash="abc" type="image/png"/></en-note>]]></content>
<resource><data encoding="base64">
{data}
</data><mime>image/png</mime><resource-attributes><file-name>map.png</file-name></resource-attributes></resource>
</note>
<note><title>Empty</title><content><![CDATA[<en-note/>]]></content></note>
</en-export>"#
        );
        let notes = enex(export.as_bytes()).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].title, "Trip & plans");
        assert_eq!(notes[0].text, "Pack boots\n[x] book train");
        assert_eq!(notes[0].attachments.len(), 1);
        assert_eq!(notes[0].attachments[0].0, "map.png");
        assert_eq!(notes[0].attachments[0].2, png);
    }

    #[test]
    fn word_and_opendocument() {
        let doc = r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter</w:t></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Hello </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>world</w:t></w:r><w:del><w:r><w:delText>gone</w:delText></w:r></w:del></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr><w:r><w:t>item</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
        let z = zip::write_zip(&[("[Content_Types].xml", b"<Types/>"), ("word/document.xml", doc.as_bytes())], false);
        let (text, pics) = docx(z).unwrap();
        assert_eq!(text, "# Chapter\nHello world\n- item\na  |  b");
        assert!(pics.is_empty());

        let content = r#"<?xml version="1.0"?><office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text>
<text:h text:outline-level="2">Part</text:h><text:p>One<text:s text:c="2"/>two<text:tab/>three</text:p>
<text:list><text:list-item><text:p>first</text:p></text:list-item><text:list-item><text:p>second</text:p></text:list-item></text:list>
</office:text></office:body></office:document-content>"#;
        let z = zip::write_zip(&[("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", content.as_bytes())], true);
        let (text, _) = odt(z).unwrap();
        assert_eq!(text, "## Part\nOne  two\tthree\n- first\n- second");
    }
}
