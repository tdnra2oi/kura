<p align="center">
  <img src="assets/kura-icon.svg" alt="Kura" width="72" height="72" />
</p>

<h1 align="center">Kura (蔵)</h1>

<p align="center">
  Single-window tabbed file explorer with a left vertical sidebar for Windows, built with Rust and <a href="https://www.gpui.rs/">GPUI</a>.
</p>

Designed to avoid scattered file explorer windows and organize folders by work context with persistent locations and tabs.

## Features

### Workspaces, Tabs & Sidebar

- Multiple `Workspaces` to organize and switch independent sets of `Bookmarks` and `Tabs` per task (create, inline rename, and delete with last-workspace protection)
- Horizontal tab bar at the top of the main area (directly above the toolbar) with tab switching (preserving per-tab selection and scroll position), close with last-tab protection, explicit new tab, duplicate tab prevention (focusing an already-open folder instead of spawning another tab), shrink-to-fit / horizontal scroll overflow, and an all-tabs dropdown menu
- Left vertical sidebar separated into `Workspaces`, `Bookmarks` (fixed folder shortcuts), `Folders` (lazily loaded folder tree synchronized with the active tab), and shared `Drives` (with automatic arrival/removal detection), with draggable vertical boundaries between upper sections (double-click to reset) and persisted height ratios
- Far-left vertical icon rail to minimize `Workspaces`, `Bookmarks`, `Folders`, and `Drives` individually or collapse the entire sidebar for full-width browsing while keeping the horizontal tab bar accessible
- Toolbar bookmark toggle for the active folder
- Automatic multi-workspace session save and restore across restarts (including sidebar visibility and section height ratios)

### Navigation & File Browsing

- Virtualized 4-column file list (`Type`, `Name`, `Modified`, `Size`) with asynchronous background directory loading, automatic reload on filesystem changes, native Windows file-type and executable icons (cached asynchronously with vector fallback), double-click folder navigation, and opening files in the OS default app
- Back / Forward / Up history, clickable breadcrumbs (with overflow menu for deep paths), direct path input in the address bar (`Ctrl+L` or clicking empty space in the breadcrumb bar, with inline error feedback), incremental filename filtering within the current folder (`Ctrl+F`, `/`, or the toolbar filter button, preserved per tab across tab and workspace switches), quick tab/bookmark switcher (`Ctrl+K` with substring and fuzzy search across `Tabs`, `Bookmarks`, and `Workspaces`), manual refresh, and quick drive switching
- Keyboard-driven file list navigation (`↑` / `↓` with scroll follow, `Enter` to open folders or launch files), history/parent navigation (`Backspace` / `Alt+↑`, `Alt+←` / `Alt+→`), and tab shortcuts (`Ctrl+T`, `Ctrl+W`, `Ctrl+Tab` / `Ctrl+Shift+Tab`)
- Create new folders (`Ctrl+Shift+N` or the toolbar button), rename selected files or folders inline (`F2` or the toolbar button), copy/cut/paste files and folders across tabs or with external Windows apps (`Ctrl+C` / `Ctrl+X` / `Ctrl+V` or the toolbar buttons), and move selected items safely to the Windows Recycle Bin (`Delete` or the toolbar button) with validation and clear error feedback
- Open selected files, folders, or the active directory in external tools (Zed, Windows Terminal / shell fallback, or Windows Explorer) from file list right-click context menus, the toolbar action menu, or keyboard shortcuts (`Alt+Shift+Z`, `Alt+Shift+T`, `Alt+Shift+E`), with non-crashing error banner feedback when an application is unavailable

### Appearance

- Unified vector icons across the icon rail, sidebar, tab bar, toolbar, and file list
- Light and dark themes synced with Windows system appearance
- Embedded Windows application icon for the executable, taskbar, and Alt+Tab switcher

## Roadmap

### Navigation & File Operations

- Resizable and reorderable file list columns

### Desktop Integration

- Single-instance window reuse (routing external folder arguments to the existing window)
- Optional system tray residency on window close

## Windows Build Prerequisites

1. **Rust toolchain** (`rustup` / `cargo` / `rustc`)
2. **Visual Studio Build Tools** (or Visual Studio) with the **"Desktop development with C++"** workload and **Windows 10/11 SDK**

## Build & Run

```powershell
cargo test
cargo run
```

## License

Licensed under the [MIT License](LICENSE). Third-party dependency notices for binary distributions are generated with `cargo-about` using `about.toml` and `about.hbs`.
