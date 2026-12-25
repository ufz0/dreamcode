use crate::api::{ToolFunctionSpec, ToolSpec};
use serde::Deserialize;
use std::time::Duration;

const MAX_FILE_CHARS: usize = 100_000;
const MAX_LIST_ENTRIES: usize = 200;
const MAX_BASH_OUTPUT_CHARS: usize = 20_000;
const BASH_TIMEOUT_SECS: u64 = 30;

/// Tool definitions sent to the API with each request.
pub fn definitions() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            type_: "function".to_string(),
            function: ToolFunctionSpec {
                name: "read_file".to_string(),
                description: "Read the contents of a file at the given path.".to_string(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Path to the file to read"}
                    },
                    "required": ["path"]
                }),
            },
        },
        ToolSpec {
            type_: "function".to_string(),
            function: ToolFunctionSpec {
                name: "write_file".to_string(),
                description:
                    "Write content to a file at the given path, creating or overwriting it."
                        .to_string(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Path to the file to write"},
                        "content": {"type": "string", "description": "Content to write to the file"}
                    },
                    "required": ["path", "content"]
                }),
            },
        },
        ToolSpec {
            type_: "function".to_string(),
            function: ToolFunctionSpec {
                name: "list_files".to_string(),
                description: "List the entries of a directory. Defaults to the current directory."
                    .to_string(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Directory path to list"}
                    }
                }),
            },
        },
        ToolSpec {
            type_: "function".to_string(),
            function: ToolFunctionSpec {
                name: "bash".to_string(),
                description: "Run a shell command and return its output.".to_string(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "command": {"type": "string", "description": "Shell command to execute"}
                    },
                    "required": ["command"]
                }),
            },
        },
    ]
}

#[derive(Debug, Deserialize)]
struct ReadFileArgs {
    path: String,
}

#[derive(Debug, Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ListFilesArgs {
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BashArgs {
    command: String,
}

/// Execute a tool call and return the result text (or an error message
/// for the model to see).
pub async fn execute(name: &str, arguments: &str) -> String {
    match name {
        "read_file" => read_file(arguments),
        "write_file" => write_file(arguments),
        "list_files" => list_files(arguments),
        "bash" => bash(arguments).await,
        other => format!("Unknown tool: {}", other),
    }
}

fn read_file(arguments: &str) -> String {
    let args: ReadFileArgs = match serde_json::from_str(arguments) {
        Ok(a) => a,
        Err(e) => return format!("Invalid arguments: {}", e),
    };
    match std::fs::read_to_string(&args.path) {
        Ok(content) => {
            if content.chars().count() > MAX_FILE_CHARS {
                let truncated: String = content.chars().take(MAX_FILE_CHARS).collect();
                format!(
                    "{}...\n[truncated: file exceeds {} characters]",
                    truncated, MAX_FILE_CHARS
                )
            } else {
                content
            }
        }
        Err(e) => format!("Error reading {}: {}", args.path, e),
    }
}

fn write_file(arguments: &str) -> String {
    let args: WriteFileArgs = match serde_json::from_str(arguments) {
        Ok(a) => a,
        Err(e) => return format!("Invalid arguments: {}", e),
    };
    match std::fs::write(&args.path, &args.content) {
        Ok(()) => format!("Wrote {} bytes to {}", args.content.len(), args.path),
        Err(e) => format!("Error writing {}: {}", args.path, e),
    }
}

fn list_files(arguments: &str) -> String {
    let args: ListFilesArgs = if arguments.trim().is_empty() {
        ListFilesArgs { path: None }
    } else {
        match serde_json::from_str(arguments) {
            Ok(a) => a,
            Err(e) => return format!("Invalid arguments: {}", e),
        }
    };
    let path = args.path.unwrap_or_else(|| ".".to_string());
    let entries = match std::fs::read_dir(&path) {
        Ok(e) => e,
        Err(e) => return format!("Error listing {}: {}", path, e),
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() {
                format!("{}/", name)
            } else {
                name
            }
        })
        .collect();
    names.sort();
    if names.len() > MAX_LIST_ENTRIES {
        names.truncate(MAX_LIST_ENTRIES);
        names.push(format!("... ({} more entries)", MAX_LIST_ENTRIES));
    }
    if names.is_empty() {
        "(empty directory)".to_string()
    } else {
        names.join("\n")
    }
}

async fn bash(arguments: &str) -> String {
    let args: BashArgs = match serde_json::from_str(arguments) {
        Ok(a) => a,
        Err(e) => return format!("Invalid arguments: {}", e),
    };
    let output = tokio::time::timeout(
        Duration::from_secs(BASH_TIMEOUT_SECS),
        tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&args.command)
            .output(),
    )
    .await;

    match output {
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            if !stderr.is_empty() {
                text.push_str("\n[stderr]\n");
                text.push_str(&stderr);
            }
            if !out.status.success() {
                text.push_str(&format!("\n[exit code: {}]", out.status));
            }
            if text.chars().count() > MAX_BASH_OUTPUT_CHARS {
                let truncated: String = text.chars().take(MAX_BASH_OUTPUT_CHARS).collect();
                format!(
                    "{}...\n[truncated: output exceeds {} characters]",
                    truncated, MAX_BASH_OUTPUT_CHARS
                )
            } else if text.is_empty() {
                "(no output)".to_string()
            } else {
                text
            }
        }
        Ok(Err(e)) => format!("Error running command: {}", e),
        Err(_) => format!("Command timed out after {} seconds", BASH_TIMEOUT_SECS),
    }
}
