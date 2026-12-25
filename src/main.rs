mod api;
mod commands;
mod config;
mod conversation;
mod markdown;
mod skills;
mod tools;
mod tui;

use anyhow::{Context, Result};
use clap::Parser;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::StreamExt;
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::{self, Stdout};
use std::time::Duration;
use tokio::sync::mpsc;

use api::{ApiClient, ChatCompletionRequest, Message, StreamEvent, ToolCall};
use config::Config;
use conversation::Conversation;
use tui::app::{App, DisplayMessage};

const MAX_TOOL_ITERATIONS: usize = 8;

#[derive(Parser)]
#[command(name = "dreamcode", about = "A CLI coding agent with TUI")]
struct Cli {
    /// Override the API endpoint
    #[arg(long)]
    endpoint: Option<String>,

    /// Override the API key
    #[arg(long)]
    api_key: Option<String>,

    /// Override the default model
    #[arg(long)]
    model: Option<String>,

    /// Non-interactive mode: send a single message and exit
    #[arg(short, long)]
    prompt: Option<String>,
}

/// Events sent from API tasks back to the TUI event loop.
#[derive(Debug)]
enum ApiEvent {
    /// Start a new streaming display message (no-op when resuming into one).
    BeginStream,
    Delta {
        content: Option<String>,
        reasoning: Option<String>,
    },
    /// The model invoked a tool; the task executes it next.
    ToolCall {
        name: String,
        arguments: String,
    },
    /// A tool finished; show a preview in the TUI.
    ToolResult {
        result: String,
    },
    /// Turn complete; carries the full updated conversation.
    Done {
        messages: Vec<Message>,
        total_tokens: Option<usize>,
    },
    Error(String),
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Load or create config
    let mut config = Config::load().context("Failed to load config")?;

    // Apply CLI overrides (session-only, not persisted)
    if let Some(endpoint) = cli.endpoint {
        config.endpoint = endpoint;
    }
    if let Some(api_key) = cli.api_key {
        config.api_key = api_key;
    }
    if let Some(model) = cli.model {
        config.default_model = Some(model);
    }

    // First launch: ask for API key
    if !config.is_configured() {
        config = prompt_for_api_key(config)?;
        config.save().context("Failed to save config")?;
    }

    let api_client = ApiClient::new(config.clone());

    // Non-interactive mode
    if let Some(prompt) = cli.prompt {
        return run_once(&api_client, &config, &prompt).await;
    }

    // Fetch available models
    let models = api_client.list_models().await.unwrap_or_default();
    let available_models: Vec<String> = models.iter().map(|m| m.id.clone()).collect();

    // Determine default model
    let default_model = config
        .default_model
        .clone()
        .or_else(|| available_models.first().cloned())
        .unwrap_or_else(|| "mistral-5-nano".to_string());

    // Determine max context (default: 128k for mistral models)
    let max_context = config.max_context_tokens.unwrap_or(128_000);

    // Create app
    let mut app = App::new(default_model, max_context);
    app.available_models = available_models.clone();
    app.current_effort = config.default_reasoning_effort.clone();

    // Add welcome message
    let working_dir = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "?".to_string());
    app.add_message(DisplayMessage::system(format!(
        "Welcome to dreamcode!\nModel: {}\nEndpoint: {}\nWorking directory: {}\nType / for commands.\n",
        app.current_model, config.endpoint, working_dir
    )));

    // If skills are available, add them to conversation
    let all_skills = skills::Skill::load_all();
    if !all_skills.is_empty() {
        let skills_text = all_skills
            .iter()
            .map(|s| s.to_system_prompt())
            .collect::<Vec<_>>()
            .join("\n\n");
        let skills_tokens = Conversation::estimate_tokens(&skills_text);
        app.conversation
            .add_message(Message::system(skills_text), skills_tokens);
        app.add_message(DisplayMessage::system(format!(
            "[Loaded {} skills]",
            all_skills.len()
        )));
    }

    // Run TUI
    run_tui(api_client, config, app).await?;

    Ok(())
}

fn prompt_for_api_key(mut config: Config) -> Result<Config> {
    use std::io::Write;

    println!("Welcome to dreamcode!");
    println!("No API key found. Please enter your API key.");
    print!("API Key: ");
    io::stdout().flush()?;

    let mut api_key = String::new();
    io::stdin().read_line(&mut api_key)?;
    config.api_key = api_key.trim().to_string();

    if config.api_key.is_empty() {
        anyhow::bail!("API key cannot be empty");
    }

    // Ask if they want to use a different endpoint
    print!("Endpoint [{}]: ", config.endpoint);
    io::stdout().flush()?;
    let mut endpoint = String::new();
    io::stdin().read_line(&mut endpoint)?;
    let endpoint = endpoint.trim();
    if !endpoint.is_empty() {
        config.endpoint = endpoint.to_string();
    }

    println!("\nConfig saved to {:?}", Config::config_path()?);
    println!();

    Ok(config)
}

