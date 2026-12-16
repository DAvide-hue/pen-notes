//! A small XML tree (for Xournal++, InkML, Word, OpenDocument and Evernote files) and turning
//! HTML into plain text with a little Markdown (headings, bullets, checkboxes).

use quick_xml::events::Event;

#[derive(Debug, Default)]
pub struct El {
    /// Name without its namespace prefix ("w:p" → "p").
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Debug)]
pub enum Node {
    El(El),
    Text(String),
}

impl El {
    /// An attribute by its name without namespace prefix ("w:val" → "val").
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn elements(&self) -> impl Iterator<Item = &El> {
        self.children.iter().filter_map(|n| if let Node::El(e) = n { Some(e) } else { None })
    }
    pub fn child(&self, name: &str) -> Option<&El> {
        self.elements().find(|e| e.name == name)
    }
    /// All the text inside, joined.
    pub fn text(&self) -> String {
        let mut s = String::new();
        fn walk(e: &El, s: &mut String) {
            for c in &e.children {
                match c {
                    Node::Text(t) => s.push_str(t),
                    Node::El(e) => walk(e, s),
                }
            }
        }
        walk(self, &mut s);
        s
    }
    /// Every element called `name`, at any depth, in document order.
    pub fn descendants<'a>(&'a self, name: &str, out: &mut Vec<&'a El>) {
        for e in self.elements() {
            if e.name == name {
                out.push(e);
            }
            e.descendants(name, out);
        }
    }
}

fn local(name: &[u8]) -> String {
    let n = String::from_utf8_lossy(name);
    match n.rfind(':') {
        Some(i) => n[i + 1..].to_owned(),
        None => n.into_owned(),
    }
}

