//! Minimal Markdown renderer that produces ratatui `Line`s.
//!
//! Supports the constructs typical in chat responses: headings, emphasis,
//! inline code, fenced code blocks, links, lists (ordered/unordered/task),
//! blockquotes and tables (rendered as plain rows).

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

const ACCENT: Color = Color::Indexed(214);
const MUTED: Color = Color::DarkGray;
const CODE: Color = Color::Indexed(116);

/// Render Markdown text into styled lines.
pub fn render_markdown(text: &str) -> Vec<Line<'static>> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(text, options);
    let mut renderer = Renderer::default();
    for event in parser {
        renderer.handle(event);
    }
    renderer.finish()
}

#[derive(Default)]
struct Renderer {
    lines: Vec<Line<'static>>,
    current: Vec<Span<'static>>,
    // Style state for nested emphasis/strong/strike.
    bold: usize,
    italic: usize,
    strike: usize,
    // Code block state
    in_code_block: bool,
    code_fence: bool,
    // List state
    list_stack: Vec<ListKind>,
    // Link state
    link_dest: Option<String>,
    link_text_start: usize,
    // Blockquote
    blockquote_depth: usize,
    // Heading
    heading_level: Option<u8>,
}

enum ListKind {
    Bullet,
    Ordered(usize),
}

