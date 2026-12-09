//! A small XML reader for the documents the library reads: NFO files, XMLTV guides and HDHomeRun lineups.
//! No namespaces or CDATA; comments are skipped, the five predefined entities and character references unescaped.

/// An element: its name, its attributes, its text and its child elements.
#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    attrs: Vec<(String, String)>,
    pub text: String,
    pub kids: Vec<Node>,
}

impl Node {
    fn new(tag: &str) -> Node {
        let tag = tag.trim_end_matches('/');
        let name = tag.split_whitespace().next().unwrap_or_default();
        Node { name: name.to_owned(), attrs: attributes(tag), text: String::new(), kids: Vec::new() }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// The descendants named `name`, in document order.
    pub fn all(&self, name: &str) -> Vec<&Node> {
        let mut found = Vec::new();
        for kid in &self.kids {
            if kid.name == name {
                found.push(kid);
            }
            found.extend(kid.all(name));
        }
        found
    }
}

/// The root element of a document.
pub fn tree(xml: &str) -> Option<Node> {
    // A comment may hold a `<`: dropped before the tags are split.
    let mut bare = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some((before, after)) = rest.split_once("<!--") {
        bare.push_str(before);
        rest = after.split_once("-->").map_or("", |(_, after)| after);
    }
    bare.push_str(rest);
    let mut stack: Vec<Node> = Vec::new();
    let mut text = "";
    for piece in bare.split('<').skip(1) {
        let (tag, after) = piece.split_once('>')?;
        let mut closed = None;
        if tag.starts_with('/') {
            let mut node = stack.pop()?;
            node.text = unescape(text.trim());
            closed = Some(node);
        } else if tag.ends_with('/') {
            closed = Some(Node::new(tag));
        } else if !tag.starts_with(['?', '!']) {
            stack.push(Node::new(tag));
        }
        if let Some(node) = closed {
            match stack.last_mut() {
                Some(parent) => parent.kids.push(node),
                None => return Some(node),
            }
        }
        text = after;
    }
    None
}

/// The `key="value"` pairs of a start tag, in order.
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut rest = tag;
    while let Some((key, after)) = rest.split_once('=') {
        let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
        let Some((value, next)) = after[1..].split_once(quote) else { break };
        pairs.push((key.split_whitespace().last().unwrap_or_default().to_owned(), unescape(value)));
        rest = next;
    }
    pairs
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let reference = rest[at + 1..].split_once(';').and_then(|(name, after)| Some((entity(name)?, after)));
        match reference {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

/// The character of `&name;`: a predefined entity, `#233` or `#xE9`.
fn entity(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "amp" => Some('&'),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tree;

    #[test]
    fn reads_attributes_and_text() {
        let root = tree(r#"<tv><channel id="a.b" x="1"><display-name>A &amp; B</display-name></channel></tv>"#).unwrap();
        let channel = &root.kids[0];
        assert_eq!((channel.attr("id"), channel.attr("x"), channel.attr("y")), (Some("a.b"), Some("1"), None));
        assert_eq!(channel.kids[0].text, "A & B");
    }

    #[test]
    fn skips_comments_and_reads_character_references() {
        let root = tree("<a><!-- 1 < 2 --><b>l&#39;&#xE9;t&#233; &amp;lt; &bogus; &</b></a>").unwrap();
        assert_eq!(root.kids[0].text, "l'été &lt; &bogus; &");
    }
}
