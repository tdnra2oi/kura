# Kura (蔵)

Single-window tabbed file explorer with a left vertical sidebar for Windows, built with Rust and [GPUI](https://www.gpui.rs/).

Designed to avoid scattered Explorer windows and keep important folders always accessible via pinned tabs.

## Features

- Left vertical sidebar separated into `Pinned`, `Tabs`, and `Drives`
- Pinned tabs with close protection and `Home` / `Return Home`
- Regular tabs with `Pin`, close (`×`), and explicit `+ Tab`
- Duplicate tab prevention (focuses an already-open folder instead of spawning another tab)
- Automatic session save and restore across restarts
- Virtualized file list with Type, Name, Modified, and Size columns
- Back / Forward / Up history, clickable breadcrumbs, and double-click to enter folders or open files with the OS default app

## Windows Build Prerequisites

1. **Rust toolchain** (`rustup` / `cargo` / `rustc`)
2. **Visual Studio Build Tools** (or Visual Studio) with the **"Desktop development with C++"** workload and **Windows 10/11 SDK**

## Build & Run

```powershell
cargo test
cargo run
```
