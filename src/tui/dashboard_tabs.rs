use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame,
};

use super::types::{ActiveTab, TuiState};
use super::{format_screen_time, truncate_name};
use crate::monitor::metrics::AppDetail;

fn app_list_item(idx: usize, app: &AppDetail, is_sel: bool) -> ListItem<'static> {
    let fg = |sel: Color, norm: Color| if is_sel { sel } else { norm };
    let num_s = Style::default()
        .fg(fg(Color::Yellow, Color::DarkGray))
        .add_modifier(if is_sel {
            Modifier::BOLD
        } else {
            Modifier::empty()
        });
    let name_s = Style::default()
        .fg(fg(Color::Yellow, Color::White))
        .add_modifier(Modifier::BOLD);
    let mem_s = Style::default().fg(Color::Cyan).add_modifier(if is_sel {
        Modifier::BOLD
    } else {
        Modifier::empty()
    });
    let cpu_s = Style::default()
        .fg(fg(Color::LightYellow, Color::Yellow))
        .add_modifier(if is_sel {
            Modifier::BOLD
        } else {
            Modifier::empty()
        });
    ListItem::new(Line::from(vec![
        Span::styled(format!(" #{:<2} ", idx + 1), num_s),
        Span::styled(format!("{:<18}", truncate_name(&app.name, 18)), name_s),
        Span::styled(format!("{:>5} MB", app.ram_mb), mem_s),
        Span::raw(" | "),
        Span::styled(format!("{:>5.1}% CPU", app.cpu_pct), cpu_s),
    ]))
}

pub(super) fn render_live_tab(
    f: &mut Frame,
    area: Rect,
    state: &mut TuiState,
    visible_apps: &[AppDetail],
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);
    let selected_idx = state.list_state.selected().unwrap_or(0);
    let items: Vec<ListItem> = visible_apps
        .iter()
        .enumerate()
        .map(|(idx, app)| app_list_item(idx, app, idx == selected_idx))
        .collect();
    let search_str = if state.search_active || !state.search_query.is_empty() {
        format!(" | 🔍 Query: '{}'", state.search_query)
    } else {
        String::new()
    };
    let count = visible_apps.len();
    let title = format!(
        " 📊 Applications (#{}/{} | Sort: {} {} [s/o] | Limit: {} [t]{search_str}) ",
        if count > 0 { selected_idx + 1 } else { 0 },
        count,
        state.sort_metric.label(),
        state.sort_order.symbol(),
        state.limit_mode.label(),
    );
    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(35, 45, 65))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    f.render_stateful_widget(list, cols[0], &mut state.list_state);
    render_process_inspector(f, cols[1], visible_apps.get(selected_idx));
}