/// Non-interactive agent loop: executes tool calls until a final answer.
async fn run_once(api_client: &ApiClient, config: &Config, prompt: &str) -> Result<()> {
    let models = api_client.list_models().await.unwrap_or_default();
    let model = config
        .default_model
        .clone()
        .or_else(|| models.first().map(|m| m.id.clone()))
        .unwrap_or_else(|| "mistral-5-nano".to_string());

    let tool_defs = tools::definitions();
    let mut messages = vec![Message::user(prompt)];

    for _ in 0..MAX_TOOL_ITERATIONS {
        let request = ChatCompletionRequest {
            model: model.clone(),
            messages: messages.clone(),
            reasoning_effort: config.default_reasoning_effort.clone(),
            max_tokens: None,
            temperature: None,
            stream: Some(false),
            tools: Some(tool_defs.clone()),
        };

        let response = match api_client.chat_completion(&request).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        };

        let Some(choice) = response.choices.first() else {
            break;
        };
        let msg = &choice.message;

        if let Some(tool_calls) = &msg.tool_calls {
            messages.push(msg.clone());
            for tc in tool_calls {
                eprintln!("[tool] {} {}", tc.function.name, tc.function.arguments);
                let result = tools::execute(&tc.function.name, &tc.function.arguments).await;
                messages.push(Message::tool_result(tc.id.clone(), result));
            }
            continue;
        }

        print!("{}", msg.content_text());
        if let Some(reasoning) = msg
            .reasoning_content
            .clone()
            .or_else(|| msg.reasoning.clone())
        {
            eprintln!("\n[Reasoning: {}]", reasoning);
        }
        break;
    }

    Ok(())
}

async fn run_tui(api_client: ApiClient, config: Config, mut app: App) -> Result<()> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Channel for API events
    let (tx, mut rx) = mpsc::unbounded_channel::<ApiEvent>();

    let result = run_app(&mut terminal, &api_client, &config, &mut app, &tx, &mut rx).await;

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    api_client: &ApiClient,
    config: &Config,
    app: &mut App,
    tx: &mpsc::UnboundedSender<ApiEvent>,
    rx: &mut mpsc::UnboundedReceiver<ApiEvent>,
) -> Result<()> {
    loop {
        terminal.draw(|f| tui::ui::render(f, app))?;

        // Animate the moon continuously; the spinner only while working.
        app.tick_moon();
        if app.awaiting_response || app.streaming {
            app.tick_spinner();
        }

        // Check for API events (non-blocking)
        while let Ok(event) = rx.try_recv() {
            handle_api_event(event, app);
        }

        // Check for terminal events with a short timeout (~15 fps spinner)
        if event::poll(Duration::from_millis(70))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    handle_key_event(key, app, api_client, config, tx).await?;
                }
            }
        }

        if app.should_quit {
            return Ok(());
        }
    }
}

fn handle_api_event(event: ApiEvent, app: &mut App) {
    match event {
        ApiEvent::BeginStream => {
            // When resuming, a stream is already active; reuse its message.
            if !app.streaming {
                app.begin_stream();
            }
        }
        ApiEvent::Delta { content, reasoning } => {
            if app.streaming {
                app.push_stream_delta(content, reasoning);
            }
        }
        ApiEvent::ToolCall { name, arguments } => {
            if app.streaming {
                app.finish_stream_step();
            }
            app.add_message(DisplayMessage::tool_call(&name, &arguments));
            app.set_status(format!("Running {}...", name));
        }
        ApiEvent::ToolResult { result } => {
            // Store the full result; the UI collapses it by default and
            // expands (capped) when details are shown.
            app.add_message(DisplayMessage::tool_result(result));
            app.clear_status();
        }
        ApiEvent::Done {
            messages,
            total_tokens,
        } => {
            // Sync the conversation with the task's final message list.
            app.conversation.messages = messages;
            app.conversation.total_tokens = total_tokens.unwrap_or_else(|| {
                app.conversation
                    .messages
                    .iter()
                    .map(|m| Conversation::estimate_tokens(m.content_text()))
                    .sum()
            });
            if app.streaming {
                app.end_stream(false);
            } else {
                app.awaiting_response = false;
                app.cancel_handle = None;
            }
            app.clear_status();
        }
        ApiEvent::Error(err) => {
            if app.streaming {
                // Drop an empty streaming placeholder before reporting.
                if let Some(idx) = app.stream_message_index {
                    let is_empty = app
                        .messages
                        .get(idx)
                        .map(|m| m.content.is_empty() && m.reasoning.is_none())
                        .unwrap_or(false);
                    if is_empty {
                        app.messages.remove(idx);
                    }
                }
                app.end_stream(false);
            } else {
                app.awaiting_response = false;
                app.cancel_handle = None;
            }
            app.add_message(DisplayMessage::error(format!("API Error: {}", err)));
            app.clear_status();
        }
    }
}

