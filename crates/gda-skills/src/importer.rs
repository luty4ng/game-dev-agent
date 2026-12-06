//! One-click skill importer scanning Claude, Cursor, Codex, and Antigravity skill directories.

use std::path::{Path, PathBuf};

use gda_core::{GdaError, Result, SkillScope};
use serde::{Deserialize, Serialize};

use crate::parser::parse_skill_file;
use crate::scanner::{global_skills_dir, project_skills_dir};

/// Candidate external skill discovered on the local machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSkillCandidate {
    pub source_tool: String,
    pub name: String,
    pub description: String,
    pub source_dir: String,
}

/// Scans well-known external coding agent directories for importable `SKILL.md` folders.
#[must_use]
pub fn scan_external_skills() -> Vec<ExternalSkillCandidate> {
    let Some(user_dirs) = directories::UserDirs::new() else {
        return Vec::new();
    };
    let home = user_dirs.home_dir();

    let sources: [(&str, PathBuf); 4] = [
        ("Claude Code", home.join(".claude").join("skills")),
        ("Cursor", home.join(".cursor").join("skills")),
        ("Codex", home.join(".codex").join("skills")),
        (
            "Antigravity",
            home.join(".gemini").join("antigravity").join("skills"),
        ),
    ];

    let mut out = Vec::new();
    for (tool_name, dir) in sources {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let folder = entry.path();
            if !folder.is_dir() {
                continue;
            }
            let skill_md = folder.join("SKILL.md");
            if skill_md.is_file()
                && let Ok(parsed) = parse_skill_file(&skill_md)
            {
                let clean = dunce::canonicalize(&folder).unwrap_or(folder);
                out.push(ExternalSkillCandidate {
                    source_tool: tool_name.to_owned(),
                    name: parsed.name,
                    description: parsed.description,
                    source_dir: clean.to_string_lossy().into_owned(),
                });
            }
        }
    }

    out.sort_by(|a, b| {
        a.source_tool
            .cmp(&b.source_tool)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Copies one or more external skill folders into `~/.agents/skills` or `<project>/.agents/skills`.
///
/// # Errors
/// Returns an error if a source directory is invalid or cannot be copied.
pub fn import_skill_dirs(
    source_dirs: &[String],
    target_scope: SkillScope,
    project_root: Option<&Path>,
) -> Result<Vec<String>> {
    let dest_root = match target_scope {
        SkillScope::Project => {
            let root = project_root.ok_or_else(|| {
                GdaError::InvalidInput(
                    "project_id required for project-scope skill import".to_owned(),
                )
            })?;
            project_skills_dir(root)
        }
        _ => global_skills_dir(),
    };
    std::fs::create_dir_all(&dest_root)
        .map_err(|e| GdaError::Tool(format!("creating skills directory: {e}")))?;

    let mut imported = Vec::new();
    for raw in source_dirs {
        let src = PathBuf::from(raw.trim());
        let src_dir = if src.is_file()
            && src
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"))
        {
            src.parent().unwrap_or(&src).to_path_buf()
        } else {
            src
        };

        if !src_dir.join("SKILL.md").is_file() {
            return Err(GdaError::InvalidInput(format!(
                "'{}' does not contain a SKILL.md file",
                src_dir.display()
            )));
        }

        let folder_name = src_dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| GdaError::InvalidInput("invalid skill folder name".to_owned()))?;
        let dest = dest_root.join(folder_name);
        copy_dir_recursive(&src_dir, &dest)?;
        imported.push(folder_name.to_owned());
    }

    Ok(imported)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)
        .map_err(|e| GdaError::Tool(format!("creating '{}': {e}", dst.display())))?;
    let rd = std::fs::read_dir(src)
        .map_err(|e| GdaError::Tool(format!("reading '{}': {e}", src.display())))?;
    for entry in rd.flatten() {
        let ty = entry
            .file_type()
            .map_err(|e| GdaError::Tool(e.to_string()))?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if ty.is_file() {
            std::fs::copy(entry.path(), &target)
                .map_err(|e| GdaError::Tool(format!("copying file: {e}")))?;
        }
    }
    Ok(())
}
