//! Workspace path normalization, boundary enforcement, and game-engine ignore rules.

use std::path::{Component, Path, PathBuf};

use gda_core::{GdaError, Result};
use similar::TextDiff;

/// Default directories ignored across Unity, Unreal, Godot, Web, and Rust game projects.
pub const DEFAULT_IGNORED_DIRS: &[&str] = &[
    // Unity
    "Library",
    "Temp",
    "Obj",
    "Logs",
    "Build",
    "UserSettings",
    "MemoryCaptures",
    // Unreal
    "Intermediate",
    "Saved",
    "Binaries",
    "DerivedDataCache",
    // Godot
    ".godot",
    // General VCS / build caches
    ".git",
    "node_modules",
    "target",
    "dist",
    ".vs",
    ".idea",
    "__pycache__",
];

/// Binary asset extensions guarded from raw text reads.
const BINARY_ASSET_EXTS: &[&str] = &[
    "fbx",
    "uasset",
    "umap",
    "unitypackage",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "bmp",
    "webp",
    "tga",
    "psd",
    "exr",
    "hdr",
    "dds",
    "ktx",
    "wav",
    "mp3",
    "ogg",
    "flac",
    "mp4",
    "mov",
    "avi",
    "dll",
    "exe",
    "pdb",
    "lib",
    "so",
    "dylib",
    "zip",
    "7z",
    "rar",
    "tar",
    "gz",
    "pak",
    "wasm",
    "ttf",
    "otf",
    "woff",
    "woff2",
    "ico",
    "db",
    "sqlite",
    "blend",
    "glb",
    "bin",
];

/// Returns `true` if a path component matches default or project-specific ignored directories.
#[must_use]
pub fn is_ignored_dir_name(name: &str, extra_patterns: &[String]) -> bool {
    if DEFAULT_IGNORED_DIRS
        .iter()
        .any(|d| d.eq_ignore_ascii_case(name))
    {
        return true;
    }
    extra_patterns.iter().any(|p| {
        let trimmed = p.trim().trim_matches('/');
        !trimmed.is_empty() && trimmed.eq_ignore_ascii_case(name)
    })
}

/// Returns `true` if a file extension belongs to a known binary game asset or executable.
#[must_use]
pub fn is_binary_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            BINARY_ASSET_EXTS
                .iter()
                .any(|b| b.eq_ignore_ascii_case(ext))
        })
}

/// Resolves `raw_path` relative to `workspace_root` using `dunce::canonicalize` and enforces
/// that the resulting path remains strictly inside `workspace_root`.
///
/// Works for both existing paths and not-yet-created target files (by canonicalizing the deepest
/// existing ancestor and re-appending normalized remaining components).
///
/// # Errors
/// Returns [`GdaError::PermissionDenied`] if the path escapes `workspace_root`, or
/// [`GdaError::InvalidInput`] if the root directory cannot be canonicalized.
pub fn resolve_workspace_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf> {
    let canon_root = dunce::canonicalize(workspace_root).map_err(|e| {
        GdaError::InvalidInput(format!(
            "cannot canonicalize workspace root '{}': {e}",
            workspace_root.display()
        ))
    })?;

    let candidate = {
        let p = PathBuf::from(raw_path.trim());
        if p.is_absolute() {
            p
        } else {
            canon_root.join(p)
        }
    };

    let resolved = if candidate.exists() {
        dunce::canonicalize(&candidate).map_err(|e| {
            GdaError::InvalidInput(format!(
                "cannot canonicalize '{}': {e}",
                candidate.display()
            ))
        })?
    } else {
        normalize_nonexistent(&candidate)?
    };

    if !resolved.starts_with(&canon_root) {
        return Err(GdaError::PermissionDenied(format!(
            "path '{}' escapes workspace root '{}'",
            resolved.display(),
            canon_root.display()
        )));
    }

    Ok(resolved)
}

fn normalize_nonexistent(path: &Path) -> Result<PathBuf> {
    // Walk up until we find an existing ancestor to canonicalize, then rebuild lexically.
    let mut existing = path.to_path_buf();
    let mut tail = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        if !existing.pop() {
            break;
        }
    }

    let mut base = if existing.exists() {
        dunce::canonicalize(&existing)
            .map_err(|e| GdaError::InvalidInput(format!("canonicalizing ancestor: {e}")))?
    } else {
        existing
    };

    for seg in tail.into_iter().rev() {
        base.push(seg);
    }

    // Collapse any `.` and `..` lexically
    let mut normalized = PathBuf::new();
    for comp in base.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

/// Checks whether a shell command matches hard-blocked catastrophic patterns.
#[must_use]
pub fn is_hard_blocked_command(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    let compact: String = lower.split_whitespace().collect::<Vec<_>>().join(" ");

    let dangerous_patterns = [
        "rm -rf /",
        "rm -rf /*",
        "rm -fr /",
        "format c:",
        "format d:",
        "rd /s /q c:\\",
        "rmdir /s /q c:\\",
        "del /f /s /q c:\\",
        "remove-item -recurse -force c:\\",
        "remove-item -force -recurse c:\\",
        "mkfs.",
        "dd if=/dev/zero",
        "shutdown /s",
        "shutdown -s",
        "bcdedit /delete",
    ];

    dangerous_patterns.iter().any(|pat| compact.contains(pat))
}

/// Produces a standard Unified Diff between `old_text` and `new_text` for `rel_path`.
#[must_use]
pub fn make_unified_diff(rel_path: &str, old_text: &str, new_text: &str) -> String {
    let diff = TextDiff::from_lines(old_text, new_text);
    diff.unified_diff()
        .context_radius(3)
        .header(&format!("a/{rel_path}"), &format!("b/{rel_path}"))
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_boundary_blocks_parent_escape() {
        let tmp = std::env::temp_dir().join(format!("gda-ws-test-{}", gda_core::new_id()));
        std::fs::create_dir_all(tmp.join("Assets")).unwrap();

        let ok = resolve_workspace_path(&tmp, "Assets/Player.cs");
        assert!(ok.is_ok());

        let escaped = resolve_workspace_path(&tmp, "../../Windows/System32/cmd.exe");
        assert!(matches!(escaped, Err(GdaError::PermissionDenied(_))));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn hard_block_catches_destructive_commands() {
        assert!(is_hard_blocked_command("rm -rf /"));
        assert!(is_hard_blocked_command("Remove-Item -Recurse -Force C:\\"));
        assert!(!is_hard_blocked_command("dotnet build Game.sln"));
    }
}
