use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::mal::history::AnimeSyncRecord;
use crate::mal::SyncStatus;

fn exp_lines(
    title: &'static str,
    color: Color,
    detail: String,
    note: &'static str,
) -> Vec<Line<'static>> {
    vec![
        Line::from(Span::styled(
            title,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(detail, Style::default().fg(Color::Gray))),
        Line::from(Span::styled(note, Style::default().fg(Color::DarkGray))),
    ]
}

pub(super) fn build_sync_explanation(r: &AnimeSyncRecord) -> Vec<Line<'static>> {
    match &r.status {
        SyncStatus::AheadOnMal { mal_episode } => exp_lines(
            "⏩ MAL Progress is Ahead!",
            Color::Cyan,
            format!(
                "• You watched Ep {}, but MAL has Ep {}.",
                r.episode, mal_episode
            ),
            "• Protected from downgrade. Press 'f' to force overwrite.",
        ),
        SyncStatus::Synced => exp_lines(
            "✔ Synced with MyAnimeList",
            Color::Green,
            format!(
                "Episode {} recorded on your MyAnimeList account.",
                r.episode
            ),
            if r.watch_pct < 80.0 {
                "• Synced via MAL progress (local mpv watch < 80%)."
            } else {
                "• Your progress is fully synchronized."
            },
        ),
        SyncStatus::ThresholdMet => exp_lines(
            "⏳ 80% Threshold Reached",
            Color::Yellow,
            "Episode completed watch threshold.".into(),
            "• Press 's' or 'Enter' to sync to MyAnimeList.",
        ),
        SyncStatus::Watching => exp_lines(
            "▶ Watching in Progress",
            Color::Blue,
            format!("Currently at {:.1}% unique watch coverage.", r.watch_pct),
            "• Watch up to 80% to trigger automatic MAL sync.",
        ),
        SyncStatus::Failed { error } => vec![
            Line::from(Span::styled(
                "✖ Sync Failed",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(error.clone(), Style::default().fg(Color::Red))),
            Line::from(Span::styled(
                "Press 's' to retry manual sync.",
                Style::default().fg(Color::Yellow),
            )),
        ],
        SyncStatus::NonSyncable { reason } => exp_lines(
            "⭐ Non-Syncable Media (Not an Anime Episode)",
            Color::Magenta,
            format!(
                "Category: {}. Bonus feature, special, or non-anime.",
                reason
            ),
            "• SysChronicle tracks locally, but skips MAL sync.",
        ),
    }
}
