use std::ops::Range;

use roxmltree::{Document, Node};

use super::{FieldStatus, Source};

pub(super) fn validate_key(key: &[String]) -> Result<(), &'static str> {
    if key.len() < 2 {
        return Err("XML key must contain the root and a child element name");
    }
    for name in key {
        let mut bytes = name.bytes();
        if !bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        {
            return Err("XML key must use unqualified ASCII element names");
        }
    }
    Ok(())
}

pub(super) fn status(
    input: &str,
    key: &[String],
    source: Option<&Source>,
) -> Result<FieldStatus, &'static str> {
    let doc = parse(input)?;
    let target = select(&doc, key, source)?.and_then(|(_, target)| target);
    Ok(match target {
        Some((_, true)) => FieldStatus::Set,
        Some((_, false)) if source.is_some() => FieldStatus::UrlWithoutToken,
        _ => FieldStatus::NotSet,
    })
}

pub(super) fn edit(
    mut input: String,
    key: &[String],
    source: Option<&Source>,
    value: &str,
) -> Result<Option<String>, &'static str> {
    let doc = parse(&input)?;
    let name = key.last().unwrap();
    let Some((parent, target)) = select(&doc, key, source)? else {
        return if value.is_empty() {
            Ok(None)
        } else {
            Err("XML parent element does not exist")
        };
    };

    let (range, replacement) = if value.is_empty() {
        let Some((node, is_set)) = target else {
            return Ok(None);
        };
        if source.is_some() {
            (node.range(), String::new())
        } else if is_set {
            (content_range(&input, node), String::new())
        } else {
            return Ok(None);
        }
    } else {
        let composed;
        let value = if let Some(source) = source {
            composed = source.compose(value);
            composed.as_str()
        } else {
            value
        };
        if target.is_some_and(|(node, _)| node.text() == Some(value)) {
            return Ok(Some(input));
        }
        let escaped = escape_text(value)?;
        match target {
            Some((node, _)) => replace_content(&input, node, name, &escaped, false),
            None => {
                let child = format!("<{name}>{escaped}</{name}>");
                replace_content(&input, parent, &key[key.len() - 2], &child, true)
            }
        }
    };
    input.replace_range(range, &replacement);
    Ok(Some(input))
}

fn parse(input: &str) -> Result<Document<'_>, &'static str> {
    let invalid = "invalid or unsupported XML";
    let doc = Document::parse(input).map_err(|_| invalid)?;
    let declaration = input
        .trim_start_matches('\u{feff}')
        .strip_prefix("<?xml")
        .filter(|text| text.starts_with([' ', '\t', '\r', '\n']))
        .and_then(|text| text.split_once("?>"));
    if let Some((attributes, _)) = declaration {
        // The tree parser validates declarations but does not expose their encoding.
        let header = format!("<declaration{attributes}/>");
        let header = Document::parse(&header).map_err(|_| invalid)?;
        if header
            .root_element()
            .attribute("encoding")
            .is_some_and(|enc| !enc.eq_ignore_ascii_case("UTF-8"))
        {
            return Err("XML declaration must specify UTF-8 or omit the encoding");
        }
    }
    Ok(doc)
}

type Selection<'doc, 'input> = (Node<'doc, 'input>, Option<(Node<'doc, 'input>, bool)>);

fn select<'doc, 'input>(
    doc: &'doc Document<'input>,
    key: &[String],
    source: Option<&Source>,
) -> Result<Option<Selection<'doc, 'input>>, &'static str> {
    let (name, ancestors) = key.split_last().unwrap();
    let mut parent = doc.root();
    for name in ancestors {
        let mut matches = named_children(parent, name);
        let Some(node) = matches.next().transpose()? else {
            return Ok(None);
        };
        if matches.next().transpose()?.is_some() {
            return Err("duplicate XML parent element");
        }
        parent = node;
    }
    let mut target = None;
    for node in named_children(parent, name) {
        let node = node?;
        let is_set = if let Some(source) = source {
            let text: String = node
                .children()
                .filter(Node::is_text)
                .filter_map(|child| child.text())
                .collect();
            let Some(is_set) = source.token_status(&text)? else {
                continue;
            };
            is_set
        } else {
            node.text().is_some_and(|text| !text.is_empty())
        };
        if target.is_some() {
            return Err("duplicate matching XML elements");
        }
        if node.children().any(|child| !child.is_text()) {
            return Err("selected XML element must contain only text");
        }
        target = Some((node, is_set));
    }
    Ok(Some((parent, target)))
}

fn named_children<'doc, 'input>(
    parent: Node<'doc, 'input>,
    name: &str,
) -> impl Iterator<Item = Result<Node<'doc, 'input>, &'static str>> {
    parent
        .children()
        .filter(move |node| node.tag_name().name() == name)
        .map(|node| {
            if node.tag_name().namespace().is_some() {
                Err("namespaced XML element matches an unqualified key name")
            } else {
                Ok(node)
            }
        })
}

fn content_range(input: &str, node: Node<'_, '_>) -> Range<usize> {
    let range = node.range();
    let tag = &input[range.clone()];
    let close = range.start + tag.rfind("</").unwrap();
    let mut quote = None;
    for (offset, byte) in tag.bytes().enumerate() {
        match (byte, quote) {
            (byte, Some(delimiter)) if byte == delimiter => quote = None,
            (b'\'' | b'"', None) => quote = Some(byte),
            (b'>', None) => return range.start + offset + 1..close,
            _ => {}
        }
    }
    unreachable!("a parsed element has a closing bracket")
}

fn replace_content(
    input: &str,
    node: Node<'_, '_>,
    name: &str,
    value: &str,
    append: bool,
) -> (Range<usize>, String) {
    let end = node.range().end;
    if input[..end].ends_with("/>") {
        return (end - 2..end, format!(">{value}</{name}>"));
    }
    let mut range = content_range(input, node);
    if append {
        range.start = range.end;
    }
    (range, value.to_owned())
}

fn escape_text(value: &str) -> Result<String, &'static str> {
    let mut escaped = String::new();
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\r' => escaped.push_str("&#13;"),
            '\t' | '\n' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'.. => {
                escaped.push(character);
            }
            _ => return Err("secret input contains characters that XML cannot store"),
        }
    }
    Ok(escaped)
}