fn inspector_lines(app: &AppDetail) -> Vec<Line<'static>> {
    let mut out = vec![
        Line::from(vec![
            Span::styled("App Name: ", Style::default().fg(Color::Gray)),
            Span::styled(
                app.name.clone(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Path: ", Style::default().fg(Color::Gray)),
            Span::styled(app.exe_path.clone(), Style::default().fg(Color::DarkGray)),
        ]),
    ];
    if !app.cmdline.is_empty() {
        out.push(Line::from(vec![
            Span::styled("Command: ", Style::default().fg(Color::Gray)),
            Span::styled(
                truncate_name(&app.cmdline, 75),
                Style::default().fg(Color::White),
            ),
        ]));
    }
    let ram = format!("{} MB ({:.1}% of System RAM)", app.ram_mb, app.ram_pct);
    out.push(Line::from(vec![
        Span::styled("Instances: ", Style::default().fg(Color::Gray)),
        Span::styled(
            format!("{} processes", app.process_count),
            Style::default().fg(Color::Magenta),
        ),
    ]));
    out.push(Line::from(vec![
        Span::styled("Physical RAM: ", Style::default().fg(Color::Gray)),
        Span::styled(
            ram,
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    out.push(Line::from(vec![
        Span::styled("App CPU Load: ", Style::default().fg(Color::Gray)),
        Span::styled(
            format!("{:.1}%", app.cpu_pct),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    out
}

fn render_process_inspector(f: &mut Frame, area: Rect, app: Option<&AppDetail>) {
    let lines = match app {
        Some(selected) => inspector_lines(selected),
        None => vec![Line::from(Span::raw("No process matches filter"))],
    };
    let block = Block::default()
        .title(" 🔍 Process Inspector ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow));
    f.render_widget(
        Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
        area,
    );
}

pub(super) fn render_analytics_tab(f: &mut Frame, area: Rect, state: &TuiState) {
    let items: Vec<ListItem> = if state.cached_analytics.is_empty() {
        vec![ListItem::new(Span::styled(
            "  No screen time logged yet for today",
            Style::default().fg(Color::DarkGray),
        ))]
    } else {
        let avail_w = area.width.saturating_sub(4) as usize;
        let max_len = state
            .cached_analytics
            .iter()
            .map(|e| e.app_name.chars().count())
            .max()
            .unwrap_or(25);
        let name_w = max_len.clamp(25, avail_w.saturating_sub(18).max(25));
        state
            .cached_analytics
            .iter()
            .enumerate()
            .map(|(idx, e)| {
                let name = truncate_name(&e.app_name, name_w);
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!(" #{:<2} ", idx + 1),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(
                        format!("{name:<name_w$}  "),
                        Style::default()
                            .fg(Color::Magenta)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format_screen_time(e.total_seconds),
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]))
            })
            .collect()
    };
    let block = Block::default()
        .title(" 📈 Today's Accumulated Active Window Screen Time ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta));
    f.render_widget(List::new(items).block(block), area);
}

fn key_pair(key: &'static str, color: Color, desc: String) -> [Span<'static>; 2] {
    [
        Span::styled(key, Style::default().fg(color).add_modifier(Modifier::BOLD)),
        Span::styled(desc, Style::default().fg(Color::DarkGray)),
    ]
}

pub(super) fn render_footer(f: &mut Frame, area: Rect, state: &TuiState) {
    let mut spans = vec![Span::styled(
        " Keys: ",
        Style::default().fg(Color::DarkGray),
    )];
    if state.active_tab == ActiveTab::MediaSync {
        let group = state.media_tab_state.group_mode.label();
        spans.extend(key_pair("Tab", Color::Magenta, " view | ".into()));
        spans.extend(key_pair("↑/↓", Color::Cyan, " select | ".into()));
        spans.extend(key_pair(
            "s / Enter",
            Color::Green,
            " manual sync | ".into(),
        ));
        spans.extend(key_pair("f", Color::Yellow, " force sync | ".into()));
        spans.extend(key_pair("m", Color::LightMagenta, " map | ".into()));
        spans.extend(key_pair("d", Color::Red, " remove | ".into()));
        spans.extend(key_pair("l", Color::Cyan, " more | ".into()));
        spans.extend(key_pair("r", Color::Cyan, " refresh | ".into()));
        spans.extend(key_pair(
            "g",
            Color::Magenta,
            format!(" group ({group}) | "),
        ));
        spans.extend(key_pair("q", Color::Yellow, " exit".into()));
    } else {
        let pause = if state.is_paused { "resume" } else { "pause" };
        let sort = state.sort_metric.label();
        let ord = state.sort_order.symbol();
        let lim = state.limit_mode.label();
        spans.extend(key_pair("Tab", Color::Magenta, " view | ".into()));
        spans.extend(key_pair("/", Color::Cyan, " search | ".into()));
        spans.extend(key_pair("K", Color::Red, " kill | ".into()));
        spans.extend(key_pair("e", Color::Green, " AI export | ".into()));
        spans.extend(key_pair("s", Color::Cyan, format!(" sort ({sort}) | ")));
        spans.extend(key_pair("o", Color::Cyan, format!(" order ({ord}) | ")));
        spans.extend(key_pair("t", Color::Cyan, format!(" limit ({lim}) | ")));
        spans.extend(key_pair("p", Color::Cyan, format!(" {pause} | ")));
        spans.extend(key_pair("q", Color::Yellow, " exit".into()));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}
