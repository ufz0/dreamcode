use crate::api::Message;

#[derive(Debug, Clone)]
pub enum CommandResult {
    Handled { messages: Vec<Message> },
    NotACommand,
    Quit,
}

#[derive(Debug, Clone)]
pub struct CommandContext {
    pub current_model: String,
    pub current_effort: Option<String>,
    pub current_goal: Option<String>,
    pub max_context_tokens: usize,
    pub available_models: Vec<String>,
    pub available_efforts: Vec<String>,
}

pub fn handle_command(input: &str, ctx: &CommandContext) -> CommandResult {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return CommandResult::NotACommand;
    }

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let cmd = parts[0];
    let args: Vec<&str> = parts[1..].to_vec();

    match cmd {
        "/help" => CommandResult::Handled {
            messages: vec![Message::system(HELP_TEXT)],
        },
        "/clear" => CommandResult::Handled {
            messages: vec![Message::system("[Conversation cleared]")],
        },
        "/compact" => CommandResult::Handled {
            messages: vec![Message::system("[Compacting conversation...]")],
        },
        "/goal" => {
            if args.is_empty() {
                let text = match &ctx.current_goal {
                    Some(goal) => format!(
                        "Current goal: {}\n\nUsage: /goal <objective> to change it, /goal clear to remove it.",
                        goal
                    ),
                    None =>
                        "No goal set.\n\nUsage: /goal <objective> to set a session goal, /goal clear to remove it."
                            .to_string(),
                };
                CommandResult::Handled {
                    messages: vec![Message::system(text)],
                }
            } else if args[0] == "clear" {
                CommandResult::Handled {
                    messages: vec![Message::system("[Goal cleared]")],
                }
            } else {
                CommandResult::Handled {
                    messages: vec![Message::system(format!("[Goal set: {}]", args.join(" ")))],
                }
            }
        }
        "/quit" | "/exit" => CommandResult::Quit,
        "/model" => {
            if args.is_empty() {
                let model_list = ctx
                    .available_models
                    .iter()
                    .map(|m| format!("  - {}", m))
                    .collect::<Vec<_>>()
                    .join("\n");
                CommandResult::Handled {
                    messages: vec![Message::system(format!(
                        "Current model: {}\n\nAvailable models:\n{}",
                        ctx.current_model, model_list
                    ))],
                }
            } else {
                let new_model = args[0];
                if ctx.available_models.iter().any(|m| m == new_model) {
                    CommandResult::Handled {
                        messages: vec![Message::system(format!(
                            "[Model changed to: {}]",
                            new_model
                        ))],
                    }
                } else {
                    CommandResult::Handled {
                        messages: vec![Message::system(format!(
                            "Unknown model: {}. Use /model to list available models.",
                            new_model
                        ))],
                    }
                }
            }
        }
        "/effort" => {
            if args.is_empty() {
                CommandResult::Handled {
                    messages: vec![Message::system(format!(
                        "Current reasoning effort: {}\n\nAvailable efforts: {}",
                        ctx.current_effort.as_deref().unwrap_or("(api default)"),
                        ctx.available_efforts.join(", ")
                    ))],
                }
            } else {
                let effort = args[0];
                if ctx.available_efforts.iter().any(|e| e == effort) {
                    CommandResult::Handled {
                        messages: vec![Message::system(format!(
                            "[Reasoning effort set to: {}]",
                            effort
                        ))],
                    }
                } else {
                    CommandResult::Handled {
                        messages: vec![Message::system(format!(
                            "Unknown effort: {}. Available: {}",
                            effort,
                            ctx.available_efforts.join(", ")
                        ))],
                    }
                }
            }
        }
        "/context" => {
            if args.is_empty() {
                CommandResult::Handled {
                    messages: vec![Message::system(format!(
                        "Max context window: {} tokens",
                        ctx.max_context_tokens
                    ))],
                }
            } else if let Ok(tokens) = args[0].parse::<usize>() {
                CommandResult::Handled {
                    messages: vec![Message::system(format!(
                        "[Max context set to: {} tokens]",
                        tokens
                    ))],
                }
            } else {
                CommandResult::Handled {
                    messages: vec![Message::system(format!("Invalid token count: {}", args[0]))],
                }
            }
        }
        "/models" => {
            let model_list = ctx
                .available_models
                .iter()
                .map(|m| format!("  - {}", m))
                .collect::<Vec<_>>()
                .join("\n");
            CommandResult::Handled {
                messages: vec![Message::system(format!(
                    "Available models:\n{}",
                    model_list
                ))],
            }
        }
        _ => CommandResult::Handled {
            messages: vec![Message::system(format!(
                "Unknown command: {}. Type /help for available commands.",
                cmd
            ))],
        },
    }
}

const HELP_TEXT: &str = "\
Available commands:
  /help              Show this help message
  /model [name]      Show or change the current model
  /models            List available models
  /effort [level]    Show or set reasoning effort (low, medium, high, max)
  /context [tokens]  Show or set max context window
  /goal [objective]  Set or show the session goal (/goal clear removes it)
  /clear             Clear the conversation
  /compact           Compact the conversation to save context
  /quit, /exit       Exit dreamcode

Tips:
  Type / to see command suggestions.
  Ctrl+O toggles details (reasoning, tool results). Ctrl+R resumes.
  Esc stops generation.

Just type your message and press Enter to chat with the AI.
";