async fn handle_key_event(
    key: crossterm::event::KeyEvent,
    app: &mut App,
    api_client: &ApiClient,
    config: &Config,
    tx: &mpsc::UnboundedSender<ApiEvent>,
) -> Result<()> {
    let suggestions_visible = !app.suggestions.is_empty();
    let ctrl = crossterm::event::KeyModifiers::CONTROL;

    match key.code {
        KeyCode::Char('c') if key.modifiers.contains(ctrl) => {
            app.should_quit = true;
        }
        KeyCode::Char('o') if key.modifiers.contains(ctrl) => {
            // Expand/collapse all detail blocks (reasoning + tool results).
            app.show_reasoning = !app.show_reasoning;
            app.show_tool_results = app.show_reasoning;
        }
        KeyCode::Char('r') if key.modifiers.contains(ctrl) => {
            // Resume a generation stopped with Esc.
            if app.can_resume() && app.prepare_resume() {
                app.awaiting_response = true;
                app.follow_bottom = true;
                app.set_status("Resuming...");
                let handle = spawn_agent_turn(
                    api_client.clone(),
                    tx.clone(),
                    app.current_model.clone(),
                    app.current_effort.clone(),
                    app.goal.clone(),
                    app.conversation.messages.clone(),
                );
                app.cancel_handle = Some(handle);
            }
        }
        KeyCode::Esc => {
            if suggestions_visible {
                app.suggestions.clear();
                app.ghost.clear();
            } else if app.awaiting_response || app.streaming {
                // Stop generation: abort the task, keep partial content so
                // Ctrl+R can continue from it.
                if let Some(handle) = app.cancel_handle.take() {
                    handle.abort();
                }
                if let Some(idx) = app.stream_message_index {
                    if let Some(msg) = app.messages.get(idx) {
                        if !msg.content.is_empty() {
                            let tokens = Conversation::estimate_tokens(&msg.content);
                            let reasoning = msg.reasoning.clone();
                            app.conversation
                                .add_message(Message::assistant(&msg.content, reasoning), tokens);
                        }
                    }
                }
                app.end_stream(true);
                app.clear_status();
                app.set_status("Stopped - ctrl+r to resume");
            }
        }
        KeyCode::Tab => {
            if suggestions_visible {
                app.accept_suggestion();
            }
        }
        KeyCode::Enter => {
            let input = app.take_input();
            if !input.is_empty() {
                handle_submit(input, app, api_client, config, tx).await;
            }
        }
        KeyCode::Backspace => app.handle_backspace(),
        KeyCode::Delete => app.handle_delete(),
        // Word-wise movement: Opt/Cmd (macOS) and Ctrl (Linux/Windows)
        // + Left/Right jump between words in the input.
        KeyCode::Left
            if key.modifiers.intersects(
                crossterm::event::KeyModifiers::ALT
                    | crossterm::event::KeyModifiers::CONTROL
                    | crossterm::event::KeyModifiers::SUPER,
            ) =>
        {
            app.handle_word_left();
        }
        KeyCode::Right
            if key.modifiers.intersects(
                crossterm::event::KeyModifiers::ALT
                    | crossterm::event::KeyModifiers::CONTROL
                    | crossterm::event::KeyModifiers::SUPER,
            ) =>
        {
            app.handle_word_right();
        }
        KeyCode::Left => app.handle_left(),
        KeyCode::Right => app.handle_right(),
        KeyCode::Home => app.handle_home(),
        KeyCode::End => app.handle_end(),
        KeyCode::Up => {
            if suggestions_visible {
                if app.suggestion_index > 0 {
                    app.suggestion_index -= 1;
                }
            } else {
                // Inverted: Up shows older content. Scrolling up releases
                // bottom-following.
                app.scroll_offset = app.scroll_offset.saturating_sub(1);
                app.follow_bottom = app.scroll_offset >= app.max_scroll;
            }
        }
        KeyCode::Down => {
            if suggestions_visible {
                if app.suggestion_index + 1 < app.suggestions.len() {
                    app.suggestion_index += 1;
                }
            } else {
                // Down shows newer content, clamped so it never runs
                // infinite. Reaching the bottom re-enables following.
                app.scroll_offset = (app.scroll_offset + 1).min(app.max_scroll);
                app.follow_bottom = app.scroll_offset >= app.max_scroll;
            }
        }
        KeyCode::Char(c) => app.handle_char(c),
        _ => {}
    }
    Ok(())
}

