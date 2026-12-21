#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Block {
    pub tag: String,
    pub html: String,
}

impl Block {
    pub fn tagged(tag: impl Into<String>, html: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            html: html.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Content {
    pub body: ContentBody,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum ContentBody {
    Html { blocks: Vec<Block> },
    Markdown(String),
    Text(String),
}

impl Content {
    pub fn html(blocks: Vec<Block>) -> Self {
        Self {
            body: ContentBody::Html { blocks },
            truncated: false,
        }
    }

    pub fn new(frags: Vec<String>) -> Self {
        Self::html(frags.into_iter().map(block_from_fragment).collect())
    }

    pub fn from_html_document(html: &str) -> Self {
        Self::html(html_to_blocks(html))
    }

    pub fn markdown(src: impl Into<String>) -> Self {
        Self {
            body: ContentBody::Markdown(src.into()),
            truncated: false,
        }
    }

    pub fn text(src: impl Into<String>) -> Self {
        Self {
            body: ContentBody::Text(src.into()),
            truncated: false,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match &self.body {
            ContentBody::Html { .. } => "html",
            ContentBody::Markdown(_) => "markdown",
            ContentBody::Text(_) => "text",
        }
    }

    pub fn html_string(&self) -> String {
        match &self.body {
            ContentBody::Html { blocks } => blocks.iter().map(|b| b.html.as_str()).collect(),
            _ => String::new(),
        }
    }

    pub fn blocks(&self) -> Option<&[Block]> {
        match &self.body {
            ContentBody::Html { blocks } => Some(blocks),
            _ => None,
        }
    }

    pub fn truncate_blocks(&self, n: usize) -> Option<Self> {
        self.truncate_with(Some(n), None)
    }

    pub fn truncate_chars(&self, n: usize) -> Option<Self> {
        self.truncate_with(None, Some(n))
    }

    fn truncate_with(&self, max_blocks: Option<usize>, max_chars: Option<usize>) -> Option<Self> {
        let ContentBody::Html { blocks } = &self.body else {
            return None;
        };
        let cut = cut_prefix(blocks, max_blocks, max_chars);
        Some(Self {
            body: ContentBody::Html {
                blocks: blocks[..cut].to_vec(),
            },
            truncated: self.truncated || cut < blocks.len(),
        })
    }

    pub fn filter_blocks(&self, tags: &[&str]) -> Vec<Content> {
        let want = tag_set(tags);
        self.blocks_for_filter()
            .into_iter()
            .filter(|b| want.contains(b.tag.as_str()))
            .map(|b| Content {
                body: ContentBody::Html { blocks: vec![b] },
                truncated: self.truncated,
            })
            .collect()
    }

    pub fn keep_blocks(&self, tags: &[&str]) -> Content {
        let want = tag_set(tags);
        let all = self.blocks_for_filter();
        let n = all.len();
        let blocks: Vec<Block> = all
            .into_iter()
            .filter(|b| want.contains(b.tag.as_str()))
            .collect();
        let dropped = blocks.len() < n;
        Content {
            body: ContentBody::Html { blocks },
            truncated: self.truncated || dropped,
        }
    }

    pub fn headings(&self) -> Vec<Heading> {
        match &self.body {
            ContentBody::Html { blocks } => {
                blocks.iter().filter_map(|b| heading_of(&b.html)).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn outline(&self, max: u8) -> Vec<OutlineNode> {
        heading_tree(&self.headings(), 2, max)
    }

    pub fn as_html(&self) -> Option<Self> {
        match &self.body {
            ContentBody::Html { .. } => Some(self.clone()),
            ContentBody::Markdown(src) => {
                let html = render_markdown(src);
                Some(Self {
                    body: ContentBody::Html {
                        blocks: html_to_blocks(&html),
                    },
                    truncated: self.truncated,
                })
            }
            ContentBody::Text(_) => None,
        }
    }

    pub fn as_markdown(&self) -> Option<Self> {
        match &self.body {
            ContentBody::Markdown(_) => Some(self.clone()),
            ContentBody::Html { .. } | ContentBody::Text(_) => None,
        }
    }

    pub fn as_text(&self) -> Option<Self> {
        match &self.body {
            ContentBody::Text(_) => Some(self.clone()),
            ContentBody::Html { blocks } => {
                let joined: String = blocks.iter().map(|b| b.html.as_str()).collect();
                let t = unescape(&visible_text(&joined));
                Some(Self {
                    body: ContentBody::Text(t),
                    truncated: self.truncated,
                })
            }
            ContentBody::Markdown(_) => self.as_html()?.as_text(),
        }
    }

    pub fn word_count(&self) -> Option<i64> {
        let text = self.as_text()?;
        let ContentBody::Text(s) = &text.body else {
            return None;
        };
        Some(s.split_whitespace().count() as i64)
    }

    pub fn links(&self) -> Vec<String> {
        match self.html_for_scan() {
            Some(html) => attr_values(&html, "a", "href"),
            None => Vec::new(),
        }
    }

    pub fn images(&self) -> Vec<String> {
        match self.html_for_scan() {
            Some(html) => attr_values(&html, "img", "src"),
            None => Vec::new(),
        }
    }

    fn html_for_scan(&self) -> Option<String> {
        match &self.body {
            ContentBody::Html { blocks } => Some(blocks.iter().map(|b| b.html.as_str()).collect()),
            ContentBody::Markdown(_) => self.as_html().map(|c| c.html_string()),
            ContentBody::Text(_) => None,
        }
    }

    fn blocks_for_filter(&self) -> Vec<Block> {
        match &self.body {
            ContentBody::Html { blocks } => blocks.clone(),
            ContentBody::Markdown(_) => self
                .as_html()
                .and_then(|c| c.blocks().map(|b| b.to_vec()))
                .unwrap_or_default(),
            ContentBody::Text(src) => text_to_blocks(src),
        }
    }
}

fn tag_set(tags: &[&str]) -> std::collections::BTreeSet<String> {
    tags.iter().map(|t| t.to_ascii_lowercase()).collect()
}

fn block_from_fragment(html: String) -> Block {
    let tag = opening_tag(&html).unwrap_or_else(|| "p".into());
    Block { tag, html }
}

fn text_to_blocks(src: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, blocks: &mut Vec<Block>| {
        let t = cur.trim();
        if t.is_empty() {
            cur.clear();
            return;
        }
        let html = format!("<p>{}</p>", escape_text(t));
        blocks.push(Block::tagged("p", html));
        cur.clear();
    };
    for line in src.lines() {
        if line.trim().is_empty() {
            flush(&mut cur, &mut blocks);
        } else {
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(line);
        }
    }
    flush(&mut cur, &mut blocks);
    blocks
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn html_to_blocks(html: &str) -> Vec<Block> {
    let mut out = Vec::new();
    collect_html_blocks(html, &mut out);
    out
}

fn next_char(html: &str, i: usize) -> usize {
    i + html[i..].chars().next().map_or(1, char::len_utf8)
}

fn collect_html_blocks(html: &str, out: &mut Vec<Block>) {
    let mut i = 0;
    let n = html.len();
    while i < n {
        while i < n && html.as_bytes()[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n {
            break;
        }
        if !html[i..].starts_with('<') {
            let start = i;
            while i < n && !html[i..].starts_with('<') {
                i = next_char(html, i);
            }
            let text = html[start..i].trim();
            if !text.is_empty() {
                out.push(Block::tagged("p", format!("<p>{}</p>", escape_text(text))));
            }
            continue;
        }
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map(|e| i + e + 3).unwrap_or(n);
            continue;
        }
        if html[i..].starts_with("<!") {
            i = html[i..].find('>').map(|e| i + e + 1).unwrap_or(n);
            continue;
        }
        let Some((tag, end)) = take_element(html, i) else {
            i = next_char(html, i);
            continue;
        };
        let outer = html[i..end].to_string();
        i = end;
        if tag == "div" {
            if let Some(inner) = element_inner(&outer) {
                collect_html_blocks(inner, out);
            }
            continue;
        }
        out.push(Block { tag, html: outer });
    }
}

fn opening_tag(html: &str) -> Option<String> {
    let h = html.trim_start();
    if !h.starts_with('<') {
        return None;
    }
    let rest = &h[1..];
    if rest.starts_with('/') || rest.starts_with('!') {
        return None;
    }
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name.to_ascii_lowercase())
    }
}

fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn take_element(html: &str, start: usize) -> Option<(String, usize)> {
    let tag = opening_tag(&html[start..])?;
    let after_lt = start + 1;
    let open_end = html[after_lt..].find('>').map(|e| after_lt + e + 1)?;
    let open = &html[start..open_end];
    if is_void_tag(&tag) || open.trim_end().ends_with("/>") {
        return Some((tag, open_end));
    }
    let mut depth = 1usize;
    let mut i = open_end;
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}");
    while i < html.len() {
        if html[i..].starts_with(&close_pat) {
            let next = html[i + close_pat.len()..].chars().next();
            if matches!(next, Some(c) if c == '>' || c.is_whitespace()) {
                depth -= 1;
                i = html[i..].find('>').map(|e| i + e + 1).unwrap_or(html.len());
                if depth == 0 {
                    return Some((tag, i));
                }
                continue;
            }
        }
        if html[i..].starts_with(&open_pat) {
            let next = html[i + open_pat.len()..].chars().next();
            if matches!(next, Some(c) if c == '>' || c.is_whitespace() || c == '/') {
                let end = html[i..].find('>').map(|e| i + e + 1).unwrap_or(html.len());
                let slice = &html[i..end];
                if !(is_void_tag(&tag) || slice.trim_end().ends_with("/>")) {
                    depth += 1;
                }
                i = end;
                continue;
            }
        }
        i = next_char(html, i);
    }
    Some((tag, html.len()))
}

fn element_inner(outer: &str) -> Option<&str> {
    let open_end = outer.find('>')? + 1;
    let close_start = outer.rfind("</")?;
    if close_start < open_end {
        return None;
    }
    Some(&outer[open_end..close_start])
}

fn attr_values(html: &str, tag: &str, attr: &str) -> Vec<String> {
    let needle = format!("<{tag}");
    let attr_eq = format!("{attr}=");
    let mut out = Vec::new();
    let mut i = 0;
    while i < html.len() {
        let Some(rel) = html[i..].find(&needle) else {
            break;
        };
        i += rel + needle.len();
        let next = html[i..].chars().next();
        if !matches!(next, Some(c) if c.is_whitespace() || c == '>' || c == '/') {
            continue;
        }
        let end = html[i..].find('>').map(|e| i + e).unwrap_or(html.len());
        let open = &html[i..end];
        if let Some(v) = quoted_attr(open, &attr_eq) {
            out.push(unescape(&v));
        }
        i = end.saturating_add(1).min(html.len());
    }
    out
}

fn quoted_attr(open: &str, attr_eq: &str) -> Option<String> {
    let i = open.find(attr_eq)? + attr_eq.len();
    let rest = &open[i..];
    let quote = rest.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let body = &rest[quote.len_utf8()..];
    let end = body.find(quote)?;
    Some(body[..end].to_string())
}

fn render_markdown(src: &str) -> String {
    let mut opts = comrak::Options::default();
    opts.extension.strikethrough = true;
    opts.extension.table = true;
    opts.extension.autolink = true;
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, src, &opts);
    let mut out = String::new();
    comrak::format_html(root, &opts, &mut out).unwrap_or_default();
    out
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OutlineNode {
    pub label: String,
    pub url: Option<String>,
    pub children: Vec<OutlineNode>,
}

fn heading_of(html: &str) -> Option<Heading> {
    let h = html.trim_start();
    let rest = h.strip_prefix("<h")?;
    let level = rest.bytes().next().filter(u8::is_ascii_digit)? - b'0';
    if !(1..=6).contains(&level) {
        return None;
    }
    let i = h.find("id=\"")? + 4;
    let id = h[i..].split('"').next()?.to_string();
    let text = unescape(&visible_text(h));
    Some(Heading { level, id, text })
}

fn visible_chars(html: &str) -> impl Iterator<Item = char> + '_ {
    let mut in_tag = false;
    html.chars().filter(move |c| match c {
        '<' => {
            in_tag = true;
            false
        }
        '>' => {
            in_tag = false;
            false
        }
        _ => !in_tag,
    })
}

fn visible_text(html: &str) -> String {
    visible_chars(html).collect::<String>().trim().to_string()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

pub fn heading_tree(hs: &[Heading], min: u8, max: u8) -> Vec<OutlineNode> {
    fn build(hs: &[&Heading], i: &mut usize, parent: u8) -> Vec<OutlineNode> {
        let mut out = Vec::new();
        while *i < hs.len() {
            let h = hs[*i];
            if h.level <= parent {
                break;
            }
            *i += 1;
            let children = build(hs, i, h.level);
            out.push(OutlineNode {
                label: h.text.clone(),
                url: Some(format!("#{}", h.id)),
                children,
            });
        }
        out
    }
    let kept: Vec<&Heading> = hs
        .iter()
        .filter(|h| h.level >= min && h.level <= max)
        .collect();
    build(&kept, &mut 0, 0)
}

fn cut_prefix(blocks: &[Block], max_blocks: Option<usize>, max_chars: Option<usize>) -> usize {
    let mut cut = blocks.len();
    let mut chars = 0usize;
    for (i, b) in blocks.iter().enumerate() {
        if let Some(mb) = max_blocks {
            if i >= mb {
                cut = i;
                break;
            }
        }
        if let Some(mc) = max_chars {
            chars += text_len(&b.html);
            if chars > mc && i > 0 {
                cut = i;
                break;
            }
        }
    }
    cut
}

fn text_len(html: &str) -> usize {
    visible_chars(html).count()
}
