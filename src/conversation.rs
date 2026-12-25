use crate::api::Message;

#[derive(Debug, Clone)]
pub struct Conversation {
    pub messages: Vec<Message>,
    pub total_tokens: usize,
    pub max_context_tokens: usize,
}

impl Conversation {
    pub fn new(max_context_tokens: usize) -> Self {
        Self {
            messages: Vec::new(),
            total_tokens: 0,
            max_context_tokens,
        }
    }

    pub fn add_message(&mut self, message: Message, tokens: usize) {
        self.total_tokens += tokens;
        self.messages.push(message);
    }

    pub fn usage_ratio(&self) -> f64 {
        if self.max_context_tokens == 0 {
            return 0.0;
        }
        self.total_tokens as f64 / self.max_context_tokens as f64
    }

    pub fn should_compact(&self, threshold: f64) -> bool {
        self.usage_ratio() >= threshold
    }

    /// Estimate token count for a message (rough approximation: ~4 chars per token)
    pub fn estimate_tokens(text: &str) -> usize {
        (text.len() as f64 / 4.0).ceil() as usize
    }

    /// Compact the conversation by replacing older messages with a summary placeholder.
    /// Keeps the system message (if any) and the most recent messages.
    pub fn compact(&mut self, keep_recent: usize) -> Vec<Message> {
        if self.messages.len() <= keep_recent + 1 {
            return Vec::new();
        }

        // Find the system message (first message with role "system")
        let system_msg = self
            .messages
            .first()
            .filter(|m| m.role == "system")
            .cloned();

        let start_idx = if system_msg.is_some() { 1 } else { 0 };
        let end_idx = self.messages.len().saturating_sub(keep_recent);

        if end_idx <= start_idx {
            return Vec::new();
        }

        let to_summarize = &self.messages[start_idx..end_idx];
        let removed_count = to_summarize.len();
        let summary_msg = Message::system(format!(
            "[Earlier conversation compacted: {} messages summarized]",
            removed_count
        ));

        // Rebuild messages: system (if any) + summary + recent
        let mut new_messages = Vec::new();
        if let Some(sys) = system_msg {
            new_messages.push(sys);
        }
        new_messages.push(summary_msg);
        new_messages.extend_from_slice(&self.messages[end_idx..]);

        // Recalculate tokens
        self.total_tokens = new_messages
            .iter()
            .map(|m| Self::estimate_tokens(m.content_text()))
            .sum();

        self.messages = new_messages;

        vec![Message::system(format!(
            "[Compacted {} messages to save context]",
            removed_count
        ))]
    }

    pub fn clear(&mut self) {
        self.messages.clear();
        self.total_tokens = 0;
    }
}
