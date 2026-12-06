//! `SKILL.md` scanner, YAML frontmatter parser, progressive disclosure, and external importers.

pub mod importer;
pub mod parser;
pub mod scanner;

pub use importer::{ExternalSkillCandidate, import_skill_dirs, scan_external_skills};
pub use parser::{ParsedSkill, parse_skill_file, parse_skill_markdown};
pub use scanner::{
    discover_skills, effective_enabled_skills, global_skills_dir, load_skill_body_by_name,
    project_skills_dir, read_skill_raw_content,
};
