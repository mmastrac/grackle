use anyhow::{bail, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use super::parts::{Part, PartMap, PartType};
use grackle_markup::util::encode_url;
use grackle_markup::util::esc;

#[derive(Debug)]
enum Node {
    Text { text: String, line: usize },
    Element(Element),
}

fn is_comment(text: &str) -> bool {
    text.starts_with("<!--")
}

fn is_doctype(text: &str) -> bool {
    text.starts_with("<!") && !is_comment(text)
}

fn snippet(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = flat.chars().take(40).collect();
    if short.chars().count() < flat.chars().count() {
        format!("{short}…")
    } else {
        short
    }
}

#[derive(Debug)]
struct Element {
    tag: String,
    attrs: Vec<Attr>,
    slot: Option<String>,
    fragment: Option<String>,
    no_collapse: bool,
    children: Vec<Node>,
    void: bool,
    line: usize,
    inner: std::ops::Range<usize>,
}

#[derive(Debug)]
enum Attr {
    Literal(String, Option<String>),
    Slot(String, String),
}

#[derive(Debug)]
pub struct Fragment {
    pub kind: String,
    nodes: Vec<Node>,
}

#[derive(Debug, Default)]
pub struct Fragments {
    map: BTreeMap<String, Fragment>,
    files: BTreeMap<String, String>,
    order: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Source {
    pub name: String,
    pub text: String,
    pub file: String,
}

#[derive(Debug, Clone)]
pub struct SlotUse {
    pub part: String,
    pub fragment: Option<String>,
    pub as_url_attr: bool,
    pub as_content: bool,
}

impl Fragments {
    pub fn has(&self, name: &str) -> bool {
        self.map.contains_key(name)
    }

    pub fn has_face(&self, face: &str) -> bool {
        self.has(&format!("row--{face}"))
    }

    pub fn faces(&self) -> Vec<&str> {
        let mut faces: Vec<&str> = self
            .map
            .keys()
            .filter_map(|n| n.strip_prefix("row--"))
            .collect();
        faces.sort_unstable();
        faces
    }

    pub fn kinds(&self) -> Vec<&str> {
        let mut kinds: Vec<&str> = self.map.keys().map(|n| kind_of_name(n)).collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    }

    pub fn parse(sources: Vec<Source>) -> Result<Fragments> {
        let mut f = Fragments::default();
        f.overlay(sources)?;
        Ok(f)
    }

    pub fn overlay(&mut self, sources: Vec<Source>) -> Result<()> {
        for Source { name, text, file } in sources {
            let kind = kind_of_name(&name).to_string();
            let nodes = Parser::new(&text, &file).parse_all()?;
            if !self.map.contains_key(&name) {
                self.order.push(name.clone());
            }
            self.map.insert(name.clone(), Fragment { kind, nodes });
            self.files.insert(name, file);
        }
        self.extract_inlines();
        Ok(())
    }

    fn extract_inlines(&mut self) {
        let mut i = 0;
        while i < self.order.len() {
            let name = self.order[i].clone();
            self.extract_inlines_in(&name);
            i += 1;
        }
    }

    fn extract_inlines_in(&mut self, name: &str) {
        let Some(frag) = self.map.get_mut(name) else {
            return;
        };
        let mut nodes = std::mem::take(&mut frag.nodes);
        let parent_file = self
            .files
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string());
        extract_inline_nodes(&mut nodes, self, &parent_file);
        if let Some(frag) = self.map.get_mut(name) {
            frag.nodes = nodes;
        }
    }

    pub fn validate_against(&self, schemas: &crate::parts::Schemas) -> Result<()> {
        for name in &self.order {
            let frag = &self.map[name];
            let file = self.files.get(name).map(String::as_str).unwrap_or(name);
            if schemas.get(&frag.kind).is_none() {
                bail!(
                    "{file}: fragment names no layout kind `{}` — kinds are: {}",
                    frag.kind,
                    known_kinds(schemas)
                );
            }
            self.validate(schemas, frag, file)?;
        }
        Ok(())
    }

    pub fn slot_uses(&self) -> BTreeMap<String, Vec<SlotUse>> {
        let mut out: BTreeMap<String, Vec<SlotUse>> = BTreeMap::new();
        for name in &self.order {
            let frag = &self.map[name];
            let entry = out.entry(frag.kind.clone()).or_default();
            collect_slot_uses(&frag.nodes, entry);
        }
        out
    }

    pub fn load(sources: Vec<Source>, schemas: &crate::parts::Schemas) -> Result<Fragments> {
        let f = Fragments::parse(sources)?;
        f.validate_against(schemas)?;
        Ok(f)
    }

    fn validate(&self, schemas: &crate::parts::Schemas, frag: &Fragment, file: &str) -> Result<()> {
        self.validate_nodes(schemas, &frag.nodes, &frag.kind, file)
    }
}

fn extract_inline_nodes(nodes: &mut [Node], frags: &mut Fragments, parent_file: &str) {
    for n in nodes.iter_mut() {
        let Node::Element(el) = n else { continue };
        let Some(fname) = el.fragment.clone() else {
            extract_inline_nodes(&mut el.children, frags, parent_file);
            continue;
        };
        if el.slot.is_none() {
            extract_inline_nodes(&mut el.children, frags, parent_file);
            continue;
        }
        if !has_element_child(&el.children) {
            extract_inline_nodes(&mut el.children, frags, parent_file);
            continue;
        }
        if let Some(existing) = frags.files.get(&fname) {
            if !is_inline_origin(existing) {
                el.children.clear();
                continue;
            }
            frags.map.remove(&fname);
            frags.files.remove(&fname);
            frags.order.retain(|n| n != &fname);
        }
        let children = std::mem::take(&mut el.children);
        let kind = kind_of_name(&fname).to_string();
        frags.map.insert(
            fname.clone(),
            Fragment {
                kind,
                nodes: children,
            },
        );
        frags
            .files
            .insert(fname.clone(), format!("{parent_file} (inline `{fname}`)"));
        frags.order.push(fname.clone());
        frags.extract_inlines_in(&fname);
    }
}

fn is_inline_origin(file: &str) -> bool {
    file.contains(" (inline `")
}

fn has_element_child(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| matches!(n, Node::Element(_)))
}

