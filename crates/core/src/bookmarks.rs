//! Bookmarks, and the HTML file every browser uses to exchange them.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    /// Outermost first. Empty for a bookmark in no folder.
    pub folder: Vec<String>,
    /// Seconds since 1970.
    pub added: i64,
}

const MAX_DEPTH: usize = 20;

/// Reads the bookmarks in a file exported by this or another browser, in order. Anything that isn't a web page
/// or a file is left out: "javascript:" bookmarks run code on whatever page is open.
pub fn from_html(html: &str) -> Vec<Bookmark> {
    let mut out = Vec::new();
    let mut folders: Vec<Option<String>> = Vec::new();
    let mut named: Option<String> = None;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(after) = rest.strip_prefix("!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        let name = tag.split(|c: char| c.is_ascii_whitespace()).next().unwrap_or("").to_ascii_lowercase();
        match name.as_str() {
            "h3" => named = Some(inner_text(after)),
            // The outermost list has no name, and neither have lists that follow no heading.
            "dl" => folders.push(named.take()),
            "/dl" => {
                folders.pop();
            }
            "a" => {
                let Some(url) = attribute(tag, "href").map(|u| u.trim().to_owned()).filter(|u| is_page(u)) else { continue };
                let title = inner_text(after);
                let added = attribute(tag, "add_date").and_then(|d| d.trim().parse().ok()).unwrap_or(0);
                let folder = folders.iter().flatten().take(MAX_DEPTH).cloned().collect();
                out.push(Bookmark { title: if title.is_empty() { url.clone() } else { title }, url, folder, added });
            }
            _ => {}
        }
    }
    out
}

fn is_page(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "file:///"].iter().any(|s| lower.len() > s.len() && lower.starts_with(s)) && url.len() <= 8 * 1024
}

/// Where a tag ends, not being fooled by a ">" inside quotes.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in tag.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(i),
            None => {}
        }
    }
    None
}

/// The text up to the closing tag.
fn inner_text(after: &str) -> String {
    decode(after.split('<').next().unwrap_or("")).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim_end().rsplit(|c: char| c.is_ascii_whitespace()).next().unwrap_or("");
        let value = rest[eq + 1..].trim_start();
        let (value, after) = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split_once(q).unwrap_or((&value[1..], "")),
            _ => value.split_once(|c: char| c.is_ascii_whitespace()).unwrap_or((value, "")),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(decode(value));
        }
        rest = after;
    }
    None
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest.find(';').filter(|end| *end <= 10).map(|end| &rest[1..end]);
        let c = entity.and_then(|e| match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                let digits = e.strip_prefix('#')?;
                let code = match digits.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => digits.parse(),
                };
                char::from_u32(code.ok()?).filter(|c| *c != '\0')
            }
        });
        match (c, entity) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn encode(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn to_html(bookmarks: &[Bookmark]) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n",
    );
    write_folder(&mut out, &bookmarks.iter().collect::<Vec<_>>(), 0);
    out
}

/// Bookmarks and folders keep the order in which they first appear.
fn write_folder(out: &mut String, items: &[&Bookmark], depth: usize) {
    let pad = "    ".repeat(depth);
    out.push_str(&format!("{pad}<DL><p>\n"));
    let mut written: Vec<&str> = Vec::new();
    for b in items {
        match b.folder.get(depth) {
            None => {
                let (url, title) = (encode(&b.url), encode(&b.title));
                out.push_str(&format!("{pad}    <DT><A HREF=\"{url}\" ADD_DATE=\"{}\">{title}</A>\n", b.added));
            }
            Some(name) if !written.contains(&name.as_str()) => {
                written.push(name);
                out.push_str(&format!("{pad}    <DT><H3>{}</H3>\n", encode(name)));
                let inside: Vec<&Bookmark> = items.iter().copied().filter(|b| b.folder.get(depth) == Some(name)).collect();
                write_folder(out, &inside, depth + 1);
            }
            Some(_) => {}
        }
    }
    out.push_str(&format!("{pad}</DL><p>\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(url: &str, title: &str, folder: &[&str], added: i64) -> Bookmark {
        Bookmark { url: url.into(), title: title.into(), folder: folder.iter().map(|f| f.to_string()).collect(), added }
    }

    #[test]
    fn reads_what_chrome_and_edge_write() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<!-- This is an automatically generated file. <A HREF="https://no/">no</A> -->
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://example.com/?a=1&amp;b=2" ADD_DATE="1700000000" ICON="data:image/png;base64,AA==">Tom &amp; Jerry&#39;s
            page</A>
        <DT><H3>Study</H3>
        <DL><p>
            <DT><A HREF="https://doc.rust-lang.org/">The &lt;Book&gt; &#x2014; اردو</A>
        </DL><p>
        <DT><A HREF="javascript:alert(1)">Run me</A>
    </DL><p>
    <DT><A HREF='http://plain.example/'></A>
</DL><p>"#;
        assert_eq!(from_html(html), [
            b("https://example.com/?a=1&b=2", "Tom & Jerry's page", &["Bookmarks bar"], 1_700_000_000),
            b("https://doc.rust-lang.org/", "The <Book> — اردو", &["Bookmarks bar", "Study"], 0),
            b("http://plain.example/", "http://plain.example/", &[], 0),
        ]);
    }

    #[test]
    fn what_is_written_can_be_read_back() {
        let all = [
            b("https://a.example/?x=\"1\"&y=<2>", "A & \"B\" &amp; <c>", &[], 5),
            b("https://b.example/", "B", &["One", "Two / <three>"], 6),
            b("https://c.example/", "C", &["One"], 7),
            b("file:///C:/x%20y.html", "D", &["Zed"], 8),
        ];
        assert_eq!(from_html(&to_html(&all)), all);
        assert!(from_html(&to_html(&[])).is_empty());
    }

    #[test]
    fn interleaved_folders_are_written_once() {
        let html = to_html(&[b("https://1/", "1", &["F"], 0), b("https://2/", "2", &[], 0), b("https://3/", "3", &["F"], 0)]);
        assert_eq!(html.matches("<H3>").count(), 1);
        assert_eq!(from_html(&html).len(), 3);
    }

    #[test]
    fn broken_files_do_no_harm() {
        for html in ["", "<", "<a href=", "<a href=\"https://x", "</dl></dl><dl><h3>x", "<!-- ", "<a href=https://x/>&#xFFFFFFFF; & &;", "PK\u{3}\u{4}"] {
            from_html(html);
        }
        assert_eq!(from_html("</dl></dl><A HREF=https://x.example/ B=c>X &bogus; Y</A>")[0].title, "X &bogus; Y");
        let deep = format!("{}<a href=https://x.example/>x</a>", "<h3>f</h3><dl>".repeat(5000));
        assert!(from_html(&deep)[0].folder.len() <= MAX_DEPTH);
    }
}
