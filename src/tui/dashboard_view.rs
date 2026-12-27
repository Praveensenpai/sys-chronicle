use chrono::{DateTime, Local};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph, Wrap},
    Frame,
};
use std::time::Duration;

use super::dashboard_tabs::{render_analytics_tab, render_footer, render_live_tab};
use super::export_view::{render_export_modal, render_kill_modal};
use super::format_relative_time;
use super::media_picker::render_media_picker;
use super::media_tab::render_media_tab;
use super::types::{ActiveTab, TuiState};
use crate::monitor::metrics::AppDetail;

pub(super) fn render_tui(
    f: &mut Frame,
    state: &mut TuiState,
    visible_apps: &[AppDetail],
    now: DateTime<Local>,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(5),
            Constraint::Length(9),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .split(f.size());
    render_header(f, chunks[0], state, now);
    render_top_row(f, chunks[1], state);
    render_gauges(f, chunks[2], state);
    match state.active_tab {
        ActiveTab::Live => render_live_tab(f, chunks[3], state, visible_apps),
        ActiveTab::Analytics => render_analytics_tab(f, chunks[3], state),
        ActiveTab::MediaSync => render_media_tab(f, chunks[3], &mut state.media_tab_state),
    }
    render_media_picker(f, f.size(), &state.media_picker_state);
    render_footer(f, chunks[4], state);
    if let Some(ref target) = state.kill_modal_target {
        render_kill_modal(f, f.size(), target);
    }
    if let Some(ref export_state) = state.export_modal {
        render_export_modal(f, f.size(), export_state, now);
    }
}

fn tab_style(active: bool, color: Color) -> Style {
    if active {
        Style::default()
            .fg(color)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

fn status_badge(state: &TuiState, now: DateTime<Local>) -> Span<'static> {
    if !state.is_paused {
        let s = Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD);
        return Span::styled(" 🟢 LIVE ", s);
    }
    let elapsed = state
        .paused_at
        .map(|t| (now - t).num_seconds().max(0))
        .unwrap_or(0);
    let s = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    Span::styled(
        format!(" ⏸️ PAUSED ({}) ", format_relative_time(elapsed)),
        s,
    )
}

fn render_header(f: &mut Frame, area: Rect, state: &TuiState, now: DateTime<Local>) {
    let toast = state
        .toast_message
        .as_ref()
        .filter(|(_, inst)| inst.elapsed() < Duration::from_secs(3))
        .map(|(m, _)| {
            let s = Style::default()
                .fg(Color::LightGreen)
                .add_modifier(Modifier::BOLD);
            Span::styled(format!(" | {m} "), s)
        })
        .unwrap_or_else(|| Span::raw(""));
    let title_s = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let line = Line::from(vec![
        Span::styled(" ⏱️  SysChronicle ", title_s),
        Span::styled(
            format!("v{}", env!("CARGO_PKG_VERSION")),
            Style::default().fg(Color::DarkGray),
        ),
        Span::raw(" | "),
        status_badge(state, now),
        Span::raw(" | Tab: ["),
        Span::styled(
            "Live Dashboard (Tab)",
            tab_style(state.active_tab == ActiveTab::Live, Color::Cyan),
        ),
        Span::raw("] ["),
        Span::styled(
            "Daily Analytics (Tab)",
            tab_style(state.active_tab == ActiveTab::Analytics, Color::Magenta),
        ),
        Span::raw("] ["),
        Span::styled(
            "Anime & MAL Sync (Tab)",
            tab_style(state.active_tab == ActiveTab::MediaSync, Color::Yellow),
        ),
        Span::raw("]"),
        toast,
    ]);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    f.render_widget(Paragraph::new(line).block(block), area);
}