fn kind_of_name(name: &str) -> &str {
    name.split_once("--").map(|(k, _)| k).unwrap_or(name)
}

pub(crate) fn dir_sources(dir: &Path) -> Result<Vec<Source>> {
    let mut sources = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "html") {
            sources.push(Source {
                name: p.file_stem().unwrap().to_string_lossy().to_string(),
                text: std::fs::read_to_string(&p)?,
                file: p.display().to_string(),
            });
        }
    }
    Ok(sources)
}

pub(crate) struct Root {
    pub style: Option<String>,
    pub body: Option<String>,
}

pub(crate) fn split_root(src: &str, file: &str) -> Result<Root> {
    let nodes = Parser::new(src, file).parse_all()?;
    for n in &nodes {
        let (what, line) = match n {
            Node::Element(el) if el.tag == "html" => ("<html>", el.line),
            Node::Text { text, line } if is_doctype(text) => ("a doctype", *line),
            _ => continue,
        };
        bail!(
            "{file}:{line}: {what} at the top of a theme root — the engine \
             writes the document skeleton itself: the doctype, and <html> \
             with its lang, subtheme, profile and axis stamps. \
             Unwrap to a bare <head>/<body> pair, or to the body chrome \
             alone. Inside an <html> the head and body are invisible to \
             this split, so the whole file would become body chrome and the \
             theme's <title> and <meta> would ship inside <body> on every \
             page."
        );
    }
    let wrapped = nodes
        .iter()
        .any(|n| matches!(n, Node::Element(el) if el.tag == "head" || el.tag == "body"));
    if !wrapped {
        return Ok(Root {
            style: None,
            body: Some(src.to_string()),
        });
    }
    let mut root = Root {
        style: None,
        body: None,
    };
    for n in &nodes {
        let el = match n {
            Node::Element(el) => el,
            Node::Text { text, line } => {
                if !is_comment(text) && !text.trim().is_empty() {
                    let lead = text.len() - text.trim_start().len();
                    let at = line + text[..lead].bytes().filter(|&b| b == b'\n').count();
                    bail!(
                        "{file}:{at}: text beside a theme root's <head>/<body> \
                         (`{}`) — a document-shaped root holds those two and \
                         nothing else, and the engine writes <html> itself. \
                         Move it inside <body>.",
                        snippet(text)
                    );
                }
                continue;
            }
        };
        let (slot, take) = match el.tag.as_str() {
            "head" => {
                check_head_fence(el, file)?;
                (&mut root.style, head_styles(el, src))
            }
            "body" => (&mut root.body, src[el.inner.clone()].to_string()),
            _ => bail!(
                "{file}:{}: <{}> beside a theme root's <head>/<body> — a \
                 document-shaped root holds those two and nothing else, and \
                 the engine writes <html> itself. Move it inside \
                 {}.",
                el.line,
                el.tag,
                if el.tag == "style" {
                    "<head>"
                } else {
                    "<body>"
                }
            ),
        };
        if slot.is_some() {
            bail!("{file}:{}: a second <{}>", el.line, el.tag);
        }
        *slot = Some(take);
    }
    Ok(root)
}

