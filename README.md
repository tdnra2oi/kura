# Kura (蔵)

Single-window tabbed file explorer with a left vertical sidebar for Windows, built with Rust and [GPUI](https://www.gpui.rs/).

Designed to avoid scattered file explorer windows and organize folders by work context with persistent locations and tabs.

## Features

### Available

- Left vertical sidebar separated into `Pinned`, `Tabs`, and `Drives` (with close protection and `Home` / `Return Home` for pinned tabs)
- Regular tabs with `Pin`, close (`×`), explicit `+ Tab`, and duplicate tab prevention (focusing an already-open folder instead of spawning another tab)
- Automatic session save and restore across restarts
- Virtualized 4-column file list (`Type`, `Name`, `Modified`, `Size`) with double-click folder navigation and opening files in the OS default app
- Back / Forward / Up history, clickable breadcrumbs, manual refresh, and quick drive switching
- Light and dark themes synced with Windows system appearance

### Planned

#### Workspace & Navigation

- Multiple `Workspaces` to organize and switch independent sets of folders per task (with shared `Drives`)
- Role separation between `Bookmarks` (fixed folder shortcuts toggled from the toolbar) and `Tabs` (state-preserving browsing tabs), replacing pinned tabs and `Home`
- Far-left vertical icon rail to minimize `Workspaces`, `Bookmarks`, `Tabs`, and `Drives` individually or collapse the entire sidebar for full-width browsing
- Direct path input in the address bar (`Ctrl+L`) and quick tab/folder switcher (`Ctrl+K`)
- Keyboard-driven list navigation and tab/history shortcuts

#### File Browsing & Operations

- Resizable and reorderable file list columns
- Incremental filename filtering within the current folder
- Asynchronous directory loading and automatic reload on filesystem changes
- Create folder, rename, copy/move, and safe delete to the Windows Recycle Bin
- Context menu actions to open folders or files in external tools (editor, terminal, or system file explorer)

#### Desktop Integration & Polish

- Single-instance window reuse (routing external folder arguments to the existing window)
- Optional system tray residency on window close
- Toolbar, sidebar, and file-list icons, plus an embedded Windows application icon

## Windows Build Prerequisites

1. **Rust toolchain** (`rustup` / `cargo` / `rustc`)
2. **Visual Studio Build Tools** (or Visual Studio) with the **"Desktop development with C++"** workload and **Windows 10/11 SDK**

## Build & Run

```powershell
cargo test
cargo run
```