fn health_line(health_pct: Option<f32>, cycle_count: Option<u32>) -> Line<'static> {
    let color_for = |h: f32| {
        if h >= 80.0 {
            Color::Green
        } else if h >= 60.0 {
            Color::Yellow
        } else {
            Color::Red
        }
    };
    match (health_pct, cycle_count) {
        (Some(h), Some(c)) => Line::from(vec![
            Span::styled("Health: ", Style::default().fg(Color::Gray)),
            Span::styled(
                format!("{h:.1}%"),
                Style::default()
                    .fg(color_for(h))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" ({c} cyc)"), Style::default().fg(Color::DarkGray)),
        ]),
        (Some(h), None) => Line::from(vec![
            Span::styled("Health: ", Style::default().fg(Color::Gray)),
            Span::styled(
                format!("{h:.1}%"),
                Style::default()
                    .fg(color_for(h))
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        (None, Some(c)) => Line::from(vec![
            Span::styled("Cycles: ", Style::default().fg(Color::Gray)),
            Span::styled(
                format!("{c}"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        (None, None) => Line::from(vec![
            Span::styled("Health: ", Style::default().fg(Color::Gray)),
            Span::styled("Unavailable", Style::default().fg(Color::DarkGray)),
        ]),
    }
}

fn render_top_row(f: &mut Frame, area: Rect, state: &TuiState) {
    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(50),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
        ])
        .split(area);
    let (cls, title) = match &state.cached_window {
        Some((c, t)) => (c.as_str(), t.as_str()),
        None => ("None", "Idle / Unknown"),
    };
    let border = if state.is_paused {
        Color::Yellow
    } else {
        Color::Blue
    };
    let win = Paragraph::new(vec![
        Line::from(vec![
            Span::styled("Application: ", Style::default().fg(Color::Gray)),
            Span::styled(
                cls,
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Window Title: ", Style::default().fg(Color::Gray)),
            Span::styled(title, Style::default().fg(Color::White)),
        ]),
    ])
    .block(
        Block::default()
            .title(" 🪟 Active Window ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border)),
    )
    .wrap(Wrap { trim: true });
    f.render_widget(win, top[0]);
    render_battery_widget(f, top[1], state);
    render_sensors_widget(f, top[2], state);
}

fn render_battery_widget(f: &mut Frame, area: Rect, state: &TuiState) {
    let lines = match &state.cached_power {
        Some(pow) => {
            let ac = if pow.ac_online {
                "Plugged in (AC)"
            } else {
                "Battery Power"
            };
            let cap_c = if pow.capacity <= 20 {
                Color::Red
            } else if pow.capacity <= 40 {
                Color::Yellow
            } else {
                Color::Green
            };
            vec![
                Line::from(vec![
                    Span::styled("Capacity: ", Style::default().fg(Color::Gray)),
                    Span::styled(
                        format!("{}%", pow.capacity),
                        Style::default().fg(cap_c).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" ("),
                    Span::styled(&pow.status, Style::default().fg(Color::Cyan)),
                    Span::raw(")"),
                ]),
                Line::from(vec![
                    Span::styled("Power Source: ", Style::default().fg(Color::Gray)),
                    Span::styled(ac, Style::default().fg(Color::Magenta)),
                ]),
                health_line(pow.health_pct, pow.cycle_count),
            ]
        }
        None => vec![Line::from(Span::raw("No battery detected"))],
    };
    let block = Block::default()
        .title(" 🔋 Power State ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_sensors_widget(f: &mut Frame, area: Rect, state: &TuiState) {
    let m = &state.cached_metrics;
    let temp = match m.cpu_temp_c {
        Some(t) => {
            let c = if t >= 90.0 {
                Color::Red
            } else if t >= 75.0 {
                Color::Yellow
            } else {
                Color::Green
            };
            let lbl = m.cpu_temp_label.as_deref().unwrap_or("CPU sensor");
            Line::from(vec![
                Span::styled("CPU Temp: ", Style::default().fg(Color::Gray)),
                Span::styled(
                    format!("{t:.1}°C"),
                    Style::default().fg(c).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" ({lbl})"), Style::default().fg(Color::DarkGray)),
            ])
        }
        None => Line::from(vec![
            Span::styled("CPU Temp: ", Style::default().fg(Color::Gray)),
            Span::styled("Unavailable", Style::default().fg(Color::DarkGray)),
        ]),
    };
    let fan = match m.fan_rpm {
        Some(rpm) => {
            let lbl = m.fan_label.as_deref().unwrap_or("fan sensor");
            Line::from(vec![
                Span::styled("Fan Speed: ", Style::default().fg(Color::Gray)),
                Span::styled(
                    format!("{rpm} RPM"),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" ({lbl})"), Style::default().fg(Color::DarkGray)),
            ])
        }
        None => Line::from(vec![
            Span::styled("Fan Speed: ", Style::default().fg(Color::Gray)),
            Span::styled("Unavailable", Style::default().fg(Color::DarkGray)),
        ]),
    };
    let block = Block::default()
        .title(" 🌡️ Sensors ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::LightRed));
    f.render_widget(Paragraph::new(vec![temp, fan]).block(block), area);
}

fn gauge_widget(title: String, border: Color, bar_color: Color, pct: f32) -> Gauge<'static> {
    Gauge::default()
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border)),
        )
        .gauge_style(Style::default().fg(bar_color))
        .ratio((pct / 100.0).clamp(0.0, 1.0) as f64)
}

fn render_gauges(f: &mut Frame, area: Rect, state: &TuiState) {
    let m = &state.cached_metrics;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
        ])
        .split(area);
    let cpu_c = if m.cpu_pct > 75.0 {
        Color::Red
    } else {
        Color::Yellow
    };
    let ram_c = if m.ram_pct > 85.0 {
        Color::Red
    } else {
        Color::Green
    };
    let disk_c = if m.disk_pct > 85.0 {
        Color::Red
    } else {
        Color::Cyan
    };
    let disk_lbl = format!(
        "{:.1}% ({} / {} GB)",
        m.disk_pct, m.disk_used_gb, m.disk_total_gb
    );
    let disk_title = match &m.disk_label {
        Some(vol) => format!(" 💾 Disk Usage: {disk_lbl} | {vol} "),
        None => format!(" 💾 Disk Usage: {disk_lbl} "),
    };
    let ram_title = format!(
        " 🧠 RAM Utilization: {:.1}% ({} / {} MB) ",
        m.ram_pct, m.ram_used_mb, m.ram_total_mb
    );
    f.render_widget(
        gauge_widget(
            format!(" ⚡ CPU Utilization: {:.1}% ", m.cpu_pct),
            Color::Yellow,
            cpu_c,
            m.cpu_pct,
        ),
        rows[0],
    );
    f.render_widget(
        gauge_widget(ram_title, Color::Green, ram_c, m.ram_pct),
        rows[1],
    );
    f.render_widget(
        gauge_widget(disk_title, Color::Cyan, disk_c, m.disk_pct),
        rows[2],
    );
}
