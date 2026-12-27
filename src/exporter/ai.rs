use std::collections::BTreeMap;

use crate::logger::ActivityEvent;

use super::format::{
    clean_window_title, display_app_name, extract_short_time, format_duration, top_app_name,
};
use super::metrics;

struct AppObservation {
    first_timestamp: String,
    last_timestamp: String,
    samples: u64,
}

#[derive(Default)]
struct FocusStats {
    app_totals: BTreeMap<String, u64>,
    app_titles: BTreeMap<String, BTreeMap<String, u64>>,
    brief_focus_totals: BTreeMap<String, (u64, u64)>,
    timeline_blocks: Vec<String>,
    current_app: Option<(String, String, String, u64)>,
}

fn format_timeline_block(class: &str, title: &str, start_ts: &str, dur: u64) -> String {
    let display_t = clean_window_title(title, class);
    if display_t.is_empty() {
        format!("- `[{start_ts}]` **{class}** ({})", format_duration(dur))
    } else {
        format!(
            "- `[{start_ts}]` **{class}**: \"{display_t}\" ({})",
            format_duration(dur)
        )
    }
}

fn collect_focus_stats(events: &[ActivityEvent]) -> FocusStats {
    let mut stats = FocusStats::default();
    for event in events {
        let ActivityEvent::WindowFocus {
            timestamp,
            app_class,
            title,
            duration_secs,
        } = event
        else {
            continue;
        };
        let dur = duration_secs.unwrap_or(0);
        record_app_duration(&mut stats, app_class, title, dur);
        advance_timeline(&mut stats, timestamp, app_class, title, dur);
    }
    if let Some((cls, title, start_ts, dur)) = stats.current_app.take() {
        if dur >= 5 {
            stats
                .timeline_blocks
                .push(format_timeline_block(&cls, &title, &start_ts, dur));
        }
    }
    stats
}

fn record_app_duration(stats: &mut FocusStats, app_class: &str, title: &str, dur: u64) {
    if dur == 0 || app_class.is_empty() {
        return;
    }
    *stats.app_totals.entry(app_class.to_string()).or_insert(0) += dur;
    let clean_t = clean_window_title(title, app_class);
    if !clean_t.is_empty() {
        *stats
            .app_titles
            .entry(app_class.to_string())
            .or_default()
            .entry(clean_t)
            .or_insert(0) += dur;
    }
    if dur < 5 {
        let entry = stats
            .brief_focus_totals
            .entry(app_class.to_string())
            .or_insert((0, 0));
        entry.0 += dur;
        entry.1 += 1;
    }
}

fn advance_timeline(
    stats: &mut FocusStats,
    timestamp: &str,
    app_class: &str,
    title: &str,
    dur: u64,
) {
    let short_time = extract_short_time(timestamp);
    if let Some((curr_class, curr_title, start_ts, curr_dur)) = stats.current_app.as_mut() {
        if curr_class == app_class && curr_title == title {
            *curr_dur += dur;
            return;
        }
        if *curr_dur >= 5 {
            stats.timeline_blocks.push(format_timeline_block(
                curr_class, curr_title, start_ts, *curr_dur,
            ));
        }
    }
    stats.current_app = Some((app_class.to_string(), title.to_string(), short_time, dur));
}

fn append_usage_summary(report: &mut String, stats: FocusStats) -> Vec<String> {
    report.push_str("## 1. Application Usage Summary\n");
    if stats.app_totals.is_empty() {
        report.push_str("No application window switches recorded.\n\n");
    } else {
        let mut sorted_apps: Vec<_> = stats.app_totals.into_iter().collect();
        sorted_apps.sort_by_key(|(_, dur)| std::cmp::Reverse(*dur));
        for (app, total_secs) in sorted_apps {
            report.push_str(&format!(
                "- **{}**: {}\n",
                display_app_name(&app),
                format_duration(total_secs)
            ));
            append_top_titles(report, stats.app_titles.get(&app));
        }
        report.push('\n');
    }
    if !stats.brief_focus_totals.is_empty() {
        append_brief_focus(report, stats.brief_focus_totals);
    }
    stats.timeline_blocks
}

fn append_top_titles(report: &mut String, titles: Option<&BTreeMap<String, u64>>) {
    let Some(titles) = titles else {
        return;
    };
    let mut sorted: Vec<_> = titles.iter().collect();
    sorted.sort_by_key(|(_, dur)| std::cmp::Reverse(**dur));
    for (t_name, t_dur) in sorted.into_iter().take(5) {
        if *t_dur >= 5 {
            report.push_str(&format!(
                "  - *\"{t_name}\"*: {}\n",
                format_duration(*t_dur)
            ));
        }
    }
}

fn append_brief_focus(report: &mut String, totals: BTreeMap<String, (u64, u64)>) {
    report.push_str("### Brief Focus Activity\n");
    report.push_str("> Short focus intervals are retained here instead of being omitted from the main timeline.\n\n");
    let mut sorted: Vec<_> = totals.into_iter().collect();
    sorted.sort_by_key(|(_, (duration, _))| std::cmp::Reverse(*duration));
    for (app, (duration, intervals)) in sorted {
        let suffix = if intervals == 1 { "" } else { "s" };
        report.push_str(&format!(
            "- **{}**: {} across {intervals} interval{suffix}\n",
            display_app_name(&app),
            format_duration(duration),
        ));
    }
    report.push('\n');
}

