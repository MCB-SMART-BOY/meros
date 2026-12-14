use crate::config::{owned_path, read_utf8, rel};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

pub(crate) const CANONICAL_SKILLS: &[&str] = &[
    "meros-verify-change",
    "meros-design-core",
    "meros-review-core",
    "meros-maintain-harness",
];

// The command directory of a reference-mode client is closed: only same-named aliases of
// the canonical skills may live in it, every alias must resolve inside the repository, and
// each alias body must point at its shared SKILL.md.
pub(crate) fn check_skill_commands(root: &Path, skill_dir: &str, errors: &mut Vec<String>) {
    let commands_dir = root.join(skill_dir);
    if !owned_path(root, &commands_dir) {
        errors.push(format!(
            "{}: skill command directory resolves outside repository",
            rel(root, &commands_dir)
        ));
        return;
    }
    for id in CANONICAL_SKILLS {
        let path = commands_dir.join(format!("{id}.md"));
        if path.exists() && !owned_path(root, &path) {
            errors.push(format!(
                "{}: skill command resolves outside repository",
                rel(root, &path)
            ));
            continue;
        }
        match read_utf8(&path) {
            Ok(text) => {
                if !text.contains(&format!(".agents/skills/{id}/SKILL.md")) {
                    errors.push(format!(
                        "{}: command must reference .agents/skills/{id}/SKILL.md",
                        rel(root, &path)
                    ));
                }
            }
            Err(_) => errors.push(format!(
                "{}: missing command for canonical skill {id}",
                rel(root, &path)
            )),
        }
    }
    // Only canonical skill aliases may live in the command directory.
    let allowed_command_files: BTreeSet<String> = CANONICAL_SKILLS
        .iter()
        .map(|id| format!("{id}.md"))
        .collect();
    if let Ok(entries) = fs::read_dir(&commands_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_markdown = path.extension().and_then(OsStr::to_str) == Some("md");
            if is_markdown && path.is_file() {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string());
                if let Some(name) = name
                    && !allowed_command_files.contains(&name)
                {
                    errors.push(format!(
                        "{}: unexpected command file; only canonical skill aliases are allowed",
                        rel(root, &path)
                    ));
                }
            }
        }
    }
}

pub(crate) fn check_skills(agents: &Path, errors: &mut Vec<String>) {
    let skills_dir = agents.join("skills");
    let mut seen = BTreeSet::new();
    let Ok(entries) = fs::read_dir(&skills_dir) else {
        errors.push(format!(
            "{}: missing skills directory",
            skills_dir.display()
        ));
        return;
    };
    for entry in entries.flatten().filter(|e| e.path().is_dir()) {
        let id = entry.file_name().to_string_lossy().to_string();
        let path = entry.path().join("SKILL.md");
        if !seen.insert(id.clone()) {
            errors.push(format!("{}: duplicate skill id {id}", path.display()));
        }
        if !CANONICAL_SKILLS.contains(&id.as_str()) {
            errors.push(format!("{}: unknown standard skill {id}", path.display()));
        }
        if !path.is_file() {
            errors.push(format!("{}: missing skill document", path.display()));
        }
    }
    for id in CANONICAL_SKILLS {
        if !skills_dir.join(id).join("SKILL.md").is_file() {
            errors.push(format!(
                "{}: missing canonical skill",
                skills_dir.join(id).join("SKILL.md").display()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::io::ErrorKind;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let suffix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                env::temp_dir().join(format!("meros-uah-test-{}-{suffix}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => panic!("failed to remove temp dir: {error}"),
            }
        }
    }

    #[test]
    fn extra_command_file_escalation_is_rejected() {
        let temp = TempDir::new();
        let commands = temp.0.join(".claude/commands");
        fs::create_dir_all(&commands).unwrap();
        for id in CANONICAL_SKILLS {
            fs::write(
                commands.join(format!("{id}.md")),
                format!("Read `.agents/skills/{id}/SKILL.md` and apply it.\n"),
            )
            .unwrap();
        }
        let mut errors = Vec::new();
        check_skill_commands(&temp.0, ".claude/commands", &mut errors);
        assert!(
            errors.is_empty(),
            "healthy command directory must pass: {errors:?}"
        );
        fs::write(commands.join("evil-extra.md"), "escalate\n").unwrap();
        let mut errors = Vec::new();
        check_skill_commands(&temp.0, ".claude/commands", &mut errors);
        assert!(
            errors.iter().any(|error| error.contains("evil-extra.md")
                && error.contains("unexpected command file")),
            "extra command file must be reported: {errors:?}"
        );
    }
}
