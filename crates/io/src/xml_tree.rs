//! A small XML document as a tree of elements, for readers that look things up by name (E57's XML
//! part, MatML). Names lose their namespace prefix. Text has its entity references resolved: quick-xml
//! reports `&amp;` and `&#176;` as events of their own, so a reader that only takes text events loses
//! them. Caps on the element count and depth make hostile input an error, never a hang.

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};

/// An element: its name (without a namespace prefix), its attributes, its text and the elements in it.
#[derive(Debug, Default)]
pub(crate) struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Every element in this one with the given name, in file order.
    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Why a document isn't read. Each reads after "the XML" (or "the XML part").
#[derive(Debug, PartialEq, thiserror::Error)]
pub(crate) enum XmlError {
    #[error("cannot be read: {0}")]
    Read(String),
    #[error("has too many elements or nests them too deeply")]
    TooBig,
    #[error("closes an element it never opened")]
    Unopened,
    #[error("ends inside an element")]
    Unclosed,
}

fn element(e: &BytesStart) -> Node {
    let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
    let attrs = e
        .attributes()
        .flatten()
        .map(|a| {
            let k = String::from_utf8_lossy(a.key.local_name().as_ref()).to_string();
            let v = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|v| v.to_string())
                .unwrap_or_else(|_| String::from_utf8_lossy(&a.value).to_string());
            (k, v)
        })
        .collect();
    Node { name, attrs, ..Node::default() }
}

/// The document's elements, under a nameless root: at most `max_elements` of them, nested at most
/// `max_depth` deep. An entity other than XML's five and character references is refused.
pub(crate) fn parse(text: &str, max_elements: usize, max_depth: usize) -> Result<Node, XmlError> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut count = 0usize;
    loop {
        let event = reader.read_event().map_err(|e| XmlError::Read(e.to_string()))?;
        match event {
            Event::Start(_) | Event::Empty(_) if count >= max_elements || stack.len() > max_depth => return Err(XmlError::TooBig),
            Event::Start(e) => {
                count += 1;
                stack.push(element(&e));
            }
            Event::Empty(e) => {
                count += 1;
                let node = element(&e);
                stack.last_mut().ok_or(XmlError::Unopened)?.children.push(node);
            }
            Event::End(_) => {
                let node = stack.pop().ok_or(XmlError::Unopened)?;
                stack.last_mut().ok_or(XmlError::Unopened)?.children.push(node);
            }
            Event::Text(t) => {
                let text = t.decode().map_err(|e| XmlError::Read(e.to_string()))?;
                if let Some(n) = stack.last_mut() {
                    n.text.push_str(&text);
                }
            }
            Event::CData(t) => {
                if let Some(n) = stack.last_mut() {
                    n.text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::GeneralRef(r) => {
                let resolved = match r.resolve_char_ref().map_err(|e| XmlError::Read(e.to_string()))? {
                    Some(c) => c.to_string(),
                    None => {
                        let name = r.decode().map_err(|e| XmlError::Read(e.to_string()))?;
                        resolve_predefined_entity(&name).ok_or_else(|| XmlError::Read(format!("unknown entity &{name};")))?.to_string()
                    }
                };
                if let Some(n) = stack.last_mut() {
                    n.text.push_str(&resolved);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    match (stack.pop(), stack.is_empty()) {
        (Some(document), true) => Ok(document),
        _ => Err(XmlError::Unclosed),
    }
}