fn head_styles(head: &Element, src: &str) -> String {
    let mut out = String::new();
    for n in &head.children {
        let Node::Element(el) = n else { continue };
        if el.tag != "style" {
            continue;
        }
        let text = src[el.inner.clone()].trim();
        if text.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(text);
    }
    out
}

fn check_head_fence(head: &Element, file: &str) -> Result<()> {
    for n in &head.children {
        let Node::Element(el) = n else { continue };
        if el.tag != "style" {
            bail!(
                "{file}:{}: <{}> in a theme root's <head> — a theme head may hold \
                 <style> and nothing else. The engine computes the head: \
                 the title, the charset, the canonical link, the [html.head.*] \
                 tables, hreflang, and the one stylesheet link.",
                el.line,
                el.tag
            );
        }
    }
    Ok(())
}

impl Fragments {
    fn validate_nodes(
        &self,
        schemas: &crate::parts::Schemas,
        nodes: &[Node],
        kind: &str,
        file: &str,
    ) -> Result<()> {
        for n in nodes {
            let Node::Element(el) = n else { continue };
            if let Some(slot) = &el.slot {
                let Some(ty) = schemas
                    .get(kind)
                    .and_then(|s| s.iter().find(|(n, _)| n == slot).map(|(_, t)| *t))
                else {
                    bail!(
                        "{file}:{}: unknown slot `{slot}` on <{}> — `{kind}` has: {}",
                        el.line,
                        el.tag,
                        known_parts(schemas, kind)
                    );
                };
                match ty {
                    PartType::Flag => bail!(
                        "{file}:{}: `{slot}` is a fact — facts become data- attributes \
                         on the fragment root, they do not fill content",
                        el.line
                    ),
                    _ if el.void => bail!(
                        "{file}:{}: content slot `{slot}` on void element <{}>",
                        el.line,
                        el.tag
                    ),
                    PartType::Text | PartType::Url | PartType::Html => {
                        if let Some(f) = &el.fragment {
                            bail!(
                                "{file}:{}: `{slot}` is a scalar; data-fragment=\"{f}\" \
                                 only applies to streams",
                                el.line
                            );
                        }
                    }
                    PartType::Stream(child) | PartType::Map(child) => {
                        if let Some(target) = el.fragment.as_deref() {
                            match self.map.get(target) {
                                None => bail!(
                                    "{file}:{}: data-fragment=\"{target}\" names no \
                                     fragment — have: {}",
                                    el.line,
                                    self.known_fragments()
                                ),
                                Some(frag) if frag.kind != child => bail!(
                                    "{file}:{}: `{slot}` holds `{child}` maps, but \
                                     data-fragment=\"{target}\" binds kind `{}`",
                                    el.line,
                                    frag.kind
                                ),
                                Some(_) => {}
                            }
                        }
                    }
                }
            } else if let Some(f) = &el.fragment {
                bail!(
                    "{file}:{}: data-fragment=\"{f}\" without data-slot",
                    el.line
                );
            }
            for a in &el.attrs {
                if let Attr::Slot(attr, part) = a {
                    match schemas
                        .get(kind)
                        .and_then(|s| s.iter().find(|(n, _)| n == part).map(|(_, t)| *t))
                    {
                        Some(PartType::Text | PartType::Url) => {}
                        Some(_) => bail!(
                            "{file}:{}: data-slot-{attr} must name a text part, \
                             `{part}` is not one",
                            el.line
                        ),
                        None => bail!(
                            "{file}:{}: unknown part `{part}` in data-slot-{attr} — \
                             `{kind}` has: {}",
                            el.line,
                            known_parts(schemas, kind)
                        ),
                    }
                }
            }
            self.validate_nodes(schemas, &el.children, kind, file)?;
        }
        Ok(())
    }

