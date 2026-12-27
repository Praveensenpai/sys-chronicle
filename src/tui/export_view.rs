use chrono::{DateTime, Local};
use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

use super::centered_rect;
use super::types::{ExportModalState, ExportPreset};
use crate::monitor::metrics::AppDetail;

pub(super) fn render_kill_modal(f: &mut Frame, root: Rect, target: &AppDetail) {
    let area = centered_rect(50, 25, root);
    f.render_widget(Clear, area);
    let red = Style::default().fg(Color::Red).add_modifier(Modifier::BOLD);
    let yel = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    let grn = Style::default()
        .fg(Color::Green)
        .add_modifier(Modifier::BOLD);
    let modal_text = vec![
        Line::from(vec![
            Span::styled("⚡ Terminate Application ", red),
            Span::styled(format!("'{}'", target.name), yel),
            Span::raw("?"),
        ]),
        Line::from(Span::styled(
            format!(
                "Instances: {} processes | RAM: {} MB",
                target.process_count, target.ram_mb
            ),
            Style::default().fg(Color::Gray),
        )),
        Line::from(Span::styled(
            "This will send SIGTERM/kill signals to these processes.",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(" Press ", Style::default().fg(Color::Gray)),
            Span::styled("y/Y", grn),
            Span::styled(" to confirm | ", Style::default().fg(Color::Gray)),
            Span::styled("n/Esc", yel),
            Span::styled(" to cancel", Style::default().fg(Color::Gray)),
        ]),
    ];
    let block = Paragraph::new(modal_text)
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .title(" ⚠️ Confirm Process Termination ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Red)),
        );
    f.render_widget(block, area);
}

pub(super) fn render_export_modal(
    f: &mut Frame,
    root: Rect,
    state: &ExportModalState,
    now: DateTime<Local>,
) {
    let area = centered_rect(58, 40, root);
    f.render_widget(Clear, area);
    match state {
        ExportModalState::Menu { selected } => render_export_menu(f, area, *selected, now),
        ExportModalState::InputSpecificDate { input, error } => {
            render_specific_date_modal(f, area, input, error.as_deref());
        }
        ExportModalState::InputDateRange {
            start_input,
            end_input,
            editing_end,
            error,
        } => {
            render_date_range_modal(
                f,
                area,
                start_input,
                end_input,
                *editing_end,
                error.as_deref(),
            );
        }
    }
}

fn render_export_menu(f: &mut Frame, area: Rect, selected: usize, now: DateTime<Local>) {
    let mut lines = vec![
        Line::from(Span::styled(
            "📋 Export AI Activity Chronicle",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Select time range to copy formatted Markdown payload to clipboard (wl-copy):",
            Style::default().fg(Color::Gray),
        )),
        Line::from(""),
    ];
    for (idx, preset) in ExportPreset::ALL.iter().enumerate() {
        let label = preset.label_with_date(now);
        if idx == selected {
            let s = Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
                .bg(Color::Rgb(40, 50, 70));
            lines.push(Line::from(vec![
                Span::styled(
                    " ▶ ",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(label, s),
            ]));
        } else {
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::styled(label, Style::default().fg(Color::White)),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " [↑/↓/j/k] Navigate  [1-6] Quick Select  [Enter] Confirm  [Esc] Cancel ",
        Style::default().fg(Color::DarkGray),
    )));
    let block = Block::default()
        .title(" 📋 Export AI Payload ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_specific_date_modal(f: &mut Frame, area: Rect, input: &str, error: Option<&str>) {
    let hint = match error {
        Some(err) => Line::from(Span::styled(
            format!(" ⚠️  {err}"),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )),
        None => Line::from(Span::styled(
            " Example: 2026-08-15",
            Style::default().fg(Color::DarkGray),
        )),
    };
    let lines = vec![
        Line::from(Span::styled(
            "📅 Export Specific Date",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Enter target date in YYYY-MM-DD format:",
            Style::default().fg(Color::Gray),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(" Date: [ ", Style::default().fg(Color::White)),
            Span::styled(
                input,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("█", Style::default().fg(Color::Cyan)),
            Span::styled(" ]", Style::default().fg(Color::White)),
        ]),
        Line::from(""),
        hint,
        Line::from(""),
        Line::from(Span::styled(
            " [Enter] Export & Copy  [Esc] Back to Menu ",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    let block = Block::default()
        .title(" 📅 Specific Date Export ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn date_field_line(label: &str, value: &str, active: bool) -> Line<'static> {
    let style = if active {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
            .bg(Color::Rgb(40, 50, 70))
    } else {
        Style::default().fg(Color::White)
    };
    Line::from(vec![
        Span::styled(format!(" {label} [ "), Style::default().fg(Color::White)),
        Span::styled(value.to_string(), style),
        Span::styled(
            if active { "█" } else { "" },
            Style::default().fg(Color::Cyan),
        ),
        Span::styled(" ]", Style::default().fg(Color::White)),
        Span::styled(
            if active { " ◀ active" } else { "" },
            Style::default().fg(Color::Yellow),
        ),
    ])
}

fn render_date_range_modal(
    f: &mut Frame,
    area: Rect,
    start_input: &str,
    end_input: &str,
    editing_end: bool,
    error: Option<&str>,
) {
    let hint = match error {
        Some(err) => Line::from(Span::styled(
            format!(" ⚠️  {err}"),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )),
        None => Line::from(Span::styled(
            " Use Tab to switch between Start Date and End Date",
            Style::default().fg(Color::DarkGray),
        )),
    };
    let lines = vec![
        Line::from(Span::styled(
            "📅 Export Custom Date Range",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Enter start and end dates (YYYY-MM-DD):",
            Style::default().fg(Color::Gray),
        )),
        Line::from(""),
        date_field_line("Start Date:", start_input, !editing_end),
        date_field_line("End Date:  ", end_input, editing_end),
        Line::from(""),
        hint,
        Line::from(""),
        Line::from(Span::styled(
            " [Tab] Switch Field  [Enter] Confirm & Export  [Esc] Back to Menu ",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    let block = Block::default()
        .title(" 📅 Date Range Export ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    f.render_widget(Paragraph::new(lines).block(block), area);
}
