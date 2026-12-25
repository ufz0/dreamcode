use crate::api::Message;
use crate::conversation::Conversation;
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct DisplayMessage {
    pub role: String,
    pub content: String,
    pub reasoning: Option<String>,
    pub stopped: bool,
}

impl DisplayMessage {
    pub fn from_api(message: &Message) -> Self {
        Self {
            role: message.role.clone(),
            content: message.content_text().to_string(),
            reasoning: message
                .reasoning_content
                .clone()
                .or_else(|| message.reasoning.clone()),
            stopped: false,
        }
    }

    pub fn error(content: impl Into<String>) -> Self {
        Self {
            role: "error".to_string(),
            content: content.into(),
            reasoning: None,
            stopped: false,
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: content.into(),
            reasoning: None,
            stopped: false,
        }
    }

    pub fn tool_call(name: &str, arguments: &str) -> Self {
        Self {
            role: "tool_call".to_string(),
            content: format!("{} {}", name, arguments),
            reasoning: None,
            stopped: false,
        }
    }

    pub fn tool_result(content: impl Into<String>) -> Self {
        Self {
            role: "tool_result".to_string(),
            content: content.into(),
            reasoning: None,
            stopped: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommandSuggest {
    pub name: &'static str,
    pub description: &'static str,
    pub usage: &'static str,
}

pub const COMMANDS: &[CommandSuggest] = &[
    CommandSuggest {
        name: "/help",
        description: "Show available commands",
        usage: "/help",
    },
    CommandSuggest {
        name: "/model",
        description: "Show or switch the model",
        usage: "/model <name>",
    },
    CommandSuggest {
        name: "/models",
        description: "List models from the API",
        usage: "/models",
    },
    CommandSuggest {
        name: "/effort",
        description: "Show or set reasoning effort",
        usage: "/effort <low|medium|high|max>",
    },
    CommandSuggest {
        name: "/context",
        description: "Show or set max context window",
        usage: "/context <tokens>",
    },
    CommandSuggest {
        name: "/goal",
        description: "Set or show the session goal",
        usage: "/goal <objective>",
    },
    CommandSuggest {
        name: "/compact",
        description: "Compact conversation to save context",
        usage: "/compact",
    },
    CommandSuggest {
        name: "/clear",
        description: "Clear the conversation",
        usage: "/clear",
    },
    CommandSuggest {
        name: "/quit",
        description: "Exit dreamcode",
        usage: "/quit",
    },
];

pub const SPINNER_FRAMES: &[&str] = &["|", "/", "-", "\\"];

/// Byte index of the  char-th character in  s  (  s.len()  past the end).
fn byte_index_of_char(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// The moon itself: constant ASCII art, five rows. Only the stars and
/// shine around it change between frames.
pub const MOON_ROWS: &[&str] = &[
    "    .---.          ",
    "   / .-. \\         ",
    "  | (   ) |        ",
    "   \\ '-' /         ",
    "    '---'          ",
];

/// Star and shine positions per animation frame: (row, column, glyph).
/// The moon art never changes; only these cells are overlaid.
pub const MOON_STAR_FRAMES: &[&[(usize, usize, char)]] = &[
    &[(0, 1, '*'), (0, 15, '*'), (1, 11, '*'), (3, 16, '*')],
    &[(0, 17, '*'), (2, 0, '*'), (3, 12, '*'), (4, 14, '*')],
    &[(0, 12, '*'), (1, 0, '*'), (2, 18, '+'), (4, 2, '*')],
    &[(0, 0, '*'), (2, 14, '*'), (3, 18, '*'), (4, 16, '+')],
];

#[derive(Debug)]
pub struct App {
    pub messages: VecDeque<DisplayMessage>,
    pub input: String,
    pub input_cursor: usize,
    pub current_model: String,
    pub current_effort: Option<String>,
    pub goal: Option<String>,
    pub available_models: Vec<String>,
    pub conversation: Conversation,
    pub status: String,
    pub should_quit: bool,
    pub show_reasoning: bool,
    pub show_tool_results: bool,
    pub scroll_offset: u16,
    pub max_scroll: u16,
    /// When true, the view follows new content and stays stuck to the
    /// bottom. Scrolling up releases it; scrolling back to the bottom
    /// re-enables it.
    pub follow_bottom: bool,
    pub awaiting_response: bool,
    // Streaming state
    pub streaming: bool,
    pub stream_message_index: Option<usize>,
    // Animation
    pub spinner_frame: usize,
    pub moon_frame: usize,
    pub moon_tick: usize,
    // Slash suggestions
    pub suggestions: Vec<CommandSuggest>,
    pub suggestion_index: usize,
    // Ghost text (inline hint for command arguments)
    pub ghost: String,
    // Cancellation
    pub cancel_handle: Option<tokio::task::JoinHandle<()>>,
}

impl App {
    pub fn new(model: String, max_context: usize) -> Self {
        Self {
            messages: VecDeque::new(),
            input: String::new(),
            input_cursor: 0,
            current_model: model,
            current_effort: None,
            goal: None,
            available_models: Vec::new(),
            conversation: Conversation::new(max_context),
            status: String::new(),
            should_quit: false,
            show_reasoning: false,    // reasoning collapsed by default
            show_tool_results: false, // tool results collapsed by default
            scroll_offset: 0,
            max_scroll: 0,
            follow_bottom: true,
            awaiting_response: false,
            streaming: false,
            stream_message_index: None,
            spinner_frame: 0,
            moon_frame: 0,
            moon_tick: 0,
            suggestions: Vec::new(),
            suggestion_index: 0,
            ghost: String::new(),
            cancel_handle: None,
        }
    }

    pub fn add_message(&mut self, msg: DisplayMessage) {
        self.messages.push_back(msg);
        while self.messages.len() > 500 {
            self.messages.pop_front();
        }
    }

    pub fn add_user_input(&mut self, text: &str) {
        self.add_message(DisplayMessage {
            role: "user".to_string(),
            content: text.to_string(),
            reasoning: None,
            stopped: false,
        });
    }

    /// Start a new streaming assistant message; returns its index.
    pub fn begin_stream(&mut self) -> usize {
        self.add_message(DisplayMessage {
            role: "assistant".to_string(),
            content: String::new(),
            reasoning: None,
            stopped: false,
        });
        let idx = self.messages.len() - 1;
        self.streaming = true;
        self.stream_message_index = Some(idx);
        idx
    }

    /// Append delta to the streaming message.
    pub fn push_stream_delta(&mut self, content: Option<String>, reasoning: Option<String>) {
        if let Some(idx) = self.stream_message_index {
            if let Some(msg) = self.messages.get_mut(idx) {
                if let Some(c) = content {
                    msg.content.push_str(&c);
                }
                if let Some(r) = reasoning {
                    msg.reasoning.get_or_insert_with(String::new).push_str(&r);
                }
            }
        }
    }

    /// Finalize the current streaming display message without ending the
    /// turn (used between tool iterations; the task keeps running).
    pub fn finish_stream_step(&mut self) {
        if let Some(idx) = self.stream_message_index {
            if let Some(msg) = self.messages.get_mut(idx) {
                msg.stopped = false;
            }
        }
        self.streaming = false;
        self.stream_message_index = None;
    }

    /// Finalize the streaming message and end the turn.
    pub fn end_stream(&mut self, stopped: bool) {
        if let Some(idx) = self.stream_message_index {
            if let Some(msg) = self.messages.get_mut(idx) {
                msg.stopped = stopped;
            }
        }
        self.streaming = false;
        self.stream_message_index = None;
        self.awaiting_response = false;
        self.cancel_handle = None;
    }

    pub fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
    }

    pub fn clear_status(&mut self) {
        self.status.clear();
    }

    pub fn context_usage(&self) -> (usize, usize, f64) {
        (
            self.conversation.total_tokens,
            self.conversation.max_context_tokens,
            self.conversation.usage_ratio(),
        )
    }

    pub fn tick_spinner(&mut self) {
        self.spinner_frame = (self.spinner_frame + 1) % SPINNER_FRAMES.len();
    }

    /// Advance the moon animation slowly (~1.7 fps at the event loop rate).
    /// Only the stars and shine change; the moon art stays constant.
    pub fn tick_moon(&mut self) {
        self.moon_tick += 1;
        if self.moon_tick.is_multiple_of(8) {
            self.moon_frame = (self.moon_frame + 1) % MOON_STAR_FRAMES.len();
        }
    }

    /// Update slash suggestions based on current input.
    pub fn update_suggestions(&mut self) {
        if self.input.starts_with('/') && !self.input.contains(' ') {
            let prefix = &self.input[1..];
            self.suggestions = COMMANDS
                .iter()
                .filter(|c| c.name[1..].starts_with(prefix))
                .cloned()
                .collect();
            self.suggestion_index = 0;
        } else {
            self.suggestions.clear();
            self.suggestion_index = 0;
        }
    }

    pub fn accept_suggestion(&mut self) {
        if let Some(suggestion) = self.suggestions.get(self.suggestion_index).cloned() {
            // Insert just the command name; argument placeholders show as
            // ghost text instead of being pasted into the input.
            if suggestion.usage.contains('<') {
                self.input = format!("{} ", suggestion.name);
            } else {
                self.input = suggestion.name.to_string();
            }
            self.input_cursor = self.input.len();
            self.suggestions.clear();
            self.update_ghost();
        }
    }

    /// Ghost text: argument hint shown inline when the input is exactly a
    /// command that takes arguments (nothing typed after it yet).
    pub fn update_ghost(&mut self) {
        self.ghost.clear();
        let trimmed = self.input.trim_end();
        for cmd in COMMANDS {
            if !cmd.usage.contains('<') {
                continue;
            }
            if trimmed == cmd.name || self.input == format!("{} ", cmd.name) {
                if let Some(pos) = cmd.usage.find('<') {
                    self.ghost = cmd.usage[pos..].to_string();
                }
                return;
            }
        }
    }

    /// Whether the last message is a stopped assistant response that can be
    /// resumed with Ctrl+R.
    pub fn can_resume(&self) -> bool {
        if self.awaiting_response || self.streaming {
            return false;
        }
        self.messages
            .back()
            .map(|m| m.role == "assistant" && m.stopped)
            .unwrap_or(false)
    }

    /// Prepare to resume a stopped response: reuse the stopped display message
    /// for new deltas. Returns false when there is nothing (or nothing
    /// usable) to resume.
    pub fn prepare_resume(&mut self) -> bool {
        if !self.can_resume() {
            return false;
        }
        let idx = self.messages.len() - 1;
        let is_empty = self
            .messages
            .get(idx)
            .map(|m| m.content.is_empty())
            .unwrap_or(true);
        if is_empty {
            // Stopped before producing anything: drop the placeholder and
            // let the next BeginStream create a fresh message.
            self.messages.remove(idx);
            return true;
        }
        if let Some(msg) = self.messages.get_mut(idx) {
            msg.stopped = false;
        }
        self.streaming = true;
        self.stream_message_index = Some(idx);
        true
    }

    pub fn handle_char(&mut self, c: char) {
        self.input.insert(self.input_cursor, c);
        self.input_cursor += c.len_utf8();
        self.update_suggestions();
        self.update_ghost();
    }

    pub fn handle_backspace(&mut self) {
        if self.input_cursor > 0 {
            let prev = self.input[..self.input_cursor]
                .char_indices()
                .last()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.input.remove(prev);
            self.input_cursor = prev;
            self.update_suggestions();
            self.update_ghost();
        }
    }

    pub fn handle_delete(&mut self) {
        if self.input_cursor < self.input.len() {
            self.input.remove(self.input_cursor);
            self.update_suggestions();
            self.update_ghost();
        }
    }

    pub fn handle_left(&mut self) {
        if self.input_cursor > 0 {
            self.input_cursor = self.input[..self.input_cursor]
                .char_indices()
                .last()
                .map(|(i, _)| i)
                .unwrap_or(0);
        }
    }

    /// Move the cursor to the start of the previous word.
    pub fn handle_word_left(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let mut i = self.input[..self.input_cursor].chars().count();
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        self.input_cursor = byte_index_of_char(&self.input, i);
    }

    /// Move the cursor to the start of the next word.
    pub fn handle_word_right(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let n = chars.len();
        let mut i = self.input[..self.input_cursor].chars().count();
        while i < n && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        self.input_cursor = byte_index_of_char(&self.input, i);
    }

    pub fn handle_right(&mut self) {
        if self.input_cursor < self.input.len() {
            self.input_cursor += self.input[self.input_cursor..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(0);
        }
    }

    pub fn handle_home(&mut self) {
        self.input_cursor = 0;
    }

    pub fn handle_end(&mut self) {
        self.input_cursor = self.input.len();
    }

    pub fn take_input(&mut self) -> String {
        let input = std::mem::take(&mut self.input);
        self.input_cursor = 0;
        self.suggestions.clear();
        self.ghost.clear();
        input
    }
}