    fn known_fragments(&self) -> String {
        let v: Vec<&str> = self.map.keys().map(String::as_str).collect();
        grackle_markup::util::join_or_none(&v)
    }

    pub fn slot_tags(&self, name: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Some(f) = self.map.get(name) {
            collect_slot_tags(&f.nodes, &mut out);
        }
        out
    }

    pub fn render(&self, m: &PartMap) -> String {
        self.render_with(m, None)
    }

    pub fn render_body(&self, m: &PartMap) -> String {
        self.render_frag(m, None, false)
    }

    pub fn render_with(&self, m: &PartMap, variant: Option<&str>) -> String {
        self.render_frag(m, variant, true)
    }

    fn render_frag(&self, m: &PartMap, variant: Option<&str>, stamp_root: bool) -> String {
        let frag = variant
            .and_then(|v| self.map.get(&format!("{}--{v}", m.kind)))
            .or_else(|| self.map.get(m.kind));
        match frag {
            Some(frag) => {
                let mut out = String::new();
                self.render_nodes(&frag.nodes, m, &mut out, stamp_root);
                out
            }
            None => super::parts::canonical(m),
        }
    }

    fn render_nodes(&self, nodes: &[Node], m: &PartMap, out: &mut String, mut root: bool) {
        for n in nodes {
            match n {
                Node::Text { text, .. } => out.push_str(text),
                Node::Element(el) => {
                    self.render_element(el, m, out, root);
                    root = false;
                }
            }
        }
    }

    fn render_element(&self, el: &Element, m: &PartMap, out: &mut String, root: bool) {
        let part = match &el.slot {
            Some(slot) => match m.get(slot) {
                None => return,
                Some(Part::Text(s)) if s.is_empty() => return,
                Some(Part::Html(s)) if s.is_empty() => return,
                Some(Part::Stream(v)) if v.is_empty() => return,
                p => p,
            },
            None => None,
        };

        for a in &el.attrs {
            if let Attr::Slot(attr, pname) = a {
                if attr == "src" && !matches!(m.get(pname), Some(Part::Text(s)) if !s.is_empty()) {
                    return;
                }
            }
        }

        let start = out.len();
        out.push('<');
        out.push_str(&el.tag);
        for a in &el.attrs {
            match a {
                Attr::Literal(name, None) => {
                    let _ = write!(out, " {name}");
                }
                Attr::Literal(name, Some(v)) => {
                    let _ = write!(out, " {name}=\"{v}\"");
                }
                Attr::Slot(attr, pname) => {
                    if let Some(Part::Text(v)) = m.get(pname) {
                        if !v.is_empty() {
                            let v = match attr.as_str() {
                                "href" | "src" => encode_url(v),
                                _ => v.clone(),
                            };
                            let _ = write!(out, " {attr}=\"{}\"", esc(&v));
                        }
                    }
                }
            }
        }
        if let Some(slot) = &el.slot {
            let _ = write!(out, " data-slot=\"{slot}\"");
        }
        if root {
            let _ = write!(out, " data-kind=\"{}\"", m.kind);
            if !m.scope().is_empty() {
                let _ = write!(out, " data-scope=\"{}\"", esc(m.scope()));
            }
            for (name, p) in m.iter() {
                if matches!(p, Part::Flag(true)) {
                    let _ = write!(out, " data-{name}");
                }
            }
        }
        if el.void {
            out.push('>');
            return;
        }
        out.push('>');
        let body_start = out.len();

        match part {
            Some(Part::Text(s)) => out.push_str(&esc(s)),
            Some(Part::Html(s)) => out.push_str(s),
            Some(Part::Stream(v)) => {
                for item in v {
                    self.render_child(item, el, out);
                }
            }
            Some(Part::Map(sub)) => self.render_child(sub, el, out),
            Some(Part::Flag(_)) => unreachable!("flags cannot fill content (validated)"),
            None => self.render_nodes(&el.children, m, out, false),
        }

        if el.slot.is_none()
            && !root
            && !el.no_collapse
            && out[body_start..].trim().is_empty()
            && el.children.iter().any(|n| matches!(n, Node::Element(_)))
        {
            out.truncate(start);
            return;
        }

        let _ = write!(out, "</{}>", el.tag);
    }

