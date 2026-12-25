use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};

use super::app::{App, MOON_ROWS, MOON_STAR_FRAMES, SPINNER_FRAMES};

// Design tokens (terminal-safe palette).
// Amber accent with quiet panels; the header stays transparent so it does
// not read as a solid block.
const ACCENT: Color = Color::Indexed(214); // amber
const PANEL_BG: Color = Color::Indexed(236); // dark slate
const BORDER: Color = Color::Indexed(240); // muted gray border
const TEXT_DIM: Color = Color::Indexed(250); // light gray for bars
const MUTED: Color = Color::DarkGray;
const ERROR: Color = Color::Red;
const MOON_COLOR: Color = Color::Indexed(223); // pale gold moon
const STAR_COLOR: Color = Color::Indexed(227); // bright star shine

const MAX_VISIBLE_SUGGESTIONS: usize = 5;

fn user_text_style() -> Style {
    Style::default()
        .fg(Color::Reset)
        .add_modifier(Modifier::BOLD)
}

pub fn render(f: &mut Frame, app: &mut App) {
    let suggestions_height = if app.suggestions.is_empty() {
        0
    } else {
        // Header line + visible entries + top/bottom borders.
        app.suggestions.len().min(MAX_VISIBLE_SUGGESTIONS) as u16 + 3
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5), // header bar with animated moon
            Constraint::Min(0),    // messages
            Constraint::Length(suggestions_height),
            Constraint::Length(3), // input (bordered)
            Constraint::Length(1), // status bar
        ])
        .split(f.area());

    render_header(f, app, chunks[0]);
    render_messages(f, app, chunks[1]);
    if suggestions_height > 0 {
        render_suggestions(f, app, chunks[2]);
    }
    render_input(f, app, chunks[3]);
    render_status(f, app, chunks[4]);
}

fn render_header(f: &mut Frame, app: &App, area: Rect) {
    // Animated ASCII moon on the left. The moon art is constant; only the
    // star/shine cells are overlaid per frame.
    let moon_width = 20;
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(moon_width), Constraint::Min(0)])
        .split(area);

    let frame = app.moon_frame % MOON_STAR_FRAMES.len();
    let mut rows: Vec<Vec<char>> = MOON_ROWS.iter().map(|row| row.chars().collect()).collect();
    let mut star_cells: Vec<(usize, usize)> = Vec::new();
    for &(row, col, glyph) in MOON_STAR_FRAMES[frame] {
        if row < rows.len() && col < rows[row].len() {
            rows[row][col] = glyph;
            star_cells.push((row, col));
        }
    }

    let mut moon_lines: Vec<Line> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut spans: Vec<Span> = Vec::new();
        let mut current = String::new();
        let mut current_is_star = false;
        for (c, ch) in row.iter().enumerate() {
            let is_star = star_cells.contains(&(r, c));
            if !current.is_empty() && is_star != current_is_star {
                spans.push(moon_span(std::mem::take(&mut current), current_is_star));
            }
            current_is_star = is_star;
            current.push(*ch);
        }
        if !current.is_empty() {
            spans.push(moon_span(current, current_is_star));
        }
        moon_lines.push(Line::from(spans));
    }
    let moon = Paragraph::new(moon_lines);
    f.render_widget(moon, chunks[0]);

    // Brand/model/goal info, vertically centered next to the moon.
    let mut spans = vec![
        Span::styled(
            " dreamcode ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" | model: {}", app.current_model),
            Style::default().fg(TEXT_DIM),
        ),
    ];
    if let Some(goal) = &app.goal {
        let truncated: String = goal.chars().take(40).collect();
        let suffix = if goal.chars().count() > 40 { "..." } else { "" };
        spans.push(Span::styled(
            format!(" | goal: {}{}", truncated, suffix),
            Style::default().fg(TEXT_DIM),
        ));
    }
    let info_area = Rect {
        y: chunks[1].y + 2,
        height: 1,
        ..chunks[1]
    };
    let paragraph = Paragraph::new(Line::from(spans));
    f.render_widget(paragraph, info_area);
}

fn moon_span(text: String, is_star: bool) -> Span<'static> {
    let color = if is_star { STAR_COLOR } else { MOON_COLOR };
    Span::styled(text, Style::default().fg(color))
}

