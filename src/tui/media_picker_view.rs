use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
    Frame,
};

use super::media_picker::MediaPickerState;

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn build_search_box(state: &MediaPickerState) -> Paragraph<'static> {
    let folder_label = state
        .folder
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(no folder)".to_string());
    let hint = if state.searching {
        "searching…".to_string()
    } else if let Some(ref msg) = state.status {
        msg.clone()
    } else if state.results.is_empty() {
        "0 result(s) — press Ctrl+R to retry".to_string()
    } else {
        format!("{} result(s)", state.results.len())
    };
    Paragraph::new(vec![
        Line::from(vec![
            Span::styled("Folder: ", Style::default().fg(Color::DarkGray)),
            Span::styled(folder_label, Style::default().fg(Color::Gray)),
        ]),
        Line::from(vec![
            Span::styled("Search: ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{}_", state.query),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("   {hint}"), Style::default().fg(Color::DarkGray)),
        ]),
    ])
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::DarkGray)),
    )
}

fn build_result_items(state: &MediaPickerState) -> Vec<ListItem<'static>> {
    state
        .results
        .iter()
        .enumerate()
        .map(|(idx, node)| {
            let style = if idx == state.selected {
                Style::default()
                    .bg(Color::Rgb(35, 30, 50))
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            let ep_label = if node.num_episodes > 0 {
                format!("  ({} ep)", node.num_episodes)
            } else {
                String::new()
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:>8}  ", node.id),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("[{:<7}] ", node.media_type.as_deref().unwrap_or("?")),
                    style,
                ),
                Span::styled(node.title.clone(), style),
                Span::styled(ep_label, Style::default().fg(Color::DarkGray)),
            ]))
        })
        .collect()
}

fn build_footer(needs_query: bool) -> Paragraph<'static> {
    let enter_label = if needs_query {
        " search "
    } else {
        " bind folder "
    };
    Paragraph::new(Line::from(vec![
        Span::styled(
            " ↑/↓ ",
            Style::default().bg(Color::DarkGray).fg(Color::White),
        ),
        Span::raw(" select   "),
        Span::styled(
            " Enter ",
            Style::default().bg(Color::Green).fg(Color::Black),
        ),
        Span::raw(enter_label),
        Span::styled(
            " Ctrl+R ",
            Style::default().bg(Color::Cyan).fg(Color::Black),
        ),
        Span::raw(" re-query   "),
        Span::styled(
            " Esc ",
            Style::default().bg(Color::DarkGray).fg(Color::White),
        ),
        Span::raw(" cancel "),
    ]))
    .alignment(Alignment::Center)
}

pub fn render_media_picker(f: &mut Frame, area: Rect, state: &MediaPickerState) {
    if !state.visible {
        return;
    }
    let popup = centered_rect(76, 68, area);
    f.render_widget(Clear, popup);
    let block = Block::default()
        .title(" 🔗 Map Folder to MyAnimeList ")
        .borders(Borders::ALL)
        .border_style(
            Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        );
    let inner = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(4),
            Constraint::Length(2),
        ])
        .margin(1)
        .split(popup);
    f.render_widget(block, popup);
    f.render_widget(build_search_box(state), inner[0]);
    let list = List::new(build_result_items(state)).block(
        Block::default()
            .title(" Search Results ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    f.render_widget(list, inner[1]);
    f.render_widget(build_footer(state.needs_query()), inner[2]);
}
