//! A small YAML tree for CI files, where every scalar is text.
//!
//! Aliases share their node instead of copying it, so a file with nested aliases cannot
//! grow in memory.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use anyhow::{Result, bail};
use saphyr_parser::{Event, Parser};

/// Far above any real CI file. They keep a hostile one from exhausting memory or the stack.
const MAX_BYTES: usize = 256 * 1024;
const MAX_DEPTH: usize = 64;
const MAX_TEXTS: usize = 2_000;

#[derive(Debug)]
pub enum Node {
    Text(String),
    List(Vec<Rc<Node>>),
    Map(BTreeMap<String, Rc<Node>>),
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(entries) => entries.get(key).map(Rc::as_ref),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Node::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The items of a list. Anything else has none.
    pub fn items(&self) -> impl Iterator<Item = &Node> {
        let items = match self {
            Node::List(items) => items.as_slice(),
            _ => &[],
        };
        items.iter().map(Rc::as_ref)
    }

    /// The values of a map. Anything else has none.
    pub fn values(&self) -> impl Iterator<Item = &Node> {
        let entries = match self {
            Node::Map(entries) => Some(entries),
            _ => None,
        };
        entries.into_iter().flatten().map(|(_, node)| node.as_ref())
    }

    /// The text, or all the texts of a list and the lists inside it.
    pub fn texts(&self) -> Vec<&str> {
        let mut texts = Vec::new();
        let mut pending = vec![self];
        for _ in 0..MAX_TEXTS {
            match pending.pop() {
                Some(Node::Text(text)) => texts.push(text.as_str()),
                Some(Node::List(items)) => pending.extend(items.iter().rev().map(Rc::as_ref)),
                Some(Node::Map(_)) => {}
                None => break,
            }
        }
        texts
    }
}

/// A list or map that is still open, with the anchor that names it.
enum Open {
    List(usize, Vec<Rc<Node>>),
    Map(usize, BTreeMap<String, Rc<Node>>, Option<String>),
}

/// Reads the first document. An empty file is an empty text.
pub fn parse(text: &str) -> Result<Rc<Node>> {
    if text.len() > MAX_BYTES {
        bail!("the file is too large");
    }
    let empty = || Rc::new(Node::Text(String::new()));
    let mut anchors: HashMap<usize, Rc<Node>> = HashMap::new();
    let mut open: Vec<Open> = Vec::new();
    for event in Parser::new_from_str(text) {
        let (anchor, node) = match event?.0 {
            Event::SequenceStart(anchor, _) => {
                open.push(Open::List(anchor, Vec::new()));
                (0, None)
            }
            Event::MappingStart(anchor, _) => {
                open.push(Open::Map(anchor, BTreeMap::new(), None));
                (0, None)
            }
            Event::SequenceEnd | Event::MappingEnd => match open.pop() {
                Some(Open::List(anchor, items)) => (anchor, Some(Rc::new(Node::List(items)))),
                Some(Open::Map(anchor, mut entries, _)) => {
                    merge(&mut entries);
                    (anchor, Some(Rc::new(Node::Map(entries))))
                }
                None => (0, None),
            },
            Event::Scalar(value, _, anchor, _) => {
                (anchor, Some(Rc::new(Node::Text(value.into_owned()))))
            }
            Event::Alias(anchor) => (0, Some(anchors.get(&anchor).cloned().unwrap_or_else(empty))),
            _ => (0, None),
        };
        if open.len() > MAX_DEPTH {
            bail!("the file has too many levels");
        }
        let Some(node) = node else {
            continue;
        };
        if anchor > 0 {
            anchors.insert(anchor, node.clone());
        }
        match open.last_mut() {
            None => return Ok(node),
            Some(Open::List(_, items)) => items.push(node),
            Some(Open::Map(_, entries, key)) => match key.take() {
                Some(key) => {
                    entries.insert(key, node);
                }
                None => *key = Some(node.text().unwrap_or_default().to_owned()),
            },
        }
    }
    Ok(empty())
}

/// Applies `<<: *other`. Keys of the map itself win.
fn merge(entries: &mut BTreeMap<String, Rc<Node>>) {
    let Some(merged) = entries.remove("<<") else {
        return;
    };
    let sources = std::iter::once(merged.as_ref()).chain(merged.items());
    for source in sources {
        if let Node::Map(source) = source {
            for (key, node) in source {
                entries.entry(key.clone()).or_insert_with(|| node.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_scripts_with_anchors() {
        let text = "
.base: &base
  image: node
  script: &steps [a, 'b # c']
job:
  <<: *base
  image: python
  script:
    - *steps
    - |
      d
      e
";
        let root = parse(text).unwrap();
        let job = root.get("job").unwrap();
        assert_eq!(job.get("image").unwrap().text(), Some("python"));
        assert_eq!(job.get("script").unwrap().texts(), ["a", "b # c", "d\ne\n"]);
        let merged = parse("a: &a {x: 1}\nb: {<<: [*a]}").unwrap();
        assert!(merged.get("b").unwrap().get("x").is_some());
    }

    #[test]
    fn hostile_files_are_harmless() {
        assert!(parse(&"[".repeat(10_000)).is_err());
        assert!(parse("a: [").is_err());
        let mut text = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..30 {
            let item = format!("*a{}, ", level - 1);
            text += &format!("a{level}: &a{level} [{}]\n", item.repeat(10));
        }
        let root = parse(&text).unwrap();
        assert!(root.get("a29").unwrap().texts().len() <= MAX_TEXTS);
    }
}