    fn render_child(&self, child: &PartMap, el: &Element, out: &mut String) {
        let name = child
            .face()
            .or(el.fragment.as_deref())
            .unwrap_or(child.kind);
        match self.map.get(name) {
            Some(frag) => self.render_nodes(&frag.nodes, child, out, true),
            None => out.push_str(&super::parts::canonical(child)),
        }
    }
}

fn collect_slot_tags(nodes: &[Node], out: &mut Vec<(String, String)>) {
    for n in nodes {
        if let Node::Element(el) = n {
            if let Some(s) = &el.slot {
                out.push((s.clone(), el.tag.clone()));
            }
            collect_slot_tags(&el.children, out);
        }
    }
}

fn collect_slot_uses(nodes: &[Node], out: &mut Vec<SlotUse>) {
    for n in nodes {
        let Node::Element(el) = n else { continue };
        for a in &el.attrs {
            if let Attr::Slot(attr, part) = a {
                let is_url = attr == "href" || attr == "src";
                merge_slot_use(out, part, None, is_url, false);
            }
        }
        if let Some(slot) = &el.slot {
            merge_slot_use(out, slot, el.fragment.clone(), false, true);
        }
        collect_slot_uses(&el.children, out);
    }
}

fn merge_slot_use(
    out: &mut Vec<SlotUse>,
    part: &str,
    fragment: Option<String>,
    as_url_attr: bool,
    as_content: bool,
) {
    if let Some(u) = out.iter_mut().find(|u| u.part == part) {
        if u.fragment.is_none() {
            u.fragment = fragment;
        }
        u.as_url_attr |= as_url_attr;
        u.as_content |= as_content;
    } else {
        out.push(SlotUse {
            part: part.to_string(),
            fragment,
            as_url_attr,
            as_content,
        });
    }
}

pub(crate) fn is_phrasing_only(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "span"
            | "a"
            | "em"
            | "strong"
            | "small"
            | "time"
            | "abbr"
            | "b"
            | "i"
            | "code"
            | "label"
    )
}