fn append_timeline_section(report: &mut String, timeline_blocks: &[String]) {
    report.push_str("## 2. Chronological Active Application Timeline\n");
    if timeline_blocks.is_empty() {
        report.push_str("No active window focus blocks.\n\n");
        return;
    }
    for block in timeline_blocks.iter().take(100) {
        report.push_str(block);
        report.push('\n');
    }
    if timeline_blocks.len() > 100 {
        report.push_str(&format!(
            "\n*... plus {} more activity blocks*\n",
            timeline_blocks.len() - 100
        ));
    }
    report.push('\n');
}

fn append_observed_apps(report: &mut String, events: &[ActivityEvent]) {
    let mut observed: BTreeMap<String, AppObservation> = BTreeMap::new();
    for event in events {
        let ActivityEvent::SystemMetrics {
            timestamp,
            top_apps,
            ..
        } = event
        else {
            continue;
        };
        for top_app in top_apps {
            let name = top_app_name(top_app);
            if name.is_empty() {
                continue;
            }
            let obs = observed.entry(name).or_insert_with(|| AppObservation {
                first_timestamp: timestamp.clone(),
                last_timestamp: timestamp.clone(),
                samples: 0,
            });
            obs.last_timestamp = timestamp.clone();
            obs.samples += 1;
        }
    }
    report.push_str("## 3. Observed Running Applications\n");
    report.push_str("> Derived from periodic process samples. This indicates that an application was running among the largest processes; it is not focused-screen time.\n\n");
    let mut filtered: Vec<_> = observed
        .into_iter()
        .filter(|(_, o)| o.samples >= 3)
        .collect();
    filtered.sort_by_key(|(_, o)| std::cmp::Reverse(o.samples));
    if filtered.is_empty() {
        report.push_str("No repeated process observations recorded.\n\n");
        return;
    }
    for (app, obs) in filtered.iter().take(12) {
        report.push_str(&format!(
            "- **{}**: observed in {} samples (`{}`–`{}`)\n",
            display_app_name(app),
            obs.samples,
            extract_short_time(&obs.first_timestamp),
            extract_short_time(&obs.last_timestamp),
        ));
    }
    report.push('\n');
}

fn append_power_section(report: &mut String, events: &[ActivityEvent]) {
    report.push_str("## 4. Power & Charging Events\n");
    let mut count = 0;
    for event in events {
        let ActivityEvent::PowerState {
            timestamp,
            status,
            capacity,
            ac_online,
            health_pct,
            cycle_count,
        } = event
        else {
            continue;
        };
        let ac_str = if *ac_online {
            "AC Plugged"
        } else {
            "Battery Power"
        };
        let extra = match (health_pct, cycle_count) {
            (Some(h), Some(c)) => format!(" [Health: {h:.1}%, Cycles: {c}]"),
            (Some(h), None) => format!(" [Health: {h:.1}%]"),
            (None, Some(c)) => format!(" [Cycles: {c}]"),
            (None, None) => String::new(),
        };
        report.push_str(&format!(
            "- `[{}]` Battery **{capacity}%** | Status: **{status}** ({ac_str}){extra}\n",
            extract_short_time(timestamp)
        ));
        count += 1;
    }
    if count == 0 {
        report.push_str("No battery/power state changes logged.\n");
    }
    report.push('\n');
}

fn append_media_section(report: &mut String, events: &[ActivityEvent]) {
    let mut lines = Vec::new();
    for event in events {
        let ActivityEvent::MediaPlayback {
            timestamp,
            player,
            event_type,
            title,
            position_secs,
            duration_secs,
            ..
        } = event
        else {
            continue;
        };
        let pos = format_duration(*position_secs);
        let dur = duration_secs
            .map(|d| format!(" / {}", format_duration(d)))
            .unwrap_or_default();
        let desc = match event_type.as_str() {
            "start" => format!("Started watching *\"{title}\"* at `{pos}`{dur}"),
            "pause" => format!("Paused *\"{title}\"* at `{pos}`{dur}"),
            "resume" => format!("Resumed *\"{title}\"* at `{pos}`{dur}"),
            "seek_forward" => format!("Fast-forwarded *\"{title}\"* to `{pos}`{dur}"),
            "seek_backward" => format!("Rewound *\"{title}\"* to `{pos}`{dur}"),
            "stop" => format!("Stopped *\"{title}\"* at `{pos}`{dur}"),
            _ => format!("Event `{event_type}` on *\"{title}\"* at `{pos}`{dur}"),
        };
        lines.push(format!(
            "- `[{}]` **{player}**: {desc}",
            extract_short_time(timestamp)
        ));
    }
    if lines.is_empty() {
        return;
    }
    report.push_str("## 6. Media Playback Chronicle\n");
    report.push_str("> Real-time media control events (play, pause, resume, seek, stop) captured from MPV IPC.\n\n");
    for line in lines.iter().take(100) {
        report.push_str(line);
        report.push('\n');
    }
    report.push('\n');
}

pub fn generate_ai_report(events: &[ActivityEvent], title_date: &str) -> String {
    if events.is_empty() {
        return format!(
            "# System Activity Chronicle for {title_date}\n\nNo activity logged for this period."
        );
    }
    let mut report = format!("# System Activity Chronicle for {title_date}\n\n");
    report.push_str("> Automated system log generated by `sys-chronicle` for AI context and behavior analysis.\n\n");
    let stats = collect_focus_stats(events);
    let timeline_blocks = append_usage_summary(&mut report, stats);
    append_timeline_section(&mut report, &timeline_blocks);
    append_observed_apps(&mut report, events);
    append_power_section(&mut report, events);
    report.push_str(&metrics::resource_section(events));
    append_media_section(&mut report, events);
    report
}
