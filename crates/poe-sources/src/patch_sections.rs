//! Splits a patch-notes post body (a ProseMirror document) into sections and change lines.
//!
//! - Each heading starts a section. A section's `path` is its heading plus the headings above it,
//!   e.g. `["Content Update 1.0.0 …", "Ascendancy Changes", "Lich"]`.
//! - Each bullet becomes one [`ChangeLine`]. Nested bullets keep their parent bullets as `parents`,
//!   since GGG often writes `Fireball:` with the actual changes underneath.
//! - A spoiler block adds its bold first line (e.g. "Unique Items") to the path of the lines inside it.
//! - Prose paragraphs are kept as section notes.
//!
//! Every node is either used or recorded in [`ParseReport::skipped`] with a reason,
//! so a run can show exactly what it couldn't read.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// Heading titles from the top level down to this section. Empty for text before the first heading.
    pub path: Vec<String>,
    pub changes: Vec<ChangeLine>,
    /// Prose paragraphs in this section, in order.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChangeLine {
    pub text: String,
    /// Text of the enclosing bullets, outermost first.
    pub parents: Vec<String>,
    /// Spoiler label, when the bullet sits inside a spoiler block.
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkippedNode {
    /// Path of the section the node was in.
    pub path: Vec<String>,
    pub node_type: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ParseReport {
    pub sections: usize,
    pub change_lines: usize,
    pub notes: usize,
    pub skipped: Vec<SkippedNode>,
}

impl ParseReport {
    /// True when nothing was skipped for a reason other than being an image or empty.
    pub fn is_clean(&self) -> bool {
        self.skipped
            .iter()
            .all(|s| s.reason == REASON_IMAGE || s.reason == REASON_EMPTY)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitPost {
    pub sections: Vec<Section>,
    pub report: ParseReport,
}

const REASON_IMAGE: &str = "image";
const REASON_EMPTY: &str = "empty";

/// Splits a post body. Never fails: anything it can't use ends up in the report.
pub fn split(doc: &Value) -> SplitPost {
    let mut s = Splitter::default();
    match (doc.get("type").and_then(Value::as_str), doc.get("content")) {
        (Some("doc"), Some(Value::Array(nodes))) => {
            for node in nodes {
                s.top_level(node);
            }
        }
        _ => s.skip(doc, "document root is not a ProseMirror doc"),
    }
    s.finish()
}

#[derive(Default)]
struct Splitter {
    /// Heading stack as `(level, title)`.
    headings: Vec<(u64, String)>,
    sections: Vec<Section>,
    skipped: Vec<SkippedNode>,
}

impl Splitter {
    fn path(&self) -> Vec<String> {
        self.headings.iter().map(|(_, t)| t.clone()).collect()
    }

    fn current(&mut self) -> &mut Section {
        if self.sections.is_empty() {
            self.sections.push(Section {
                path: Vec::new(),
                changes: Vec::new(),
                notes: Vec::new(),
            });
        }
        self.sections.last_mut().expect("just ensured non-empty")
    }

    fn skip(&mut self, node: &Value, reason: &str) {
        self.skipped.push(SkippedNode {
            path: self.path(),
            node_type: node_type(node).unwrap_or("<none>").to_owned(),
            reason: reason.to_owned(),
        });
    }

    fn top_level(&mut self, node: &Value) {
        match node_type(node) {
            Some("heading") => self.heading(node),
            Some("bulletList" | "orderedList") => self.list(node, &[], None),
            Some("paragraph") => self.paragraph(node),
            Some("spoiler") => self.spoiler(node),
            Some(other) => self.skip(node, &format!("unknown node type {other:?}")),
            None => self.skip(node, "node has no type"),
        }
    }

    fn heading(&mut self, node: &Value) {
        let Some(level) = node.pointer("/attrs/level").and_then(Value::as_u64) else {
            return self.skip(node, "heading has no level");
        };
        let title = text_of(node);
        if title.is_empty() {
            return self.skip(node, REASON_EMPTY);
        }
        while self.headings.last().is_some_and(|(l, _)| *l >= level) {
            self.headings.pop();
        }
        self.headings.push((level, title));
        // An empty section created only to hold text before the first heading is dropped later.
        self.sections.push(Section {
            path: self.path(),
            changes: Vec::new(),
            notes: Vec::new(),
        });
    }

    fn paragraph(&mut self, node: &Value) {
        let text = text_of(node);
        if !text.is_empty() {
            self.current().notes.push(text);
        } else if contains_type(node, "image") {
            self.skip(node, REASON_IMAGE);
        } else {
            self.skip(node, REASON_EMPTY);
        }
    }

    fn spoiler(&mut self, node: &Value) {
        let children = children(node);
        let mut label = None;
        for (i, child) in children.iter().enumerate() {
            match node_type(child) {
                // The first paragraph is the spoiler's title; later ones are notes.
                Some("paragraph") if i == 0 => {
                    let text = text_of(child);
                    if text.is_empty() {
                        self.skip(child, REASON_EMPTY);
                    } else {
                        label = Some(text);
                    }
                }
                Some("paragraph") => self.paragraph(child),
                Some("bulletList" | "orderedList") => self.list(child, &[], label.clone()),
                Some(other) => self.skip(child, &format!("unknown node type {other:?} in spoiler")),
                None => self.skip(child, "node has no type"),
            }
        }
    }

    fn list(&mut self, node: &Value, parents: &[String], group: Option<String>) {
        for item in children(node) {
            if node_type(item) != Some("listItem") {
                self.skip(item, "list child is not a listItem");
                continue;
            }
            let mut text_parts = Vec::new();
            let mut nested = Vec::new();
            for child in children(item) {
                match node_type(child) {
                    Some("paragraph") => {
                        let t = text_of(child);
                        if !t.is_empty() {
                            text_parts.push(t);
                        } else if contains_type(child, "image") {
                            self.skip(child, REASON_IMAGE);
                        }
                    }
                    Some("bulletList" | "orderedList") => nested.push(child),
                    Some(other) => {
                        self.skip(child, &format!("unknown node type {other:?} in list item"))
                    }
                    None => self.skip(child, "node has no type"),
                }
            }
            let text = text_parts.join(" ");
            if text.is_empty() && nested.is_empty() {
                self.skip(item, REASON_EMPTY);
                continue;
            }
            if !text.is_empty() {
                let line = ChangeLine {
                    text: text.clone(),
                    parents: parents.to_vec(),
                    group: group.clone(),
                };
                self.current().changes.push(line);
            }
            let mut child_parents = parents.to_vec();
            if !text.is_empty() {
                child_parents.push(text);
            }
            for n in nested {
                self.list(n, &child_parents, group.clone());
            }
        }
    }

    fn finish(mut self) -> SplitPost {
        // Drop a leading untitled section if nothing landed in it.
        if self
            .sections
            .first()
            .is_some_and(|s| s.path.is_empty() && s.changes.is_empty() && s.notes.is_empty())
        {
            self.sections.remove(0);
        }
        let report = ParseReport {
            sections: self.sections.len(),
            change_lines: self.sections.iter().map(|s| s.changes.len()).sum(),
            notes: self.sections.iter().map(|s| s.notes.len()).sum(),
            skipped: self.skipped,
        };
        SplitPost {
            sections: self.sections,
            report,
        }
    }
}

fn node_type(node: &Value) -> Option<&str> {
    node.get("type").and_then(Value::as_str)
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn contains_type(node: &Value, ty: &str) -> bool {
    children(node)
        .iter()
        .any(|c| node_type(c) == Some(ty) || contains_type(c, ty))
}

/// Concatenated text of a node, with hard breaks as spaces and whitespace collapsed.
fn text_of(node: &Value) -> String {
    fn collect(node: &Value, out: &mut String) {
        match node_type(node) {
            Some("text") => out.push_str(node.get("text").and_then(Value::as_str).unwrap_or("")),
            Some("hardBreak") => out.push(' '),
            _ => children(node).iter().for_each(|c| collect(c, out)),
        }
    }
    let mut raw = String::new();
    collect(node, &mut raw);
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn p(text: &str) -> Value {
        json!({"type": "paragraph", "content": [{"type": "text", "text": text}]})
    }
    fn h(level: u64, text: &str) -> Value {
        json!({"type": "heading", "attrs": {"level": level}, "content": [{"type": "text", "text": text}]})
    }
    fn li(text: &str, nested: Option<Value>) -> Value {
        let mut content = vec![p(text)];
        content.extend(nested);
        json!({"type": "listItem", "content": content})
    }
    fn ul(items: Vec<Value>) -> Value {
        json!({"type": "bulletList", "content": items})
    }
    fn doc(nodes: Vec<Value>) -> Value {
        json!({"type": "doc", "content": nodes})
    }

    #[test]
    fn headings_nest_and_pop() {
        let out = split(&doc(vec![
            h(1, "Patch"),
            h(2, "Skills"),
            h(3, "Bow"),
            ul(vec![li("Bow change", None)]),
            h(2, "Items"),
            ul(vec![li("Item change", None)]),
        ]));
        let paths: Vec<Vec<String>> = out.sections.iter().map(|s| s.path.clone()).collect();
        assert_eq!(
            paths,
            vec![
                vec!["Patch".to_string()],
                vec!["Patch".into(), "Skills".into()],
                vec!["Patch".into(), "Skills".into(), "Bow".into()],
                vec!["Patch".into(), "Items".into()],
            ]
        );
        assert_eq!(out.sections[2].changes[0].text, "Bow change");
        assert_eq!(out.sections[3].changes[0].text, "Item change");
    }

    #[test]
    fn nested_bullets_keep_parents_and_spoilers_set_group() {
        let out = split(&doc(vec![
            h(2, "Skills"),
            ul(vec![li(
                "Fireball:",
                Some(ul(vec![li("Now deals 10% more damage.", None)])),
            )]),
            json!({"type": "spoiler", "content": [p("Unique Items"), ul(vec![li("Buffed Atziri's Step.", None)])]}),
        ]));
        let lines = &out.sections[0].changes;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1].text, "Now deals 10% more damage.");
        assert_eq!(lines[1].parents, vec!["Fireball:".to_string()]);
        assert_eq!(lines[2].group.as_deref(), Some("Unique Items"));
        assert!(out.report.is_clean());
    }

    #[test]
    fn unknown_nodes_are_reported_not_dropped() {
        let out = split(&doc(vec![
            h(2, "Skills"),
            json!({"type": "table", "content": []}),
            json!({"type": "paragraph", "content": [{"type": "image"}]}),
        ]));
        assert_eq!(out.report.skipped.len(), 2);
        assert!(out.report.skipped[0].reason.contains("table"));
        assert_eq!(out.report.skipped[0].path, vec!["Skills".to_string()]);
        assert_eq!(out.report.skipped[1].reason, REASON_IMAGE);
        assert!(!out.report.is_clean());
    }

    #[test]
    fn bad_root_is_reported() {
        let out = split(&json!("<p>html</p>"));
        assert!(out.sections.is_empty());
        assert_eq!(out.report.skipped.len(), 1);
    }

    #[test]
    fn text_collapses_whitespace_and_hard_breaks() {
        let node = json!({"type": "paragraph", "content": [
            {"type": "text", "text": "Lightning  Slam"}, {"type": "hardBreak"}, {"type": "text", "text": "nerfed "}
        ]});
        assert_eq!(text_of(&node), "Lightning Slam nerfed");
    }
}