fn render_messages(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .title(" Conversation ")
        .title_style(Style::default().fg(MUTED));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();

    for msg in &app.messages {
        match msg.role.as_str() {
            "user" => {
                lines.push(Line::from(vec![Span::styled(
                    "you",
                    Style::default().fg(ACCENT).add_modifier(Modifier::DIM),
                )]));
                for line in msg.content.lines() {
                    lines.push(Line::from(vec![
                        Span::styled(
                            "│ ",
                            Style::default().fg(ACCENT).add_modifier(Modifier::DIM),
                        ),
                        Span::styled(line.to_string(), user_text_style()),
                    ]));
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
                    // Collapsed by default: indicator plus a one-line
                    // preview so the result does not look truncated.
                    lines.push(Line::from(vec![Span::styled(
                        format!("  [result: {} chars]", msg.content.chars().count()),
                        Style::default().fg(MUTED).add_modifier(Modifier::ITALIC),
                    )]));
                    let preview: String = msg
                        .content
                        .lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(80)
                        .collect();
                    if !preview.is_empty() {
                        lines.push(Line::from(vec![Span::styled(
                            format!("  {}", preview),
                            Style::default().fg(MUTED).add_modifier(Modifier::DIM),
                        )]));
                    }
                }
            }
            _ => {}
        }
        lines.push(Line::from(""));
    }

    // Auto-scroll: while following, stick to the bottom so new content
    // (streaming, expanded reasoning) stays visible. Once the user scrolls
    // up, keep their position; if content shrinks back to fit, resume
    // following.
    let max_scroll = lines.len().saturating_sub(inner.height as usize);
    app.max_scroll = max_scroll.min(u16::MAX as usize) as u16;
    if app.follow_bottom {
        app.scroll_offset = app.max_scroll;
    } else if app.scroll_offset > app.max_scroll {
        app.scroll_offset = app.max_scroll;
        app.follow_bottom = true;
    }

    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((app.scroll_offset, 0));
    f.render_widget(paragraph, inner);
}

fn render_suggestions(f: &mut Frame, app: &App, area: Rect) {
    if app.suggestions.is_empty() {
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .title(" Commands ")
        .title_style(Style::default().fg(MUTED));
    let inner = block.inner(area);
    f.render_widget(block, area);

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
        format!("{} (tab: complete, enter: run):", range_info),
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
    f.render_widget(paragraph, inner);
}

fn render_input(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT))
        .title(" Input ")
        .title_style(Style::default().fg(MUTED));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let prefix = "› ";
    let prefix_width = 2u16; // '›' and space are single-width
    let available = (inner.width as usize)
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
    f.render_widget(paragraph, inner);

    // Show the terminal cursor at the input position.
    let cursor_x = inner.x + prefix_width + (cursor_chars - offset) as u16;
    let cursor_x = cursor_x.min(inner.x + inner.width.saturating_sub(1));
    f.set_cursor_position((cursor_x, inner.y));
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
        spans.push(Span::styled("  esc to stop", Style::default().fg(TEXT_DIM)));
    } else {
        spans.push(Span::styled(
            format!("{} ", app.current_model),
            Style::default().fg(TEXT_DIM),
        ));
        spans.push(Span::styled(
            format!(
                "| effort: {} ",
                app.current_effort.as_deref().unwrap_or("auto")
            ),
            Style::default().fg(TEXT_DIM),
        ));
        let ctx_color = if ratio > 0.9 {
            ERROR
        } else if ratio > 0.7 {
            Color::Yellow
        } else {
            TEXT_DIM
        };
        spans.push(Span::styled(
            format!("| context: {}/{} ({}%) ", used, total, context_pct),
            Style::default().fg(ctx_color),
        ));
        spans.push(Span::styled(
            "| ctrl+o: details ",
            Style::default().fg(TEXT_DIM),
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
            Style::default().fg(TEXT_DIM),
        ));
    }

    let paragraph =
        Paragraph::new(Line::from(spans)).style(Style::default().bg(PANEL_BG).fg(TEXT_DIM));
    f.render_widget(paragraph, area);
}