/// Reads an XML document into a tree. Lenient: mismatched end tags and stray "&" are accepted.
pub fn parse(bytes: &[u8]) -> Result<El, String> {
    let mut reader = quick_xml::Reader::from_reader(bytes);
    {
        let c = reader.config_mut();
        c.check_end_names = false;
        c.allow_unmatched_ends = true;
        c.allow_dangling_amp = true;
        c.trim_text_start = false;
        c.trim_text_end = false;
    }
    let mut stack: Vec<El> = vec![El::default()];
    let mut buf = Vec::new();
    let push_text = |stack: &mut Vec<El>, t: &str| {
        if t.is_empty() {
            return;
        }
        let top = stack.last_mut().unwrap();
        if let Some(Node::Text(prev)) = top.children.last_mut() {
            prev.push_str(t);
        } else {
            top.children.push(Node::Text(t.to_owned()));
        }
    };
    let element = |e: &quick_xml::events::BytesStart| -> El {
        let mut attrs = Vec::new();
        for a in e.attributes().flatten() {
            #[allow(deprecated)]
            let v = a.unescape_value().map(|v| v.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
            attrs.push((local(a.key.as_ref()), v));
        }
        El { name: local(e.name().as_ref()), attrs, children: Vec::new() }
    };
    loop {
        let ev = reader.read_event_into(&mut buf).map_err(|e| format!("The file isn't valid XML ({e})."))?;
        match ev {
            Event::Start(e) => stack.push(element(&e)),
            Event::Empty(e) => {
                let el = element(&e);
                stack.last_mut().unwrap().children.push(Node::El(el));
            }
            Event::End(_) => {
                if stack.len() > 1 {
                    let el = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(Node::El(el));
                }
            }
            Event::Text(t) => {
                let s = t.xml10_content().map(|c| c.into_owned()).unwrap_or_default();
                push_text(&mut stack, &s);
            }
            Event::CData(t) => {
                let s = String::from_utf8_lossy(&t.into_inner()).into_owned();
                push_text(&mut stack, &s);
            }
            Event::GeneralRef(r) => {
                let s = if r.is_char_ref() {
                    r.resolve_char_ref().ok().flatten().map(|c| c.to_string()).unwrap_or_default()
                } else {
                    let name = r.decode().map(|n| n.into_owned()).unwrap_or_default();
                    quick_xml::escape::resolve_predefined_entity(&name).map(str::to_owned).or_else(|| html_entity(&name).map(|c| c.to_string())).unwrap_or_default()
                };
                push_text(&mut stack, &s);
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    // Close whatever was left open.
    while stack.len() > 1 {
        let el = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(Node::El(el));
    }
    let root = stack.pop().unwrap();
    root.children.into_iter().find_map(|n| if let Node::El(e) = n { Some(e) } else { None }).ok_or_else(|| "The file is empty.".to_owned())
}

/// One step through an XML document read as it goes (for files too big to hold as a tree).
pub enum Step<'a> {
    /// An element opens: its name without namespace prefix and its attributes (without
    /// prefixes). An empty element (`<a/>`) opens and closes at once.
    Open(&'a str, &'a [(String, String)]),
    Close(&'a str),
    Text(&'a str),
}

/// Reads an XML document step by step, calling `f` for each; `f` returns false to stop early.
/// Lenient like [`parse`].
pub fn stream(bytes: &[u8], mut f: impl FnMut(Step) -> bool) -> Result<(), String> {
    let mut reader = quick_xml::Reader::from_reader(bytes);
    {
        let c = reader.config_mut();
        c.check_end_names = false;
        c.allow_unmatched_ends = true;
        c.allow_dangling_amp = true;
        c.trim_text_start = false;
        c.trim_text_end = false;
    }
    let mut buf = Vec::new();
    let mut attrs: Vec<(String, String)> = Vec::new();
    loop {
        let ev = reader.read_event_into(&mut buf).map_err(|e| format!("The file isn't valid XML ({e})."))?;
        let empty = matches!(ev, Event::Empty(_));
        let go = match ev {
            Event::Start(e) | Event::Empty(e) => {
                attrs.clear();
                for a in e.attributes().flatten() {
                    #[allow(deprecated)]
                    let v = a.unescape_value().map(|v| v.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
                    attrs.push((local(a.key.as_ref()), v));
                }
                let name = local(e.name().as_ref());
                f(Step::Open(&name, &attrs)) && (!empty || f(Step::Close(&name)))
            }
            Event::End(e) => f(Step::Close(&local(e.name().as_ref()))),
            Event::Text(t) => {
                let s = t.xml10_content().map(|c| c.into_owned()).unwrap_or_default();
                s.is_empty() || f(Step::Text(&s))
            }
            Event::CData(t) => f(Step::Text(&String::from_utf8_lossy(&t.into_inner()))),
            Event::GeneralRef(r) => {
                let s = if r.is_char_ref() {
                    r.resolve_char_ref().ok().flatten().map(|c| c.to_string()).unwrap_or_default()
                } else {
                    let name = r.decode().map(|n| n.into_owned()).unwrap_or_default();
                    quick_xml::escape::resolve_predefined_entity(&name).map(str::to_owned).or_else(|| html_entity(&name).map(|c| c.to_string())).unwrap_or_default()
                };
                s.is_empty() || f(Step::Text(&s))
            }
            Event::Eof => break,
            _ => true,
        };
        if !go {
            break;
        }
        buf.clear();
    }
    Ok(())
}

/// The few named HTML characters notes use.
fn html_entity(name: &str) -> Option<char> {
    Some(match name {
        "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "laquo" => '\u{ab}',
        "raquo" => '\u{bb}',
        "bull" => '\u{2022}',
        "middot" => '\u{b7}',
        "euro" => '\u{20ac}',
        "pound" => '\u{a3}',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        "deg" => '\u{b0}',
        "times" => '\u{d7}',
        "divide" => '\u{f7}',
        "agrave" => 'à',
        "aacute" => 'á',
        "egrave" => 'è',
        "eacute" => 'é',
        "igrave" => 'ì',
        "iacute" => 'í',
        "ograve" => 'ò',
        "oacute" => 'ó',
        "ugrave" => 'ù',
        "uacute" => 'ú',
        "Agrave" => 'À',
        "Egrave" => 'È',
        "Eacute" => 'É',
        "Ograve" => 'Ò',
        "Ugrave" => 'Ù',
        "auml" => 'ä',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "Auml" => 'Ä',
        "Ouml" => 'Ö',
        "Uuml" => 'Ü',
        "szlig" => 'ß',
        "ccedil" => 'ç',
        "ntilde" => 'ñ',
        _ => return None,
    })
}

/// Decodes "&amp;", "&#233;", "&nbsp;"… in a piece of HTML text.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &after[..e];
            if let Some(num) = name.strip_prefix('#') {
                let n = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) { u32::from_str_radix(hex, 16).ok() } else { num.parse().ok() };
                n.and_then(char::from_u32)
            } else {
                html_entity(name)
            }
        });
        match (decoded, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            _ => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Plain text from HTML (Evernote notes, saved web pages, HTML exports). Paragraphs and line breaks
/// are kept; headings become "# ", list items "- ", Evernote checkboxes "[ ] " / "[x] ".
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    // Ordered lists count their items; None = bullets.
    let mut lists: Vec<Option<u32>> = Vec::new();
    let mut skip_depth = 0usize; // inside <script>, <style>, <head>
    let mut pre = 0usize;
    let mut cell = false;
    let newline = |out: &mut String| {
        let trimmed = out.trim_end_matches(' ').len();
        out.truncate(trimmed);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    };
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < html.len() {
        if bytes[i] == b'<' {
            // Comments and doctype.
            if html[i..].starts_with("<!--") {
                i = html[i..].find("-->").map(|e| i + e + 3).unwrap_or(html.len());
                continue;
            }
            let Some(end) = find_tag_end(html, i) else { break };
            let tag = &html[i + 1..end];
            i = end + 1;
            let closing = tag.starts_with('/');
            let body = tag.trim_start_matches('/').trim_end_matches('/');
            let name: String = body.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ':').collect::<String>().to_ascii_lowercase();
            if matches!(name.as_str(), "script" | "style" | "head" | "title" | "noscript" | "svg") {
                if closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !tag.ends_with('/') {
                    skip_depth += 1;
                }
                continue;
            }
            if skip_depth > 0 {
                continue;
            }
            match name.as_str() {
                "br" => {
                    let trimmed = out.trim_end_matches(' ').len();
                    out.truncate(trimmed);
                    out.push('\n');
                }
                "p" | "div" | "section" | "article" | "header" | "footer" | "blockquote" | "table" | "en-note" | "figure" | "dl" | "dt" | "dd" => {
                    newline(&mut out);
                }
                "tr" => {
                    newline(&mut out);
                    cell = false;
                }
                "td" | "th" => {
                    if !closing {
                        if cell {
                            out.push_str("  |  ");
                        }
                        cell = true;
                    }
                }
                "hr" => {
                    newline(&mut out);
                    out.push_str("\u{2014}\u{2014}\u{2014}\n");
                }
                "pre" => {
                    newline(&mut out);
                    pre = if closing { pre.saturating_sub(1) } else { pre + 1 };
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    newline(&mut out);
                    if !closing {
                        let level = (name.as_bytes()[1] - b'0').min(3) as usize;
                        out.push_str(&"#".repeat(level));
                        out.push(' ');
                    }
                }
                "ul" | "ol" => {
                    newline(&mut out);
                    if closing {
                        lists.pop();
                    } else {
                        lists.push(if name == "ol" { Some(0) } else { None });
                    }
                }
                "li" => {
                    newline(&mut out);
                    if !closing {
                        let depth = lists.len().saturating_sub(1);
                        out.push_str(&"  ".repeat(depth));
                        match lists.last_mut() {
                            Some(Some(n)) => {
                                *n += 1;
                                out.push_str(&format!("{n}. "));
                            }
                            _ => out.push_str("- "),
                        }
                    }
                }
                "en-todo" => {
                    let checked = body.contains("checked=\"true\"") || body.contains("checked='true'");
                    out.push_str(if checked { "[x] " } else { "[ ] " });
                }
                "input" if body.contains("checkbox") => {
                    out.push_str(if body.contains("checked") { "[x] " } else { "[ ] " });
                }
                _ => {}
            }
            continue;
        }
        // Text up to the next tag.
        let next = html[i..].find('<').map(|n| i + n).unwrap_or(html.len());
        if skip_depth == 0 {
            let text = decode_entities(&html[i..next]);
            if pre > 0 {
                out.push_str(&text);
            } else {
                for ch in text.chars() {
                    if ch.is_whitespace() && ch != '\u{a0}' {
                        if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
                            out.push(' ');
                        }
                    } else {
                        out.push(if ch == '\u{a0}' { ' ' } else { ch });
                    }
                }
            }
        }
        i = next;
    }
    tidy_text(&out)
}

/// The position of the ">" closing the tag that starts at `start` (quotes respected).
fn find_tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (k, &b) in html.as_bytes()[start + 1..].iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(start + 1 + k),
            None => {}
        }
    }
    None
}

