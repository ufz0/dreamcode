use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct SkillFrontmatter {
    pub name: String,
    pub description: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub license: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub compatibility: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub metadata: Option<std::collections::HashMap<String, String>>,
}

#[derive(Debug, Clone)]
pub struct Skill {
    pub frontmatter: SkillFrontmatter,
    pub content: String,
    #[allow(dead_code)]
    pub path: PathBuf,
}

impl Skill {
    pub fn load_from_file(path: &std::path::Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Could not read skill file: {:?}", path))?;

        // Parse frontmatter (YAML between --- delimiters)
        let (frontmatter, body) = parse_frontmatter(&content)?;

        Ok(Self {
            frontmatter,
            content: body,
            path: path.to_path_buf(),
        })
    }

    pub fn load_from_dir(dir: &std::path::Path) -> Result<Vec<Skill>> {
        let mut skills = Vec::new();
        if !dir.exists() {
            return Ok(skills);
        }

        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                let skill_md = path.join("SKILL.md");
                if skill_md.exists() {
                    if let Ok(skill) = Self::load_from_file(&skill_md) {
                        skills.push(skill);
                    }
                }
            } else if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
                if let Ok(skill) = Self::load_from_file(&path) {
                    skills.push(skill);
                }
            }
        }

        Ok(skills)
    }

    pub fn load_all() -> Vec<Skill> {
        let mut skills = Vec::new();

        // Project-level skills: .vibe/skills/ or .claude/skills/
        if let Ok(current_dir) = std::env::current_dir() {
            for skills_dir in [".vibe/skills", ".claude/skills", "skills"] {
                let dir = current_dir.join(skills_dir);
                if let Ok(mut loaded) = Self::load_from_dir(&dir) {
                    skills.append(&mut loaded);
                }
            }
        }

        // User-level skills: ~/.vibe/skills/ or ~/.claude/skills/
        if let Some(home) = dirs::home_dir() {
            for skills_dir in [".vibe/skills", ".claude/skills"] {
                let dir = home.join(skills_dir);
                if let Ok(mut loaded) = Self::load_from_dir(&dir) {
                    skills.append(&mut loaded);
                }
            }
        }

        skills
    }

    pub fn to_system_prompt(&self) -> String {
        format!(
            "## Skill: {}\n{}\n\n{}",
            self.frontmatter.name, self.frontmatter.description, self.content
        )
    }
}

fn parse_frontmatter(content: &str) -> Result<(SkillFrontmatter, String)> {
    let trimmed = content.trim();
    if !trimmed.starts_with("---") {
        anyhow::bail!("Skill file missing frontmatter");
    }

    // Find the closing ---
    let after_open = &trimmed[3..];
    let after_open = after_open.trim_start_matches('\n');
    let Some(end_pos) = after_open.find("\n---") else {
        anyhow::bail!("Skill frontmatter not closed");
    };

    let yaml_content = &after_open[..end_pos];
    let body = after_open[end_pos + 4..]
        .trim_start_matches('\n')
        .to_string();

    let frontmatter: SkillFrontmatter =
        serde_yaml::from_str(yaml_content).context("Failed to parse skill frontmatter YAML")?;

    Ok((frontmatter, body))
}

// We need serde_yaml for frontmatter parsing
// Add it to Cargo.toml