fn known_parts(schemas: &crate::parts::Schemas, kind: &str) -> String {
    schemas
        .get(kind)
        .map(|s| s.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

fn known_kinds(schemas: &crate::parts::Schemas) -> String {
    schemas.kind_names().join(", ")
}

pub(crate) const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

struct Parser<'a> {
    s: &'a str,
    pos: usize,
    file: &'a str,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str, file: &'a str) -> Parser<'a> {
        Parser { s, pos: 0, file }
    }

    fn line(&self) -> usize {
        self.s[..self.pos].bytes().filter(|&b| b == b'\n').count() + 1
    }

    fn err(&self, msg: &str) -> anyhow::Error {
        anyhow::anyhow!("{}:{}: {msg}", self.file, self.line())
    }

    fn rest(&self) -> &'a str {
        &self.s[self.pos..]
    }

    fn eat(&mut self, prefix: &str) -> bool {
        if self.rest().starts_with(prefix) {
            self.pos += prefix.len();
            true
        } else {
            false
        }
    }

    fn parse_all(&mut self) -> Result<Vec<Node>> {
        let nodes = self.parse_nodes()?;
        if !self.rest().is_empty() {
            return Err(self.err("unexpected close tag with no open element"));
        }
        Ok(nodes)
    }

    fn parse_nodes(&mut self) -> Result<Vec<Node>> {
        let mut nodes = Vec::new();
        loop {
            if self.rest().is_empty() || self.rest().starts_with("</") {
                return Ok(nodes);
            }
            let line = self.line();
            if self.rest().starts_with("<!--") {
                let end = self
                    .rest()
                    .find("-->")
                    .ok_or_else(|| self.err("unterminated comment"))?;
                let text = self.rest()[..end + 3].to_string();
                nodes.push(Node::Text { text, line });
                self.pos += end + 3;
            } else if self.rest().starts_with("<!") {
                let end = self
                    .rest()
                    .find('>')
                    .ok_or_else(|| self.err("unterminated <! declaration"))?;
                let text = self.rest()[..end + 1].to_string();
                nodes.push(Node::Text { text, line });
                self.pos += end + 1;
            } else if self.rest().starts_with('<') {
                nodes.push(Node::Element(self.parse_element()?));
            } else {
                let end = self.rest().find('<').unwrap_or(self.rest().len());
                let text = self.rest()[..end].to_string();
                nodes.push(Node::Text { text, line });
                self.pos += end;
            }
        }
    }

    fn parse_element(&mut self) -> Result<Element> {
        let line = self.line();
        assert!(self.eat("<"));
        let tag = self.ident()?;
        if tag.is_empty() {
            return Err(self.err("expected a tag name after `<`"));
        }
        let mut el = Element {
            tag: tag.clone(),
            attrs: Vec::new(),
            slot: None,
            fragment: None,
            no_collapse: false,
            children: Vec::new(),
            void: VOID.contains(&tag.as_str()),
            line,
            inner: 0..0,
        };
        loop {
            self.skip_ws();
            if self.eat("/>") {
                el.void = true;
                return Ok(el);
            }
            if self.eat(">") {
                break;
            }
            let name = self.ident()?;
            if name.is_empty() {
                return Err(self.err("expected an attribute name"));
            }
            let value = if self.eat("=") {
                if !self.eat("\"") {
                    return Err(self.err(&format!("attribute `{name}` must be double-quoted")));
                }
                let end = self
                    .rest()
                    .find('"')
                    .ok_or_else(|| self.err("unterminated attribute value"))?;
                let v = self.rest()[..end].to_string();
                self.pos += end + 1;
                Some(v)
            } else {
                None
            };
            match name.as_str() {
                "data-slot" => {
                    el.slot = Some(value.ok_or_else(|| self.err("data-slot needs a value"))?)
                }
                "data-fragment" => {
                    el.fragment =
                        Some(value.ok_or_else(|| self.err("data-fragment needs a value"))?)
                }
                "data-no-collapse" => el.no_collapse = true,
                _ if name.starts_with("data-slot-") => {
                    let attr = name["data-slot-".len()..].to_string();
                    let part = value.ok_or_else(|| self.err(&format!("{name} needs a value")))?;
                    el.attrs.push(Attr::Slot(attr, part));
                }
                _ => el.attrs.push(Attr::Literal(name, value)),
            }
        }
        if el.void {
            return Ok(el);
        }
        el.inner.start = self.pos;
        if el.tag == "script" || el.tag == "style" {
            let close = format!("</{}>", el.tag);
            let end = self
                .rest()
                .find(&close)
                .ok_or_else(|| self.err(&format!("unterminated <{}>", el.tag)))?;
            el.children.push(Node::Text {
                text: self.rest()[..end].to_string(),
                line: self.line(),
            });
            el.inner.end = self.pos + end;
            self.pos += end + close.len();
            return Ok(el);
        }
        el.children = self.parse_nodes()?;
        el.inner.end = self.pos;
        if !self.eat("</") {
            return Err(self.err(&format!("<{}> is never closed", el.tag)));
        }
        let close = self.ident()?;
        if close != el.tag {
            return Err(self.err(&format!("</{close}> closes <{}>", el.tag)));
        }
        self.skip_ws();
        if !self.eat(">") {
            return Err(self.err("malformed close tag"));
        }
        Ok(el)
    }

    fn ident(&mut self) -> Result<String> {
        let end = self
            .rest()
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':'))
            .unwrap_or(self.rest().len());
        let id = self.rest()[..end].to_string();
        self.pos += end;
        Ok(id)
    }

    fn skip_ws(&mut self) {
        let end = self
            .rest()
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(self.rest().len());
        self.pos += end;
    }
}

#[cfg(test)]
mod binder_test;