/// Trims every line and keeps at most one empty line between paragraphs.
pub fn tidy_text(s: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in s.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_tree_with_entities() {
        let e = parse(b"<?xml version='1.0'?><a x='1 &amp; 2'><b>Tom &amp; Jerry&#33;</b><c/><b><![CDATA[<raw>]]></b></a>").unwrap();
        assert_eq!(e.name, "a");
        assert_eq!(e.attr("x"), Some("1 & 2"));
        let mut bs = Vec::new();
        e.descendants("b", &mut bs);
        assert_eq!(bs[0].text(), "Tom & Jerry!");
        assert_eq!(bs[1].text(), "<raw>");
    }

    #[test]
    fn html_becomes_text() {
        let t = html_to_text(
            "<en-note><h1>Trip</h1><div>Bring&nbsp;<b>boots</b> &amp; a map</div><ul><li>tent</li><li>stove</li></ul>\
             <div><en-todo checked=\"true\"/>book train</div><div><en-todo/>pack</div><ol><li>one</li><li>two</li></ol>\
             <script>alert(1)</script><p>End<br/>line two</p></en-note>",
        );
        assert_eq!(t, "# Trip\nBring boots & a map\n- tent\n- stove\n[x] book train\n[ ] pack\n1. one\n2. two\nEnd\nline two");
    }
}
