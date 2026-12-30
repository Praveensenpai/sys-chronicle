<div align="center">

# sys-chronicle

**A lightweight activity dashboard, screen-time tracker, and anime watch logger for Arch Linux and Hyprland.**

[![Download Latest](https://img.shields.io/badge/Download-Latest_Release-89b4fa?style=for-the-badge&logo=github&logoColor=1e1e2e)](https://github.com/Praveensenpai/sys-chronicle/releases/latest)
[![Quick Start](https://img.shields.io/badge/Quick_Start-Install-a6e3a1?style=for-the-badge&logo=archlinux&logoColor=1e1e2e)](#quick-start)
[![Usage](https://img.shields.io/badge/Usage-Commands-cba6f7?style=for-the-badge&logo=gnubash&logoColor=1e1e2e)](#usage)
[![Report Issue](https://img.shields.io/badge/Support-Issues-f38ba8?style=for-the-badge&logo=github&logoColor=1e1e2e)](https://github.com/Praveensenpai/sys-chronicle/issues)

![Release](https://img.shields.io/github/v/release/Praveensenpai/sys-chronicle?style=flat-square&color=cba6f7)
![Platform](https://img.shields.io/badge/Platform-Arch%20Linux%20%7C%20Hyprland-FCC624?style=flat-square&logo=archlinux&logoColor=black)
![License](https://img.shields.io/badge/License-MIT-89b4fa?style=flat-square)

</div>

---

## <img src="https://api.iconify.design/lucide/monitor.svg?color=%23cba6f7" width="18" height="18" align="absmiddle" /> Showcase

| Live Dashboard | Daily Analytics |
| :---: | :---: |
| <img src="assets/tui_live_dashboard.png" alt="Live dashboard" width="420" /> | <img src="assets/tui_daily_analytics.png" alt="Daily analytics" width="420" /> |

| Anime & MAL Sync | Extra Detection |
| :---: | :---: |
| <img src="assets/tui_anime_mal_sync.png" alt="Anime and MAL sync" width="420" /> | <img src="assets/tui_anime_ai_classifier.png" alt="AI classifier" width="420" /> |

---

## <img src="https://api.iconify.design/lucide/sparkles.svg?color=%23cba6f7" width="18" height="18" align="absmiddle" /> Features

| | Feature | What it does |
| :---: | :--- | :--- |
| <img src="https://api.iconify.design/lucide/activity.svg?color=%2389b4fa" width="16" height="16" /> | **Live System View** | CPU, memory, disk, temps, fan speed, and active apps in ~10 MB RAM. |
| <img src="https://api.iconify.design/lucide/clock.svg?color=%23a6e3a1" width="16" height="16" /> | **Screen-Time Totals** | Tracks active window time per app across the day with zero polling. |
| <img src="https://api.iconify.design/lucide/tv.svg?color=%23cba6f7" width="16" height="16" /> | **MyAnimeList Sync** | Logs watched episodes only after 80% real playback, skipping extras. |
| <img src="https://api.iconify.design/lucide/file-text.svg?color=%23f9e2af" width="16" height="16" /> | **One-Key Report Export** | Press `e` to copy a clean daily summary straight to your clipboard. |

---

## <img src="https://api.iconify.design/lucide/download.svg?color=%2389b4fa" width="18" height="18" align="absmiddle" /> Quick Start

```bash
curl -fsSL https://raw.githubusercontent.com/Praveensenpai/sys-chronicle/main/install.sh | bash
```

Update anytime:

```bash
sys-chronicle update
```

<details>
<summary>Build from source</summary>

```bash
git clone https://github.com/Praveensenpai/sys-chronicle.git
cd sys-chronicle && cargo build --release
cp target/release/sys-chronicle target/release/sys-chronicle-mal ~/.local/bin/
```

</details>

---

## <img src="https://api.iconify.design/lucide/terminal.svg?color=%23a6e3a1" width="18" height="18" align="absmiddle" /> Usage

```bash
sys-chronicle status           # Open the dashboard
sys-chronicle install-service  # Start background tracking
sys-chronicle export | wl-copy # Copy today's summary
sys-chronicle-mal login        # Connect MyAnimeList sync
```

Keys: `Tab` switch views, `/` search, `e` export, `s` sync/sort, `m` map folder to MAL, `p` pause, `q` quit.

---

## License

MIT License · [Praveensenpai](https://github.com/Praveensenpai)
