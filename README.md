<div align="center">

# Sys Chronicle

See which apps you spend time in and how your day breaks down on Linux.

[![Download](https://img.shields.io/badge/Download-89b4fa?style=flat&logo=github&logoColor=1e1e2e)](https://github.com/Praveensenpai/sys-chronicle/releases/latest) [![Get help](https://img.shields.io/badge/Get_help-cba6f7?style=flat&logo=github&logoColor=1e1e2e)](https://github.com/Praveensenpai/sys-chronicle/issues)

</div>

![Sys Chronicle preview](assets/tui_live_dashboard.png)

## Get started

The installer sets up a background service that records window activity. Window titles can contain private information.

```bash
curl -fsSL https://raw.githubusercontent.com/Praveensenpai/sys-chronicle/main/install.sh | bash
```

## Try it out

Run `sys-chronicle` to open the dashboard. Use `sys-chronicle status` to check the tracker. Review any exported history before sharing it.

<details>
<summary>Keyboard shortcuts</summary>

Launch the interactive dashboard anytime with:

```bash
sys-chronicle status
```

| Shortcut | Action | Description |
| :---: | :--- | :--- |
| **`Tab`**| ** Cycle Views**| Cycle across ** Live Dashboard****Daily Analytics****Anime & MAL Sync**|
| **`/`** | ** Fuzzy Search** | Filter running applications in real-time as you type *(Live/Analytics)* |
| **`K`** | ** Kill Application** | Opens red confirmation modal to terminate selected app processes (`SIGTERM`) |
| **`e`** | ** Instant AI Export** | Formats today's activity into Markdown payload and copies to clipboard (`wl-copy`) |
| **`s`** / **`Enter`** | ** Sync Anime / Sort** | On Anime tab: manual sync to MAL. On Live tab: toggle RAM/CPU sort |
| **`f`** | ** Force Sync Anime** | On Anime tab: opens confirmation modal to force overwrite MAL when MAL is ahead |
| **`m`** | ** Map Folder to MAL** | On Anime tab: opens MAL search picker to bind the selected file's folder to a specific MAL entry |
| **`d`** / **`Delete`** | ** Remove History** | On Anime tab: opens confirmation modal to remove the selected entry (or entire show/folder with `a`) from local history |
| **`l`** / **`Enter`** | ** Load More** | On Anime tab: list starts at 50 entries; press `l` (or `Enter` on the `+ Load more` row) to load 50 more |
| **`g`**| ** Group Sessions**| On Anime tab: cycle temporal grouping (**`Day`****`Week`****`Month`****`Flat`**) |
| **`r`** | ** Refresh Anime** | On Anime tab: reloads playback history from disk |
| **`o`** | ** Toggle Sort Order** | Toggle sorting order (**`Descending ↓`**  **`Ascending ↑`**) |
| **`t`**| ** Toggle List Limit**| Cycle application limit count (**`10`****`25`****`All`**) |
| **`p`**| ** Pause / Resume**| Freeze live sampling with relative timestamp badge (` PAUSED (X ago)`) |
| **`q`** / **`Esc`** | ** Exit TUI** | Return to terminal shell |

</details>

<details>
<summary>Commands</summary>

```bash
# Launch interactive Ratatui TUI dashboard
sys-chronicle status

# Export activity report for today formatted for AI ingestion
sys-chronicle export

# Copy today's report directly to your clipboard (Wayland)
sys-chronicle export | wl-copy

# Export activity report for a specific date
sys-chronicle export --date 2026-08-10

# Run daemon in foreground (default 5s interval)
sys-chronicle daemon --interval 5

# Install & enable systemd user service
sys-chronicle install-service

# Check for or install updates from GitHub Releases (also updates sys-chronicle-mal)
sys-chronicle update --check
sys-chronicle update
sys-chronicle update --force
```

</details>

<details>
<summary>Connect MyAnimeList</summary>

`sys-chronicle-mal` is the official companion binary that scrobbles watched anime to MyAnimeList when reaching the real 80% watch threshold in MPV.

### Accurate 80% Watch Threshold Detection

Unlike naive scrobblers that merely check `time-pos / duration >= 0.8` (which triggers if you scrub to the credits) or count wall-clock seconds (which inflates if you loop a 2-minute scene), `sys-chronicle` uses **Unique Timeline Coverage**:

```text
Playback Timeline:
[00:00 ─── Episode Start ─── 05:00]   Watched (5 mins)
               [08:00 ─────── 18:00]   Watched (10 mins)
                              [20:00 ─── 24:00]   Watched (4 mins)
───────────────────────────────────────────────────────────────────
Total Unique Watched: 19 mins / 24 mins = 79.1% (Pending...)
+ Continuous Watch to 19:13 = 80.0% ──➔  [ SYNCED to MyAnimeList]
```

- Continuously merges disjoint playback intervals `[start..end]`.
- Calculates `unique_watched_seconds / video_duration >= 0.80`.
- Once 80% real coverage is reached, triggers MAL synchronization without spamming.

### Scrobbler Features
- **Official MAL API v2 with PKCE OAuth2**: Secure interactive browser login with zero secret leaking.
- **Dual-Tier AI + Regex Parser**:
  - **Primary**: **DeepSeek** (`http://mochi:4000/v1/chat/completions`, model `v4.1flash`) for zero-quota local/network title extraction and season normalization.
  - **Secondary Fallback**: ** Google Gemini** (`gemini-3.1-flash-lite`) if DeepSeek is disabled or unreachable.
  - **Tertiary Fallback**: Offline deterministic regex parser if neither AI endpoint is available.
- **Dedicated 3rd TUI Tab**: Switch to the ** Anime & MAL Sync**tab (<kbd>Tab</kbd>) to inspect playback progress bars, watch percentages, and sync statuses (`[ WATCHING]`, `[SYNCED]`, `[MAL AHEAD]`, `[LIVE-ACT]`).
- **Ahead-of-MAL Downgrade Guard**: Prevents re-watching earlier episodes from overwriting higher progress already recorded on MyAnimeList.
- **Manual & Force Sync**: Instant sync inside the TUI (<kbd>s</kbd> / <kbd>Enter</kbd>) or via CLI (`sys-chronicle-mal sync <NAME>`), with modal confirmation (<kbd>f</kbd> or `--force`) to override MAL progress when intentional.
- **Folder-Scoped Overrides**: Bind a folder to a MAL entry once and every file inside inherits it  -  renamed files, specials, `Other/` extras. Longest-ancestor-prefix matching, so nested folders can override parents. Press <kbd>m</kbd> in the MediaSync tab to search and bind, or use `sys-chronicle-mal map <path> --id <mal_id>`. Existing history rows are rewritten immediately.
- **Media-Type Aware Matching**: Candidates are filtered by MAL's own `media_type`, so `Specials`/`OVA`/`Movie` entries are rejected for series queries and mismatched seasons are rejected outright instead of silently winning a score.
- **Desktop Notifications**: Sends desktop alerts via `notify-send` when an episode is updated.

### AI Configuration & Commands

You can configure the AI provider via `~/.config/sys-chronicle/mal_config.json`, environment variables, or CLI:

```json
{
  "client_id": "...",
  "deepseek_url": "http://mochi:4000/v1/chat/completions",
  "deepseek_model": "v4.1flash",
  "deepseek_api_key": "dseeker",
  "enable_deepseek": true,
  "gemini_api_key": "AIzaSy...",
  "gemini_model": "gemini-3.1-flash-lite"
}
```

Environment variables:
- `export DEEPSEEK_URL="http://mochi:4000/v1/chat/completions"`
- `export DEEPSEEK_MODEL="v4.1flash"`
- `export DEEPSEEK_API_KEY="dseeker"`
- `export ENABLE_DEEPSEEK="true"`
- `export GEMINI_API_KEY="AIzaSy..."`
- `export GEMINI_MODEL="gemini-3.1-flash-lite"`

CLI commands:
```bash
# 1. Connect your MyAnimeList account (prompts for MAL credentials and optional Gemini fallback key)
sys-chronicle-mal login

# 2. Check connection health, active AI provider, and profile status
sys-chronicle-mal status

# 3. Test anime parsing on any video filename (verifies DeepSeek/Gemini parsing pipeline)
sys-chronicle-mal test "[SubsPlease] Sousou no Frieren - 04 (1080p) [9A1B2C3D].mkv"

# 4. Manually sync an anime title (with optional --force to overwrite MAL)
sys-chronicle-mal sync "Sousou no Frieren"
sys-chronicle-mal sync "Sousou no Frieren" --force

# 5. Bind a folder to a specific MAL entry (manual override)
sys-chronicle-mal map "/home/user/Videos/Anime/Season 03" --id 53410
sys-chronicle-mal map --list                # list every stored folder binding
sys-chronicle-mal map --list --json         # machine-readable
sys-chronicle-mal map "/home/user/Videos/Anime/Season 03" --remove

# 6. Link as an active plugin for sys-chronicle (handled automatically by install.sh)
mkdir -p ~/.config/sys-chronicle/plugins
ln -sf ~/.local/bin/sys-chronicle-mal ~/.config/sys-chronicle/plugins/sys-chronicle-mal
```

</details>

<details>
<summary>Plugins</summary>

`sys-chronicle` features an asynchronous, non-blocking plugin hook engine. Any executable file placed inside `~/.config/sys-chronicle/plugins/` will automatically receive system activity events formatted as JSON over `stdin`.

</details>

<details>
<summary>Storage and background service</summary>

- **Service Status**: `systemctl --user status sys-chronicle.service`
- **Log Location**: `~/.local/share/sys-chronicle/logs/activity-YYYY-MM-DD.jsonl`

</details>

[License](LICENSE)
