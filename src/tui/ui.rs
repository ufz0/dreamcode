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

fn assistant_text_style() -> Style {
    Style::default().fg(Color::Reset)
}

pub fn render(f: &mut Frame, app: &App) {
    let suggestions_height = if app.suggestions.is_empty() {
        0
    } else {
        (app.suggestions.len() as u16 + 1).min(6) // up to 5 suggestions + header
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

fn render_messages(f: &mut Frame, app: &App, area: Rect) {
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
                    for line in msg.content.lines() {
                        lines.push(Line::from(vec![Span::styled(
                            line.to_string(),
                            assistant_text_style(),
                        )]));
                    }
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
                for line in msg.content.lines() {
                    lines.push(Line::from(vec![Span::styled(
                        format!("  {}", line),
                        Style::default().fg(MUTED).add_modifier(Modifier::DIM),
                    )]));
                }
            }
            _ => {}
        }
        lines.push(Line::from(""));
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
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![Span::styled(
        " Commands (tab to complete, enter to run):",
        Style::default().fg(MUTED).add_modifier(Modifier::DIM),
    )]));
    for (i, suggestion) in app.suggestions.iter().enumerate() {
        let selected = i == app.suggestion_index;
        let style = if selected {
            Style::default().fg(ACCENT)
        } else {
            Style::default().fg(MUTED)
        };
        let marker = if selected { "> " } else { "  " };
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
    let mut spans = vec![Span::styled("› ", Style::default().fg(ACCENT))];
    spans.push(Span::styled(
        app.input.clone(),
        Style::default().fg(Color::Reset),
    ));
    if !app.ghost.is_empty() {
        spans.push(Span::styled(
            app.ghost.clone(),
            Style::default().fg(MUTED).add_modifier(Modifier::DIM),
        ));
    }
    let paragraph = Paragraph::new(Line::from(spans));
    f.render_widget(paragraph, area);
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
            "| ctrl+o: reasoning ",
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
