//! Tolerant `SKILL.md` YAML frontmatter parser.

use std::path::Path;

/// Parsed metadata and markdown body extracted from a `SKILL.md` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSkill {
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub body: String,
}

/// Parses a `SKILL.md` document tolerating extra or non-standard YAML frontmatter fields.
#[must_use]
pub fn parse_skill_markdown(raw: &str, fallback_name: &str) -> ParsedSkill {
    let trimmed = raw.trim_start_matches('\u{feff}');
    let mut name = fallback_name.to_owned();
    let mut description = String::new();
    let mut tags: Vec<String> = Vec::new();
    let mut body = trimmed.to_owned();

    if let Some(rest) = trimmed.strip_prefix("---")
        && let Some(rest_after_nl) = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix('\n'))
        && let Some(end_idx) = find_frontmatter_end(rest_after_nl)
    {
        let fm_raw = &rest_after_nl[..end_idx];
        let after = &rest_after_nl[end_idx..];
        let body_start = after
            .strip_prefix("\r\n---")
            .or_else(|| after.strip_prefix("\n---"))
            .or_else(|| after.strip_prefix("---"))
            .unwrap_or(after);
        body = body_start.trim_start_matches(['\r', '\n']).to_owned();

        if let Ok(val) = serde_yaml::from_str::<serde_yaml::Value>(fm_raw) {
            if let Some(n) = val.get("name").and_then(serde_yaml::Value::as_str)
                && !n.trim().is_empty()
            {
                name = n.trim().to_owned();
            }
            if let Some(d) = val.get("description").and_then(serde_yaml::Value::as_str) {
                description = d.trim().to_owned();
            }
            if let Some(t) = val.get("tags") {
                if let Some(seq) = t.as_sequence() {
                    for item in seq {
                        if let Some(s) = item.as_str() {
                            tags.push(s.trim().to_owned());
                        }
                    }
                } else if let Some(s) = t.as_str() {
                    for part in s.split(',') {
                        let p = part.trim();
                        if !p.is_empty() {
                            tags.push(p.to_owned());
                        }
                    }
                }
            }
        }
    }

    if description.is_empty() {
        description = body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("Skill instructions")
            .chars()
            .take(180)
            .collect();
    }

    ParsedSkill {
        name,
        description,
        tags,
        body,
    }
}

fn find_frontmatter_end(s: &str) -> Option<usize> {
    if s.starts_with("---") {
        return Some(0);
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let next = i + 1;
            if s[next..].starts_with("---") {
                let after = &s[next + 3..];
                if after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n") {
                    // Return index before `\r\n` or `\n`
                    return Some(if i > 0 && bytes[i - 1] == b'\r' {
                        i - 1
                    } else {
                        i
                    });
                }
            }
        }
        i += 1;
    }
    None
}

/// Reads and parses a `SKILL.md` file from disk, using its parent folder name as fallback name.
///
/// # Errors
/// Returns an error if the file cannot be read.
pub fn parse_skill_file(skill_md_path: &Path) -> gda_core::Result<ParsedSkill> {
    let raw = std::fs::read_to_string(skill_md_path).map_err(|e| {
        gda_core::GdaError::Tool(format!("reading '{}': {e}", skill_md_path.display()))
    })?;
    let fallback = skill_md_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("unnamed-skill");
    Ok(parse_skill_markdown(&raw, fallback))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_tolerant_frontmatter() {
        let doc = "---\nname: unity-urp-helper\ndescription: >-\n  Diagnose URP shader issues\ntags: [unity, shader]\nextra_custom: 123\n---\n\n# URP Guide\nCheck render features.\n";
        let parsed = parse_skill_markdown(doc, "fallback");
        assert_eq!(parsed.name, "unity-urp-helper");
        assert_eq!(parsed.description, "Diagnose URP shader issues");
        assert_eq!(parsed.tags, vec!["unity", "shader"]);
        assert!(parsed.body.contains("# URP Guide"));
    }
}
