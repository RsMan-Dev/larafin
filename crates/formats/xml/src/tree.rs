use crate::text::unescape;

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

    #[test]
    fn comment_before_the_root_holds_a_less_than_sign() {
        let root = tree("<!-- 1 < 2 --><r>x</r>").unwrap();
        assert_eq!((root.name.as_str(), root.text.as_str()), ("r", "x"));
    }

    #[test]
    fn empty_elements_have_no_text_and_no_children() {
        let root = tree("<a><b></b><c/></a>").unwrap();
        assert_eq!(root.kids.len(), 2);
        assert_eq!((root.kids[0].name.as_str(), root.kids[0].text.as_str()), ("b", ""));
        assert!(root.kids[1].kids.is_empty());
    }

    #[test]
    fn attribute_values_keep_the_other_kind_of_quote() {
        let root = tree(r#"<a x='it&apos;s "q"' y="a'b"/>"#).unwrap();
        assert_eq!((root.attr("x"), root.attr("y")), (Some("it's \"q\""), Some("a'b")));
    }

    #[test]
    fn all_lists_descendants_in_document_order() {
        let root = tree(r#"<a><b n="1"><b n="2"/></b><c><b n="3"/></c></a>"#).unwrap();
        let numbers: Vec<_> = root.all("b").iter().filter_map(|node| node.attr("n")).collect();
        assert_eq!(numbers, ["1", "2", "3"]);
    }

    #[test]
    fn all_is_empty_when_no_element_has_the_name() {
        let root = tree("<a><b/></a>").unwrap();
        assert!(root.all("x").is_empty());
    }

    #[test]
    fn empty_document_has_no_root() {
        assert!(tree("").is_none());
    }

    #[test]
    fn blank_document_has_no_root() {
        assert!(tree("   \n").is_none());
    }

    #[test]
    fn comment_only_document_has_no_root() {
        assert!(tree("<!-- nothing here -->").is_none());
    }

    #[test]
    fn truncated_document_has_no_root() {
        assert!(tree("<a><b>x</b>").is_none());
    }

    #[test]
    fn unfinished_start_tag_has_no_root() {
        assert!(tree("<a").is_none());
    }
}
