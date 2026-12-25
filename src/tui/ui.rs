use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

use super::app::{App, SPINNER_FRAMES};

// Design tokens (terminal-safe palette).
// One warm accent (amber) for prompts and active indicators;
// everything else is quiet: default fg for content, dim gray for metadata.
const ACCENT: Color = Color::Indexed(214); // amber
const MUTED: Color = Color::DarkGray;
const ERROR: Color = Color::Red;

fn user_text_style() -> Style {
    Style::default()
        .fg(Color::Reset)
        .add_modifier(Modifier::BOLD)
}

const MAX_VISIBLE_SUGGESTIONS: usize = 5;

pub fn render(f: &mut Frame, app: &mut App) {
    let suggestions_height = if app.suggestions.is_empty() {
        0
    } else {
        // Header + up to MAX_VISIBLE_SUGGESTIONS entries.
        app.suggestions.len().min(MAX_VISIBLE_SUGGESTIONS) as u16 + 1
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0), // messages
            Constraint::Length(suggestions_height),
            Constraint::Length(1), // input
            Constraint::Length(1), // status
        ])
        .split(f.area());

    render_messages(f, app, chunks[0]);
    if suggestions_height > 0 {
        render_suggestions(f, app, chunks[1]);
    }
    render_input(f, app, chunks[2]);
    render_status(f, app, chunks[3]);
}

fn render_messages(f: &mut Frame, app: &mut App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();

    for msg in &app.messages {
        match msg.role.as_str() {
            "user" => {
                lines.push(Line::from(vec![Span::styled(
                    "you",
                    Style::default().fg(ACCENT).add_modifier(Modifier::DIM),
                )]));
                for line in msg.content.lines() {
                    lines.push(Line::from(vec![Span::styled(
                        line.to_string(),
                        user_text_style(),
                    )]));
                }
            }
            "assistant" => {
                // Collapsed reasoning indicator
                if let Some(reasoning) = &msg.reasoning {
                    if !reasoning.is_empty() {
                        if app.show_reasoning {
                            for rline in reasoning.lines() {
                                lines.push(Line::from(vec![Span::styled(
                                    format!("  {}", rline),
                                    Style::default().fg(MUTED).add_modifier(Modifier::ITALIC),
                                )]));
                            }
                        } else {
                            lines.push(Line::from(vec![Span::styled(
                                "  [reasoning]",
                                Style::default().fg(MUTED).add_modifier(Modifier::ITALIC),
                            )]));
                        }
                    }
                }
                if msg.stopped {
                    lines.push(Line::from(vec![Span::styled(
                        "  [stopped]",
                        Style::default().fg(MUTED).add_modifier(Modifier::ITALIC),
                    )]));
                }
                if !msg.content.is_empty() {
                    lines.extend(crate::markdown::render_markdown(&msg.content));
                } else if !msg.stopped {
                    // Streaming with no content yet
                    lines.push(Line::from(vec![Span::styled(
                        "  ...",
                        Style::default().fg(MUTED),
                    )]));
                }
            }
            "system" => {
                for line in msg.content.lines() {
                    lines.push(Line::from(vec![Span::styled(
                        line.to_string(),
                        Style::default().fg(MUTED),
                    )]));
                }
            }
            "error" => {
                for line in msg.content.lines() {
                    lines.push(Line::from(vec![Span::styled(
                        line.to_string(),
                        Style::default().fg(ERROR).add_modifier(Modifier::BOLD),
                    )]));
                }
            }
            "tool_call" => {
                lines.push(Line::from(vec![
                    Span::styled("→ ", Style::default().fg(ACCENT)),
                    Span::styled(msg.content.clone(), Style::default().fg(MUTED)),
                ]));
            }
            "tool_result" => {
                if app.show_tool_results {
                    // Expanded: show the result, capped for readability.
                    let preview: String = msg.content.chars().take(2000).collect();
                    let suffix = if msg.content.chars().count() > 2000 {
                        "\n... [truncated]"
                    } else {
                        ""
                    };
                    for line in format!("{}{}", preview, suffix).lines() {
                        lines.push(Line::from(vec![Span::styled(
                            format!("  {}", line),
                            Style::default().fg(MUTED).add_modifier(Modifier::DIM),
                        )]));
                    }
                } else {
                    // Collapsed by default: one dim indicator line.
                    lines.push(Line::from(vec![Span::styled(
                        format!("  [result: {} chars]", msg.content.chars().count()),
                        Style::default().fg(MUTED).add_modifier(Modifier::ITALIC),
                    )]));
                }
            }
            _ => {}
        }
        lines.push(Line::from(""));
    }

    // Clamp scrolling to the available content so it never goes infinite.
    let max_scroll = lines.len().saturating_sub(area.height as usize);
    app.max_scroll = max_scroll.min(u16::MAX as usize) as u16;
    if app.scroll_offset > app.max_scroll {
        app.scroll_offset = app.max_scroll;
    }

    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((app.scroll_offset, 0));
    f.render_widget(paragraph, area);
}

