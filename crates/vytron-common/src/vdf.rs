//! Minimal Valve Data Format (VDF/ACF) reader.
//!
//! Steam uses this format for `libraryfolders.vdf` and `appmanifest_*.acf`.
//! VYTRON needs two things: every value of a given key, and the flat scalar
//! key/value pairs of a document. A small recursive-descent parser provides both
//! without a third-party dependency.

use std::collections::BTreeMap;

/// Structural token.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Quoted(String),
    Open,
    Close,
}

/// One node: a key with either a scalar value or child nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdfNode {
    pub key: String,
    pub value: Option<String>,
    pub children: Vec<VdfNode>,
}

impl VdfNode {
    /// Depth-first iterator over scalar entries.
    fn collect_scalars(&self, out: &mut Vec<(String, String)>) {
        if let Some(value) = &self.value {
            out.push((self.key.clone(), value.clone()));
        }
        for child in &self.children {
            child.collect_scalars(out);
        }
    }
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut in_line_comment = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_line_comment {
            if ch == '\n' {
                in_line_comment = false;
            }
            continue;
        }
        if in_quotes {
            if escaped {
                current.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                tokens.push(Token::Quoted(std::mem::take(&mut current)));
                in_quotes = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '/' if chars.peek() == Some(&'/') => in_line_comment = true,
            _ => {}
        }
    }
    tokens
}

fn parse_block(tokens: &[Token], index: &mut usize) -> Vec<VdfNode> {
    let mut nodes = Vec::new();
    while *index < tokens.len() {
        match &tokens[*index] {
            Token::Close => {
                *index += 1;
                break;
            }
            Token::Open => {
                // Stray opening brace: skip it rather than failing.
                *index += 1;
            }
            Token::Quoted(key) => {
                let key = key.clone();
                *index += 1;
                match tokens.get(*index) {
                    Some(Token::Open) => {
                        *index += 1;
                        let children = parse_block(tokens, index);
                        nodes.push(VdfNode {
                            key,
                            value: None,
                            children,
                        });
                    }
                    Some(Token::Quoted(value)) => {
                        let value = value.clone();
                        *index += 1;
                        nodes.push(VdfNode {
                            key,
                            value: Some(value),
                            children: Vec::new(),
                        });
                    }
                    _ => nodes.push(VdfNode {
                        key,
                        value: None,
                        children: Vec::new(),
                    }),
                }
            }
        }
    }
    nodes
}

/// Parse a document into its top-level nodes.
pub fn parse(text: &str) -> Vec<VdfNode> {
    let tokens = tokenize(text);
    let mut index = 0;
    parse_block(&tokens, &mut index)
}

/// Every quoted token in the document, in order (sufficient for `"path" "…"`).
pub fn tokens(text: &str) -> Vec<String> {
    tokenize(text)
        .into_iter()
        .filter_map(|token| match token {
            Token::Quoted(value) => Some(value),
            _ => None,
        })
        .collect()
}

/// All values that follow `key` (case-insensitive), at any depth.
pub fn values_for_key(text: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut scalars = Vec::new();
    for node in parse(text) {
        node.collect_scalars(&mut scalars);
    }
    for (candidate, value) in scalars {
        if candidate.eq_ignore_ascii_case(key) {
            out.push(value);
        }
    }
    out
}

/// Flat scalar map with lower-cased keys (first occurrence wins).
pub fn pairs(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut scalars = Vec::new();
    for node in parse(text) {
        node.collect_scalars(&mut scalars);
    }
    for (key, value) in scalars {
        map.entry(key.to_ascii_lowercase()).or_insert(value);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "/home/user/.local/share/Steam"
        "apps" { "440" "25000000000" }
    }
    "1"
    {
        "path"      "D:\\Games\\SteamLibrary"
    }
}
"#;

    const MANIFEST: &str = r#"
"AppState"
{
    "appid"     "440"
    "name"      "Team Fortress 2"
    "installdir"        "Team Fortress 2"
    "SizeOnDisk"        "26344837124"
    "UserConfig"
    {
        "language"      "english"
    }
}
"#;

    #[test]
    fn extracts_all_paths_from_nested_library_file() {
        let paths = values_for_key(LIBRARY, "path");
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], "/home/user/.local/share/Steam");
        assert_eq!(paths[1], "D:\\Games\\SteamLibrary");
    }

    #[test]
    fn parses_app_manifest_with_nested_blocks() {
        let fields = pairs(MANIFEST);
        assert_eq!(fields.get("appid").map(String::as_str), Some("440"));
        assert_eq!(
            fields.get("name").map(String::as_str),
            Some("Team Fortress 2")
        );
        assert_eq!(
            fields.get("installdir").map(String::as_str),
            Some("Team Fortress 2")
        );
        assert_eq!(
            fields.get("sizeondisk").map(String::as_str),
            Some("26344837124")
        );
        // Nested values are still reachable.
        assert_eq!(fields.get("language").map(String::as_str), Some("english"));
    }

    #[test]
    fn parses_nested_structure_faithfully() {
        let nodes = parse(MANIFEST);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].key, "AppState");
        assert_eq!(nodes[0].children[0].key, "appid");
    }

    #[test]
    fn handles_empty_and_broken_input() {
        assert!(tokens("").is_empty());
        assert!(tokens("\"unterminated").is_empty());
        assert!(values_for_key("", "path").is_empty());
        // Unbalanced braces must not panic.
        let _ = parse("{\"a\" { \"b\" }");
        let _ = parse("}}}");
    }

    #[test]
    fn ignores_comments_and_escapes() {
        let text = "// comment\n\"key\" \"va\\\"lue\" // trailing";
        let tokens = tokens(text);
        assert_eq!(tokens[0], "key");
        assert_eq!(tokens[1], "va\"lue");
    }
}
