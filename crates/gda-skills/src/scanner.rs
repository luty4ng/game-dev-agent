//! Multi-scope `SKILL.md` discovery (Project > Global > Built-in) and full body loader.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gda_core::{GdaError, Result, SkillInfo, SkillScope};

use crate::parser::{parse_skill_file, parse_skill_markdown};

const BUILTIN_SKILLS: &[(&str, &str)] = &[
    (
        "gamedev-triage",
        "---\nname: gamedev-triage\ndescription: Systematic game engineering debugging workflow for Unity, Unreal, and Godot build/runtime issues.\ntags: [gamedev, debugging]\n---\n\n# GameDev Triage Workflow\n\n1. Inspect engine project files first (`ProjectSettings/`, `*.uproject`, `project.godot`) without scanning cache directories (`Library/`, `Intermediate/`, `.godot/`).\n2. Check compiler logs and reproduce via `run_command` or `git_status_diff`.\n3. Propose minimal, targeted diffs and verify compilation before finishing.\n",
    ),
    (
        "mcp-engine-workflow",
        "---\nname: mcp-engine-workflow\ndescription: Best practices for coordinating UnityMCP, BlenderMCP, and UnrealMCP tools safely inside GameDev Agent.\ntags: [mcp, unity, blender, unreal]\n---\n\n# Game Engine MCP Workflow\n\n- Always query scene hierarchy or object summaries before mutating transforms, shaders, or prefabs.\n- Prefer incremental, verifiable scene edits and check engine console output after applying script or asset changes.\n",
    ),
];

/// Returns the default global skills directory `%USERPROFILE%\.agents\skills`.
#[must_use]
pub fn global_skills_dir() -> PathBuf {
    if let Some(base) = directories::UserDirs::new() {
        return base.home_dir().join(".agents").join("skills");
    }
    PathBuf::from(".agents").join("skills")
}

/// Returns the project-level skills directory `<project_root>\.agents\skills`.
#[must_use]
pub fn project_skills_dir(project_root: &Path) -> PathBuf {
    project_root.join(".agents").join("skills")
}

/// Discovers all available skills across Built-in, Global, and optional Project scopes,
/// applying persisted `(enabled, pinned)` overrides from SQLite.
#[must_use]
pub fn discover_skills(
    project_id: Option<&str>,
    project_root: Option<&Path>,
    persisted_states: &BTreeMap<String, (bool, bool)>,
) -> Vec<SkillInfo> {
    let mut results = Vec::new();

    // 1. Project-level skills (highest priority)
    if let (Some(pid), Some(root)) = (project_id, project_root) {
        let dir = project_skills_dir(root);
        for (skill_md, parsed) in scan_skill_dir(&dir) {
            let key = format!("project:{pid}:{}", parsed.name);
            let (enabled, pinned) = persisted_states.get(&key).copied().unwrap_or((true, false));
            results.push(SkillInfo {
                skill_key: key,
                name: parsed.name,
                description: parsed.description,
                tags: parsed.tags,
                scope: SkillScope::Project,
                project_id: Some(pid.to_owned()),
                path: skill_md.to_string_lossy().into_owned(),
                enabled,
                pinned,
            });
        }
    }

    // 2. Global skills (~/.agents/skills)
    let global_dir = global_skills_dir();
    for (skill_md, parsed) in scan_skill_dir(&global_dir) {
        let key = format!("global:{}", parsed.name);
        let (enabled, pinned) = persisted_states.get(&key).copied().unwrap_or((true, false));
        results.push(SkillInfo {
            skill_key: key,
            name: parsed.name,
            description: parsed.description,
            tags: parsed.tags,
            scope: SkillScope::Global,
            project_id: None,
            path: skill_md.to_string_lossy().into_owned(),
            enabled,
            pinned,
        });
    }

    // 3. Built-in skills
    for (slug, raw) in BUILTIN_SKILLS {
        let parsed = parse_skill_markdown(raw, slug);
        let key = format!("builtin:{}", parsed.name);
        let (enabled, pinned) = persisted_states.get(&key).copied().unwrap_or((true, false));
        results.push(SkillInfo {
            skill_key: key,
            name: parsed.name,
            description: parsed.description,
            tags: parsed.tags,
            scope: SkillScope::Builtin,
            project_id: None,
            path: format!("builtin://{slug}/SKILL.md"),
            enabled,
            pinned,
        });
    }

    results.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| scope_rank(a.scope).cmp(&scope_rank(b.scope)))
            .then_with(|| a.name.cmp(&b.name))
    });
    results
}

const fn scope_rank(scope: SkillScope) -> u8 {
    match scope {
        SkillScope::Project => 0,
        SkillScope::Global => 1,
        SkillScope::Builtin => 2,
    }
}