fn render_suggestions(f: &mut Frame, app: &App, area: Rect) {
    if app.suggestions.is_empty() {
        return;
    }
    let len = app.suggestions.len();
    let visible = MAX_VISIBLE_SUGGESTIONS.min(len);
    let selected = app.suggestion_index.min(len - 1);

    // Scroll the window so the selected entry stays visible.
    let mut start = selected.saturating_sub(visible - 1);
    start = start.min(len.saturating_sub(visible));
    let end = (start + visible).min(len);

    let mut lines: Vec<Line> = Vec::new();
    let range_info = if len > visible {
        format!(" [{}-{}/{}]", start + 1, end, len)
    } else {
        String::new()
    };
    lines.push(Line::from(vec![Span::styled(
        format!(" Commands{} (tab to complete, enter to run):", range_info),
        Style::default().fg(MUTED).add_modifier(Modifier::DIM),
    )]));
    for (i, suggestion) in app.suggestions.iter().enumerate().skip(start).take(visible) {
        let is_selected = i == selected;
        let style = if is_selected {
            Style::default().fg(ACCENT)
        } else {
            Style::default().fg(MUTED)
        };
        let marker = if is_selected { "> " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(marker, style),
            Span::styled(format!("{:<12}", suggestion.name), style),
            Span::styled(suggestion.description, Style::default().fg(MUTED)),
        ]));
    }
    let paragraph = Paragraph::new(lines);
    f.render_widget(paragraph, area);
}

fn render_input(f: &mut Frame, app: &App, area: Rect) {
    let prefix = "› ";
    let prefix_width = 2u16; // '›' and space are single-width
    let available = (area.width as usize)
        .saturating_sub(prefix_width as usize)
        .max(1);

    let cursor_chars = app.input[..app.input_cursor].chars().count();
    let total_chars = app.input.chars().count();

    // Horizontal scroll so the cursor always stays visible.
    let offset = cursor_chars.saturating_sub(available - 1).min(total_chars);
    let visible: String = app.input.chars().skip(offset).collect();

    let mut spans = vec![Span::styled(
        prefix.to_string(),
        Style::default().fg(ACCENT),
    )];
    spans.push(Span::styled(visible, Style::default().fg(Color::Reset)));
    if !app.ghost.is_empty() && offset == 0 {
        spans.push(Span::styled(
            app.ghost.clone(),
            Style::default().fg(MUTED).add_modifier(Modifier::DIM),
        ));
    }
    let paragraph = Paragraph::new(Line::from(spans));
    f.render_widget(paragraph, area);

    // Show the terminal cursor at the input position.
    let cursor_x = area.x + prefix_width + (cursor_chars - offset) as u16;
    let cursor_x = cursor_x.min(area.x + area.width.saturating_sub(1));
    f.set_cursor_position((cursor_x, area.y));
}

fn render_status(f: &mut Frame, app: &App, area: Rect) {
    let (used, total, ratio) = app.context_usage();
    let context_pct = (ratio * 100.0) as usize;

    let mut spans: Vec<Span> = Vec::new();

    if app.awaiting_response || app.streaming {
        let frame = SPINNER_FRAMES[app.spinner_frame % SPINNER_FRAMES.len()];
        spans.push(Span::styled(
            format!(" {} working", frame),
            Style::default().fg(ACCENT),
        ));
        spans.push(Span::styled("  esc to stop", Style::default().fg(MUTED)));
    } else {
        spans.push(Span::styled(
            format!("{} ", app.current_model),
            Style::default().fg(MUTED),
        ));
        spans.push(Span::styled(
            format!(
                "| effort: {} ",
                app.current_effort.as_deref().unwrap_or("auto")
            ),
            Style::default().fg(MUTED),
        ));
        let ctx_color = if ratio > 0.9 {
            ERROR
        } else if ratio > 0.7 {
            Color::Yellow
        } else {
            MUTED
        };
        spans.push(Span::styled(
            format!("| context: {}/{} ({}%) ", used, total, context_pct),
            Style::default().fg(ctx_color),
        ));
        spans.push(Span::styled(
            "| ctrl+o: details ",
            Style::default().fg(MUTED),
        ));
        if app.can_resume() {
            spans.push(Span::styled(
                "| ctrl+r: resume ",
                Style::default().fg(ACCENT),
            ));
        }
    }

    if !app.status.is_empty() {
        spans.push(Span::styled(
            format!("| {}", app.status),
            Style::default().fg(MUTED),
        ));
    }

    let paragraph = Paragraph::new(Line::from(spans));
    f.render_widget(paragraph, area);
}
