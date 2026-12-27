mod auto_update;
mod exporter;
mod logger;
pub mod mal;
mod monitor;
pub mod plugin;
mod service;
mod tui;
mod updater;

use anyhow::Result;
use chrono::Local;
use clap::{ArgAction, Parser, Subcommand};
use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use sysinfo::System;
use tokio::signal;

use exporter::generate_ai_report;
use logger::LogWriter;
use monitor::{MetricsMonitor, MpvMonitor, PowerMonitor, WindowMonitor};

#[derive(Parser)]
#[command(
    name = "sys-chronicle",
    author = "Praveensenpai",
    version = env!("CARGO_PKG_VERSION"),
    disable_version_flag = true,
    about = "Timestamped system activity logger (apps, power, CPU/RAM) for AI analysis"
)]
struct Cli {
    /// Print version information
    #[arg(short = 'v', long, visible_short_alias = 'V', action = ArgAction::Version)]
    version: (),
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Run background daemon logging window activity, battery state, and system metrics
    Daemon {
        /// System metrics sample interval in seconds
        #[arg(short, long, default_value_t = 5)]
        interval: u64,
    },
    /// Show interactive live Ratatui TUI dashboard of desktop focus, power supply, and resource load
    Status {
        /// Output plain text snapshot instead of launching Ratatui TUI
        #[arg(short, long)]
        plain: bool,
    },
    /// View summary of recorded activity
    Summary {
        /// Specific date (YYYY-MM-DD), default is today
        #[arg(short = 'D', long)]
        date: Option<String>,
        /// Number of recent days to include
        #[arg(short, long, default_value_t = 1)]
        days: usize,
    },
    /// Export activity logs as a structured Markdown prompt for AI analysis
    Export {
        /// Specific date (YYYY-MM-DD), default is today
        #[arg(short = 'D', long)]
        date: Option<String>,
        /// Number of recent days to include
        #[arg(short, long, default_value_t = 1)]
        days: usize,
    },
    /// Generate and enable systemd --user service
    InstallService,
    /// Check for updates from GitHub releases and update sys-chronicle
    Update {
        /// Only check for updates without installing
        #[arg(short, long)]
        check: bool,
        /// Force re-installation even if the local version is up to date
        #[arg(short, long)]
        force: bool,
    },
}

async fn run_daemon(interval: u64) -> Result<()> {
    println!(
        "[sys-chronicle daemon v{} starting]",
        env!("CARGO_PKG_VERSION")
    );
    println!("[+] Logging to: {:?}", LogWriter::get_logs_dir());
    if let Ok(dir) = plugin::PluginDispatcher::ensure_plugins_dir() {
        println!("[+] Plugins directory: {:?}", dir);
    }
    let running = Arc::new(AtomicBool::new(true));
    let mut window_mon = WindowMonitor::new(LogWriter::new()?);
    let mut power_mon = PowerMonitor::new(LogWriter::new()?);
    let mut metrics_mon = MetricsMonitor::new(LogWriter::new()?, interval);
    let mut mpv_mon = MpvMonitor::new(LogWriter::new()?);
    let (r_win, r_pow, r_met, r_mpv) = (
        Arc::clone(&running),
        Arc::clone(&running),
        Arc::clone(&running),
        Arc::clone(&running),
    );
    let h_win = tokio::spawn(async move {
        let _ = window_mon.run(r_win).await;
    });
    let h_pow = tokio::spawn(async move {
        let _ = power_mon.run(r_pow).await;
    });
    let h_met = tokio::spawn(async move {
        let _ = metrics_mon.run(r_met).await;
    });
    let h_mpv = tokio::spawn(async move {
        let _ = mpv_mon.run(r_mpv).await;
    });
    println!("[+] Monitors initialized. Press Ctrl+C to stop.");
    signal::ctrl_c().await?;
    println!("\n[!] Shutdown signal received, terminating daemon...");
    running.store(false, Ordering::SeqCst);
    let _ = tokio::join!(h_win, h_pow, h_met, h_mpv);
    println!("[+] Daemon stopped gracefully.");
    Ok(())
}

fn print_plain_status() {
    println!("=== SysChronicle Status ===");
    match WindowMonitor::get_current_window() {
        Some((cls, title)) => println!("Active Window: {cls} (\"{title}\")"),
        None => println!("Active Window: None / Idle"),
    }
    match PowerMonitor::read_current_state() {
        Some(pow) => {
            let ac_str = if pow.ac_online {
                "Plugged"
            } else {
                "Unplugged"
            };
            let health_str = match (pow.health_pct, pow.cycle_count) {
                (Some(h), Some(c)) => format!(" | Health: {h:.1}% ({c} cycles)"),
                (Some(h), None) => format!(" | Health: {h:.1}%"),
                (None, Some(c)) => format!(" | Cycles: {c}"),
                (None, None) => String::new(),
            };
            println!(
                "Battery: {}% ({}, {}){health_str}",
                pow.capacity, pow.status, ac_str
            );
        }
        None => println!("Battery: Unknown / Desktop"),
    }
    let mut sys = System::new_all();
    let metrics = MetricsMonitor::sample_metrics(&mut sys);
    println!(
        "CPU Load: {:.1}% | RAM: {:.1}% ({} / {} MB)",
        metrics.cpu_pct, metrics.ram_pct, metrics.ram_used_mb, metrics.ram_total_mb
    );
    let volume = metrics
        .disk_label
        .as_deref()
        .map(|v| format!(" | {v}"))
        .unwrap_or_default();
    println!(
        "Disk Usage: {:.1}% ({} / {} GB){volume}",
        metrics.disk_pct, metrics.disk_used_gb, metrics.disk_total_gb
    );
    println!("Top Applications: {}", metrics.top_apps.join(", "));
}

fn print_report(date: Option<String>, days: usize) -> Result<()> {
    let title_date = date
        .clone()
        .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
    let events = match date {
        Some(d) => LogWriter::read_events_for_date(&d)?,
        None => LogWriter::read_recent_events(days)?,
    };
    println!("{}", generate_ai_report(&events, &title_date));
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Commands::Status {
        plain: !std::io::stdout().is_terminal(),
    });
    let skip_check = matches!(command, Commands::Daemon { .. } | Commands::Update { .. });
    let update_rx = if skip_check {
        None
    } else {
        auto_update::spawn_background_check()
    };
    let result = match command {
        Commands::Daemon { interval } => run_daemon(interval).await,
        Commands::Status { plain: true } => {
            print_plain_status();
            Ok(())
        }
        Commands::Status { plain: false } => tui::run_status_tui(),
        Commands::Summary { date, days } | Commands::Export { date, days } => {
            print_report(date, days)
        }
        Commands::InstallService => service::install_user_service(),
        Commands::Update { check, force } => updater::run_update(check, force).await,
    };
    auto_update::report_if_ready(update_rx);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_defaults_to_none_subcommand() {
        let cli = Cli::try_parse_from(["sys-chronicle"]).expect("parse without args");
        assert!(cli.command.is_none());
    }

    #[test]
    fn test_cli_explicit_status_subcommand() {
        let cli = Cli::try_parse_from(["sys-chronicle", "status"]).expect("parse status");
        assert!(matches!(
            cli.command,
            Some(Commands::Status { plain: false })
        ));
    }

    #[test]
    fn test_cli_update_subcommand_flags() {
        let cli = Cli::try_parse_from(["sys-chronicle", "update", "--check", "--force"])
            .expect("parse update");
        assert!(matches!(
            cli.command,
            Some(Commands::Update {
                check: true,
                force: true
            })
        ));
    }
}