async fn handle_submit(
    input: String,
    app: &mut App,
    api_client: &ApiClient,
    config: &Config,
    tx: &mpsc::UnboundedSender<ApiEvent>,
) {
    // Check for slash commands
    if input.starts_with('/') {
        let ctx = commands::CommandContext {
            current_model: app.current_model.clone(),
            current_effort: app.current_effort.clone(),
            current_goal: app.goal.clone(),
            max_context_tokens: app.conversation.max_context_tokens,
            available_models: app.available_models.clone(),
            available_efforts: vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "max".to_string(),
            ],
        };

        match commands::handle_command(&input, &ctx) {
            commands::CommandResult::Handled { messages } => {
                for msg in messages {
                    app.add_message(DisplayMessage::from_api(&msg));
                    apply_command_effect(&input, msg.content_text(), app);
                }
                if input == "/clear" {
                    // Redraw a genuinely fresh chat in the TUI.
                    app.messages.clear();
                    app.scroll_offset = 0;
                    app.follow_bottom = true;
                    app.add_message(DisplayMessage::system("New chat started."));
                }
                if input == "/quit" || input == "/exit" {
                    app.should_quit = true;
                }
            }
            commands::CommandResult::Quit => {
                app.should_quit = true;
            }
            commands::CommandResult::NotACommand => {
                send_to_api(input, app, api_client, config, tx).await;
            }
        }
        return;
    }

    // Regular message
    send_to_api(input, app, api_client, config, tx).await;
}

fn apply_command_effect(input: &str, response: &str, app: &mut App) {
    let parts: Vec<&str> = input.split_whitespace().collect();
    let arg = parts.get(1).copied();

    if input == "/goal clear" {
        app.goal = None;
    } else if let Some(objective) = input.strip_prefix("/goal ") {
        let objective = objective.trim();
        if !objective.is_empty() {
            app.goal = Some(objective.to_string());
        }
    }

    if response.contains("Model changed to:") {
        if let Some(model) = arg {
            app.current_model = model.to_string();
        }
    }
    if response.contains("Reasoning effort set to:") {
        if let Some(effort) = arg {
            app.current_effort = Some(effort.to_string());
        }
    }
    if response.contains("Max context set to:") {
        if let Some(tokens) = arg {
            if let Ok(t) = tokens.parse::<usize>() {
                app.conversation.max_context_tokens = t;
            }
        }
    }
    if response.contains("Conversation cleared") {
        app.conversation.clear();
    }
    if input == "/compact" {
        let compacted = app.conversation.compact(4);
        for msg in compacted {
            app.add_message(DisplayMessage::from_api(&msg));
        }
    }
}

async fn send_to_api(
    input: String,
    app: &mut App,
    api_client: &ApiClient,
    config: &Config,
    tx: &mpsc::UnboundedSender<ApiEvent>,
) {
    app.add_user_input(&input);

    // Add user message to conversation
    let user_msg = Message::user(&input);
    let tokens = Conversation::estimate_tokens(&input);
    app.conversation.add_message(user_msg, tokens);

    // Check if we should compact
    if app.conversation.should_compact(config.compact_threshold) {
        let compacted = app.conversation.compact(4);
        for msg in compacted {
            app.add_message(DisplayMessage::from_api(&msg));
        }
    }

    app.set_status("Thinking...");
    app.awaiting_response = true;
    // A new turn means you want to see it play out: follow the bottom.
    app.follow_bottom = true;

    let handle = spawn_agent_turn(
        api_client.clone(),
        tx.clone(),
        app.current_model.clone(),
        app.current_effort.clone(),
        app.goal.clone(),
        app.conversation.messages.clone(),
    );
    app.cancel_handle = Some(handle);
}