impl Renderer {
    fn handle(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.text(&text),
            Event::Code(code) => {
                let style = self.text_style().fg(CODE);
                self.current.push(Span::styled(code.into_string(), style));
            }
            Event::Html(_) | Event::InlineHtml(_) => {}
            Event::FootnoteReference(name) => {
                self.current.push(Span::styled(
                    format!("[^{}]", name),
                    Style::default().fg(MUTED),
                ));
            }
            Event::SoftBreak | Event::HardBreak => self.new_line(),
            Event::Rule => {
                self.new_line();
                self.lines.push(Line::from(vec![Span::styled(
                    "────────────────────────",
                    Style::default().fg(MUTED),
                )]));
                self.new_line();
            }
            Event::TaskListMarker(done) => {
                // Replace the bullet marker with a checkbox if present.
                if self
                    .current
                    .last()
                    .map(|s| s.content.contains('•'))
                    .unwrap_or(false)
                {
                    self.current.pop();
                }
                let marker = if done { "[x] " } else { "[ ] " };
                self.current.push(Span::styled(
                    marker.to_string(),
                    Style::default().fg(ACCENT),
                ));
            }
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {}
            Tag::Heading { level, .. } => {
                self.heading_level = Some(level as u8);
                self.new_line();
            }
            Tag::BlockQuote(_) => {
                self.blockquote_depth += 1;
                self.new_line();
            }
            Tag::CodeBlock(kind) => {
                self.in_code_block = true;
                self.code_fence = matches!(kind, CodeBlockKind::Fenced(_));
                self.new_line();
            }
            Tag::List(first) => {
                self.list_stack.push(match first {
                    Some(n) => ListKind::Ordered(n as usize),
                    None => ListKind::Bullet,
                });
            }
            Tag::Item => {
                self.new_line();
                let indent = "  ".repeat(self.list_stack.len().saturating_sub(1));
                let marker = match self.list_stack.last_mut() {
                    Some(ListKind::Bullet) => format!("{}• ", indent),
                    Some(ListKind::Ordered(n)) => {
                        let m = format!("{}{}. ", indent, n);
                        *n += 1;
                        m
                    }
                    None => indent,
                };
                self.current
                    .push(Span::styled(marker, Style::default().fg(MUTED)));
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } => {
                self.link_dest = Some(dest_url.to_string());
                self.link_text_start = self.current.len();
            }
            Tag::TableRow => self.new_line(),
            Tag::TableCell => {
                if !self.current.is_empty() {
                    self.current
                        .push(Span::styled(" | ", Style::default().fg(MUTED)));
                }
            }
            Tag::Table(_) | Tag::TableHead | Tag::FootnoteDefinition(_) | Tag::MetadataBlock(_) => {
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.new_line(),
            TagEnd::Heading(_) => {
                self.heading_level = None;
                self.new_line();
            }
            TagEnd::BlockQuote(_) => {
                self.blockquote_depth = self.blockquote_depth.saturating_sub(1);
                self.new_line();
            }
            TagEnd::CodeBlock => {
                self.in_code_block = false;
                self.new_line();
            }
            TagEnd::List(_) => {
                self.list_stack.pop();
                self.new_line();
            }
            TagEnd::Item => self.new_line(),
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => {
                if let Some(dest) = self.link_dest.take() {
                    // Append the URL dimly when it differs from the text.
                    let text: String = self.current[self.link_text_start..]
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect();
                    if text != dest {
                        self.current.push(Span::styled(
                            format!(" ({})", dest),
                            Style::default().fg(MUTED),
                        ));
                    }
                }
            }
            TagEnd::Table | TagEnd::TableHead | TagEnd::TableRow => self.new_line(),
            TagEnd::TableCell | TagEnd::FootnoteDefinition => {}
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        if self.in_code_block {
            self.new_line();
            let prefix = if self.code_fence { "  │ " } else { "  " };
            for line in text.lines() {
                self.lines.push(Line::from(vec![
                    Span::styled(prefix.to_string(), Style::default().fg(MUTED)),
                    Span::styled(line.to_string(), Style::default().fg(CODE)),
                ]));
            }
            return;
        }

        let mut style = self.text_style();
        if self.heading_level.is_some() {
            style = style.add_modifier(Modifier::BOLD).fg(ACCENT);
        }
        if self.blockquote_depth > 0 {
            style = style.fg(MUTED).add_modifier(Modifier::ITALIC);
        }
        if !text.is_empty() {
            self.current.push(Span::styled(text.to_string(), style));
        }
    }

    fn text_style(&self) -> Style {
        let mut style = Style::default();
        if self.bold > 0 {
            style = style.add_modifier(Modifier::BOLD);
        }
        if self.italic > 0 {
            style = style.add_modifier(Modifier::ITALIC);
        }
        if self.strike > 0 {
            style = style.add_modifier(Modifier::CROSSED_OUT);
        }
        style
    }

    fn new_line(&mut self) {
        if !self.current.is_empty() {
            let spans = std::mem::take(&mut self.current);
            let line = if self.blockquote_depth > 0 && !self.in_code_block {
                let mut prefixed = vec![Span::styled(
                    "│ ".repeat(self.blockquote_depth),
                    Style::default().fg(MUTED),
                )];
                prefixed.extend(spans);
                Line::from(prefixed)
            } else {
                Line::from(spans)
            };
            self.lines.push(line);
        }
    }

    fn finish(mut self) -> Vec<Line<'static>> {
        self.new_line();
        // Collapse consecutive empty lines into one.
        let mut out: Vec<Line<'static>> = Vec::new();
        let mut empty_streak = 0;
        for line in self.lines {
            let is_empty =
                line.spans.is_empty() || line.spans.iter().all(|s| s.content.trim().is_empty());
            if is_empty {
                empty_streak += 1;
                if empty_streak > 1 {
                    continue;
                }
            } else {
                empty_streak = 0;
            }
            out.push(line);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::render_markdown;

    fn plain(lines: &[ratatui::text::Line]) -> String {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_headings_and_emphasis() {
        let lines = render_markdown("# Title\n\nSome **bold** and *italic* text.");
        let text = plain(&lines);
        assert!(text.contains("Title"));
        assert!(text.contains("Some bold and italic text."));
    }

    #[test]
    fn renders_code_block_without_fences() {
        let lines = render_markdown("```rust\nfn main() {}\n```");
        let text = plain(&lines);
        assert!(text.contains("fn main() {}"));
        assert!(!text.contains("```"));
    }

    #[test]
    fn renders_lists() {
        let lines = render_markdown("- one\n- two");
        let text = plain(&lines);
        assert!(text.contains("• one"));
        assert!(text.contains("• two"));
    }

    #[test]
    fn renders_inline_code_without_backticks() {
        let lines = render_markdown("Use `cargo build`.");
        let text = plain(&lines);
        assert!(text.contains("Use cargo build."));
        assert!(!text.contains('`'));
    }

    #[test]
    fn renders_task_list_checkboxes() {
        let lines = render_markdown("- [x] done\n- [ ] todo");
        let text = plain(&lines);
        assert!(text.contains("[x] done"));
        assert!(text.contains("[ ] todo"));
    }
}