/// Resolves effective enabled skills deduplicated by name (Project > Global > Built-in).
#[must_use]
pub fn effective_enabled_skills(all: &[SkillInfo]) -> Vec<SkillInfo> {
    let mut by_name: BTreeMap<String, SkillInfo> = BTreeMap::new();
    for sk in all {
        if !sk.enabled {
            continue;
        }
        let replace = match by_name.get(&sk.name) {
            None => true,
            Some(existing) => scope_rank(sk.scope) < scope_rank(existing.scope),
        };
        if replace {
            by_name.insert(sk.name.clone(), sk.clone());
        }
    }
    by_name.into_values().collect()
}

/// Reads the full markdown body of a skill by name, honoring Project > Global > Built-in priority.
///
/// # Errors
/// Returns [`GdaError::NotFound`] if no skill with `name` exists.
pub fn load_skill_body_by_name(name: &str, project_root: Option<&Path>) -> Result<String> {
    let target = name.trim();
    if let Some(root) = project_root
        && let Some((path, parsed)) = find_in_dir(&project_skills_dir(root), target)
    {
        return Ok(format_loaded_skill(&path, &parsed.body));
    }

    if let Some((path, parsed)) = find_in_dir(&global_skills_dir(), target) {
        return Ok(format_loaded_skill(&path, &parsed.body));
    }

    for (slug, raw) in BUILTIN_SKILLS {
        let parsed = parse_skill_markdown(raw, slug);
        if parsed.name.eq_ignore_ascii_case(target) || slug.eq_ignore_ascii_case(target) {
            return Ok(parsed.body);
        }
    }

    Err(GdaError::NotFound(format!("skill '{target}'")))
}

/// Reads raw skill content given a `SkillInfo.path` (supports `builtin://` and disk paths).
///
/// # Errors
/// Returns [`GdaError::NotFound`] if the skill path does not exist.
pub fn read_skill_raw_content(path: &str) -> Result<String> {
    if let Some(rest) = path.strip_prefix("builtin://") {
        let slug = rest.trim_end_matches("/SKILL.md");
        for (s, raw) in BUILTIN_SKILLS {
            if *s == slug {
                return Ok((*raw).to_owned());
            }
        }
        return Err(GdaError::NotFound(format!("builtin skill {slug}")));
    }
    std::fs::read_to_string(path)
        .map_err(|e| GdaError::NotFound(format!("reading skill '{path}': {e}")))
}

fn format_loaded_skill(skill_md: &Path, body: &str) -> String {
    let mut out = body.to_owned();
    if let Some(parent) = skill_md.parent() {
        let mut refs = Vec::new();
        if let Ok(rd) = std::fs::read_dir(parent) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.eq_ignore_ascii_case("SKILL.md") {
                    refs.push(name);
                }
            }
        }
        if !refs.is_empty() {
            refs.sort();
            out.push_str(&format!(
                "\n\n[Skill folder: {} | Sibling resources: {}]",
                parent.display(),
                refs.join(", ")
            ));
        }
    }
    out
}

fn scan_skill_dir(dir: &Path) -> Vec<(PathBuf, crate::parser::ParsedSkill)> {
    let mut found = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let skill_md = path.join("SKILL.md");
        if skill_md.is_file()
            && let Ok(parsed) = parse_skill_file(&skill_md)
        {
            let clean_path = dunce::canonicalize(&skill_md).unwrap_or(skill_md);
            found.push((clean_path, parsed));
        }
    }
    found
}

fn find_in_dir(dir: &Path, name: &str) -> Option<(PathBuf, crate::parser::ParsedSkill)> {
    for (path, parsed) in scan_skill_dir(dir) {
        let folder = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if parsed.name.eq_ignore_ascii_case(name) || folder.eq_ignore_ascii_case(name) {
            return Some((path, parsed));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_skill_overrides_global_by_name() {
        let tmp = std::env::temp_dir().join(format!("gda-skill-test-{}", gda_core::new_id()));
        let proj_skill = tmp.join(".agents").join("skills").join("gamedev-triage");
        std::fs::create_dir_all(&proj_skill).unwrap();
        std::fs::write(
            proj_skill.join("SKILL.md"),
            "---\nname: gamedev-triage\ndescription: Custom project override\n---\nProject body\n",
        )
        .unwrap();

        let all = discover_skills(Some("p1"), Some(&tmp), &BTreeMap::new());
        let effective = effective_enabled_skills(&all);
        let triage = effective
            .iter()
            .find(|s| s.name == "gamedev-triage")
            .expect("triage skill present");
        assert_eq!(triage.scope, SkillScope::Project);
        assert_eq!(triage.description, "Custom project override");

        let body = load_skill_body_by_name("gamedev-triage", Some(&tmp)).unwrap();
        assert!(body.contains("Project body"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