/// Spawn the agent turn: streams the API, executes tool calls, loops until a
/// final answer, then reports the updated conversation via ApiEvent::Done.
fn spawn_agent_turn(
    client: ApiClient,
    tx: mpsc::UnboundedSender<ApiEvent>,
    model: String,
    effort: Option<String>,
    goal: Option<String>,
    initial_messages: Vec<Message>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let tool_defs = tools::definitions();
        let mut messages = initial_messages;

        for _ in 0..MAX_TOOL_ITERATIONS {
            let _ = tx.send(ApiEvent::BeginStream);

            // The session goal is injected as a system message so the model
            // always sees it, without polluting the stored history.
            let mut request_messages = messages.clone();
            if let Some(goal) = &goal {
                request_messages.insert(0, Message::system(format!("[Session goal: {}]", goal)));
            }

            let request = ChatCompletionRequest {
                model: model.clone(),
                messages: request_messages,
                reasoning_effort: effort.clone(),
                max_tokens: None,
                temperature: None,
                stream: Some(true),
                tools: Some(tool_defs.clone()),
            };

            let mut stream = Box::pin(client.chat_completion_stream(request));
            let mut content = String::new();
            let mut reasoning = String::new();
            let mut tool_calls: Vec<ToolCall> = Vec::new();
            let mut total_tokens: Option<usize> = None;

            while let Some(item) = stream.next().await {
                match item {
                    Ok(StreamEvent::Delta {
                        content: c,
                        reasoning: r,
                    }) => {
                        if let Some(c) = &c {
                            content.push_str(c);
                        }
                        if let Some(r) = &r {
                            reasoning.push_str(r);
                        }
                        let _ = tx.send(ApiEvent::Delta {
                            content: c,
                            reasoning: r,
                        });
                    }
                    Ok(StreamEvent::ToolCallDelta(deltas)) => {
                        for d in deltas {
                            let idx = d.index;
                            while tool_calls.len() <= idx {
                                tool_calls.push(ToolCall::default());
                            }
                            if let Some(id) = d.id {
                                tool_calls[idx].id = id;
                            }
                            if let Some(func) = d.function {
                                if let Some(name) = func.name {
                                    tool_calls[idx].function.name = name;
                                }
                                if let Some(args) = func.arguments {
                                    tool_calls[idx].function.arguments.push_str(&args);
                                }
                            }
                        }
                    }
                    Ok(StreamEvent::Finish { .. }) => {}
                    Ok(StreamEvent::Done { usage }) => {
                        if let Some(u) = usage {
                            total_tokens = Some(u.total_tokens);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(ApiEvent::Error(e.to_string()));
                        return;
                    }
                }
            }

            let has_tool_calls = tool_calls.iter().any(|tc| !tc.function.name.is_empty());

            if has_tool_calls {
                // Record the assistant tool-call message, execute tools, and
                // feed results back for the next iteration.
                let reasoning_field = if reasoning.is_empty() {
                    None
                } else {
                    Some(reasoning.clone())
                };
                messages.push(Message {
                    role: "assistant".to_string(),
                    content: if content.is_empty() {
                        None
                    } else {
                        Some(content.clone())
                    },
                    reasoning_content: reasoning_field.clone(),
                    reasoning: reasoning_field,
                    name: None,
                    tool_calls: Some(tool_calls.clone()),
                    tool_call_id: None,
                });

                for tc in &tool_calls {
                    if tc.function.name.is_empty() {
                        continue;
                    }
                    let _ = tx.send(ApiEvent::ToolCall {
                        name: tc.function.name.clone(),
                        arguments: tc.function.arguments.clone(),
                    });
                    let result = tools::execute(&tc.function.name, &tc.function.arguments).await;
                    let _ = tx.send(ApiEvent::ToolResult {
                        result: result.clone(),
                    });
                    messages.push(Message::tool_result(tc.id.clone(), result));
                }
                continue;
            }

            // Final answer: record it and report the full conversation.
            let reasoning_field = if reasoning.is_empty() {
                None
            } else {
                Some(reasoning)
            };
            messages.push(Message {
                role: "assistant".to_string(),
                content: if content.is_empty() {
                    None
                } else {
                    Some(content)
                },
                reasoning_content: reasoning_field.clone(),
                reasoning: reasoning_field,
                name: None,
                tool_calls: None,
                tool_call_id: None,
            });
            let _ = tx.send(ApiEvent::Done {
                messages,
                total_tokens,
            });
            return;
        }

        let _ = tx.send(ApiEvent::Error(format!(
            "Stopped after {} tool iterations.",
            MAX_TOOL_ITERATIONS
        )));
    })
}
