# Kura 内部設計ドキュメント

## 1. ソフトウェア構成

Kura は Cargo Workspace により **UI 層（`kura` バイナリクレート・GPUI 依存）** と **ロジック・データ層（`kura-core` ライブラリクレート・GPUI 非依存）** に責務を分離している。
クレート境界で `kura-core` から `gpui` / `gpui-kit` や UI 層への依存をコンパイラレベルで禁止することで、ウィンドウを起動せず、また GPUI をビルドせずにコア層の単体テストを実行できる構造にしている。

### 概念アーキテクチャ

UI ビュー群・`KuraApp`（アプリ調整層）・`kura-core`（コア層）・外部境界の静的レイヤー構成と依存／データの方向を以下に示す。

```mermaid
flowchart TB
    subgraph UIApp["UI・アプリ層 (kura · GPUI 依存)"]
        Views["UI ビュー群 (icon_rail / sidebar / workspaces / folder_tree / tab_bar / toolbar / filter_bar / quick_switcher / file_list)"]
        UIShared["UI 共通基盤 (icons.rs / theme.rs)"]
        App["アプリ調整層 (KuraApp: 状態所有・コマンド集約・イベント購読・ルート描画)"]

        Views -->|"操作コマンド / イベント"| App
        App -.->|"状態参照・描画委譲"| Views
        Views -->|"アイコン・配色・共通ボタン"| UIShared
    end

    subgraph Core["コア層 (kura-core · GPUI 非依存)"]
        Domain["ドメイン状態 (workspace / sidebar / folder_tree / model)"]
        PureUtil["純粋ユーティリティ (path / format / filter / quick_switcher)"]
        Session["セッション永続化 (session)"]
        FsAccess["FS アクセス (fs)"]
    end

    Logging["ログ基盤 (logging.rs · tracing)"]

    subgraph External["外部境界"]
        FS["ローカルファイルシステム"]
        OSApp["OS 既定アプリ (open)"]
        JSON["session.json (%APPDATA%/kura)"]
        Logs["kura.YYYY-MM-DD.log (%LOCALAPPDATA%/kura/logs)"]
    end

    Views -->|"ツリー状態・ドメイン型"| Domain
    Views -->|"パス・表示整形"| PureUtil
    App -->|"状態更新・参照"| Domain
    App -->|"読込・保存"| Session
    App -->|"ディレクトリ読込・ドライブ取得"| FsAccess
    App -->|"ファイル起動"| OSApp
    UIApp -.->|"tracing"| Logging
    Core -.->|"tracing"| Logging
    Session -->|"JSON 読書き"| JSON
    FsAccess -->|"FS 参照"| FS
    Logging -->|"日次ログ出力"| Logs
```

### モジュール構成

各クレートのディレクトリ構成（`crates/kura/src/ui/`・`crates/kura-core/src/`）に対応したモジュール間の依存関係は以下のとおり。`ui/icons.rs`・`ui/theme.rs` は UI 共通基盤として集約している。

```mermaid
flowchart LR
    Main["crates/kura/src/main.rs (エントリーポイント)"]
    Logging["logging.rs (tracing 初期化・日次ログ・パニック記録)"]

    subgraph UI["UI 層 (crates/kura/src/ui/ · GPUI 依存)"]
        App["ui/app.rs (KuraApp: 状態・コマンド集約・イベント購読・非同期読込制御・ルート描画・ステータスバー)"]
        DirLoader["ui/dir_loader.rs (DirectoryLoader: 非同期ディレクトリ読込・世代管理・遅延表示タイマー)"]
        DirWatcher["ui/dir_watcher.rs (DirectoryWatcher: notify 監視・世代管理・デバウンス制御)"]
        DriveWatcher["ui/drive_watcher.rs (DriveWatcher: WM_DEVICECHANGE 監視・デバウンス制御)"]

        subgraph UIViews["UI ビュー群"]
            IconRail["ui/icon_rail.rs (左端アイコンレール・個別／一括開閉)"]
            WorkspacesUI["ui/workspaces.rs (Workspaces セクション・インライン名前変更)"]
            Sidebar["ui/sidebar.rs (サイドバー共通ヘッダー・ブックマーク・Folders・ドライブ)"]
            FolderTreeUI["ui/folder_tree.rs (FolderTreePanel: 仮想スクロール対応フォルダツリー)"]
            TabBar["ui/tab_bar.rs (横タブバー・スクロール追従・全タブ一覧メニュー)"]
            Toolbar["ui/toolbar.rs (ナビゲーション・パンくず・アドレス直接入力・ファイル操作・フィルタ・ブックマーク・更新)"]
            FileOps["ui/file_ops.rs / file_ops/transfer.rs (新規フォルダ・インラインリネーム・コピー／切り取り／貼り付け・ゴミ箱削除・FileOpController)"]
            ExternalAppsUI["ui/external_apps.rs (外部アプリ起動コマンド・コンテキスト／ツールバーメニュー構築)"]
            FilterBar["ui/filter_bar.rs (現在フォルダ内のインラインファイル名絞り込みバー)"]
            QuickSwitcherUI["ui/quick_switcher.rs (Ctrl+K クイック検索パレット)"]
            FileIcons["ui/file_icons.rs (FileIconStore: 非同期 OS アイコン取得・LRU キャッシュ)"]
            FileList["ui/file_list.rs (ファイル一覧・DataTable / FileTableDelegate)"]
            Shortcuts["ui/shortcuts.rs (キーボードショートカット・アクション登録・フォーカス復帰)"]

            Sidebar --> WorkspacesUI
            Sidebar --> FolderTreeUI
            FileList --> FileIcons
        end

        subgraph UIShared["UI 共通基盤"]
            Icons["ui/icons.rs (KuraAssets・共通 SVG アイコンヘルパー)"]
            Theme["ui/theme.rs (ActiveTheme 連携・共通ボタン)"]
        end

        App --> DirLoader
        App --> DirWatcher
        App --> DriveWatcher
        App --> UIViews
        UIViews --> UIShared
    end

    subgraph Core["ロジック・データ層 (crates/kura-core/src/ · GPUI 非依存)"]
        WS["workspace.rs (Workspace / WorkspaceManager: 複数作業・ブックマーク・タブ・履歴)"]
        SidebarCore["sidebar.rs (SidebarSection / SidebarState / SidebarSectionRatios: 開閉・復元・比率配分)"]
        FolderTreeCore["folder_tree.rs (FolderTree: 純粋ツリー状態管理・祖先自動展開・リフレッシュ)"]
        Session["session.rs (JSON 保存・復元・移行)"]
        Model["model.rs (ドメイン型: WorkspaceId / TabId / Tab / FileEntry)"]
        PathCore["path.rs (パス正規化・比較・表示名・パンくず・入力パース)"]
        FsCore["fs.rs / fs/recycle_bin.rs (ディレクトリ／サブディレクトリ読込・検証・フォルダ作成・リネーム・コピー／移動・ゴミ箱削除・ドライブ検出)"]
        ClipboardCore["clipboard.rs (FileClipboard トレイト・Windows CF_HDROP + Preferred DropEffect 連携・テスト用インメモリ実装)"]
        ExternalAppCore["external_app.rs (外部アプリ定義・Windows 実行ファイル探索・引数構築・プロセス起動)"]
        FileIconCore["file_icon.rs / file_icon/win32.rs (アイコンキャッシュキー分類・Windows Shell アイコン BGRA 抽出)"]
        FormatCore["format.rs (サイズ・更新日時の表示整形)"]
        FilterCore["filter.rs (大文字小文字非区別のファイル名絞り込み)"]
        QuickSwitcherCore["quick_switcher.rs (タブ・ブックマーク横断の候補収集・部分一致／Fuzzy 検索)"]

        WS --> Session
        WS --> Model
        WS --> PathCore
        FolderTreeCore --> PathCore
        Session --> SidebarCore
        Session --> PathCore
        FsCore --> Model
    end

    subgraph External["外部リソース"]
        JSON["session.json (%APPDATA%/kura)"]
        Logs["kura.YYYY-MM-DD.log (%LOCALAPPDATA%/kura/logs)"]
        FS["ローカルファイルシステム"]
        OSApp["OS 既定アプリ (open)"]
    end

    Main --> Logging
    Main --> App
    Main --> Icons
    Main --> Shortcuts
    Logging --> Logs
    App --> WS
    App --> SidebarCore
    App --> Session
    App --> Model
    App --> FsCore
    App --> OSApp
    DirLoader --> FsCore
    DirWatcher --> FS
    DriveWatcher --> FS
    FolderTreeUI --> FolderTreeCore
    FolderTreeUI --> FsCore
    FileList --> FormatCore
    FileList --> FilterCore
    FileIcons --> FileIconCore
    QuickSwitcherUI --> QuickSwitcherCore
    Toolbar --> PathCore
    Toolbar --> FsCore
    FileOps --> FsCore
    FileOps --> ClipboardCore
    ExternalAppsUI --> ExternalAppCore
    Sidebar --> PathCore
    Session --> JSON
    FsCore --> FS
```

### モジュール責務

#### `kura`（`crates/kura/` · UI 層 / GPUI 依存）

| ファイル | 役割 |
| :--- | :--- |
| `build.rs` | Windows ビルド時に `assets/kura.ico`（リソース ID `1`）およびバージョン情報（`ProductName` 等）を `kura.exe` へ埋め込むビルドスクリプト |
| `src/main.rs` | ログ初期化の保持・`gpui-kit` の初期化（`KuraAssets` 登録・`gpui_kit::init`・OS 外観同期）と `Root` ラッパー付きメインウィンドウの生成 |
| `src/logging.rs` | `tracing` subscriber 初期化（日次ファイル出力＋デバッグ時コンソール併用）、`WorkerGuard` 管理、`std::panic::set_hook` による未捕捉パニック記録 |
| `src/ui.rs` | `crate::ui` モジュール定義 |
| `src/ui/app.rs` | `KuraApp` の状態管理（`WorkspaceManager`・`TransientInputs`・`FileOpController`・`SidebarState`・`SidebarScrollHandles`・`SidebarResizeState`・`tab_bar_scroll`・`folder_tree`・`DirectoryLoader`・`DirectoryWatcher`・`DriveWatcher`）・OS 外観変更の追従・`TableEvent` / `FolderTreeEvent` 購読とファイル起動・セッション永続化連携・ステータスバー描画・ルート `Render` 実装（横タブバー → ツールバー → フィルタバー → ファイル一覧 → エラーバナー → ステータスバー） |
| `src/ui/dir_loader.rs` | `DirectoryLoader`（GPUI `BackgroundExecutor` 上での非同期ディレクトリ読込・リクエスト世代管理・`Task` ドロップキャンセル・120ms 遅延ローディング表示タイマー） |
| `src/ui/dir_watcher.rs` | `DirectoryWatcher`（`notify` によるアクティブディレクトリ非再帰監視・`async-channel` 通知集約・末尾 200ms / 最大待機 1000ms デバウンス・切替時の即時 `unwatch` とキャンセル） |
| `src/ui/drive_watcher.rs` | `DriveWatcher` および `#[cfg(windows)]` 専用 `drive_watcher/win32.rs`（非表示トップレベルウィンドウによる `WM_DEVICECHANGE` ボリューム着脱監視・`async-channel` 通知集約・末尾 150ms / 最大待機 500ms デバウンス・終了時スレッド回収） |
| `src/ui/icons.rs` | `gpui_kit::assets::Assets` と `icon_assets!`（`Box` / `ClipboardPaste` / `Code` / `FolderPlus` / `FolderTree` / `Pencil` / `Scissors` / `SquareStack` / `SquareTerminal` / `Trash`）を合成する `KuraAssets` およびサイズ付き `Icon` ヘルパー `ui_icon` |
| `src/ui/icon_rail.rs` | ウィンドウ左端の縦アイコンレール（各セクションの個別トグル・一括最小化／復元）の描画・入力処理 |
| `src/ui/workspaces.rs` | `Workspaces` セクションの項目リスト・`+` 新規作成ボタン（切替・削除・行ダブルクリック／編集ボタン）および一時編集状態 `WorkspaceNameEditor`（`gpui-kit` `Input` によるインライン名前変更）の描画・入力処理 |
| `src/ui/sidebar.rs` | 左サイドバー（`Workspaces` / `Bookmarks` / `Folders` / `Drives`）の各セクション表示制御・共通パネルヘッダーバー・最小化ボタン・`SidebarScrollHandles` と独立縦スクロール・`SidebarResizeState` と境界ドラッグによる比例高さ調整（`resize_handle`）およびブックマーク行・共有ドライブチップの描画・入力処理 |
| `src/ui/folder_tree.rs` | `Folders` セクション専用 View `Entity<FolderTreePanel>`（`gpui_kit::base::Tree` + `TreeState` + `ScrollableElement::vertical_scrollbar` による仮想スクロール・展開矢印とフォルダ名クリックの分離・アクティブタブ自動追従） |
| `src/ui/tab_bar.rs` | メイン領域最上部の横タブバー（`gpui_kit::base::{Tabs, Tab}` + `ScrollableMask::vertical_wheel` によるタブ切替・閉じる・`+ Tab`・均等縮小／横スクロール・アクティブタブ自動追従・`▾` 全タブ一覧メニュー）の描画・入力処理 |
| `src/ui/toolbar.rs` | 履歴ナビゲーション・パンくず・`AddressBarEditor` によるアドレスバー直接パス入力（インラインエラー表示含む）・ファイル操作（新規フォルダ／リネーム／コピー／切り取り／貼り付け／削除）・フィルタバー切替・現在フォルダのブックマーク切替・更新ボタンの描画・入力処理（アクティブタブと同一サーフェスで接続） |
| `src/ui/file_ops.rs` | `NewFolderEditor`（ツールバー直下の新規フォルダ作成バー）・`EntryRenameEditor`（ファイル一覧 `Name` セル内のインラインリネーム・エラー表示）、および `file_ops/transfer.rs`（`FileOpController` による非同期コピー／切り取り／貼り付け・ゴミ箱削除と状態管理） |
| `src/ui/external_apps.rs` | 外部アプリ連携（Zed / Terminal / Explorer）の DI 起動・エラーバナー連携・ファイル行／余白コンテキストメニューおよびツールバー操作メニュー構築 |
| `src/ui/filter_bar.rs` | `FileFilterBar`（タブ単位でメモリ保持・復元するインラインファイル名絞り込みバー）の描画・入力イベント処理・クリア／解除操作 |
| `src/ui/quick_switcher.rs` | `QuickSwitcher`（`Ctrl+K` で開閉するモーダル検索パレット・`uniform_list` 仮想スクロール・キーボード操作）の描画・入力イベント処理 |
| `src/ui/file_icons.rs` | `FileIconStore`（可視行オンデマンドの非同期 OS アイコンバッチ取得・`RenderImage` 変換・LRU キャッシュと `App::drop_image` 解放・リフレッシュ時のパス単位無効化） |
| `src/ui/file_list.rs` | `FileTableDelegate` 実装と `gpui-kit` `DataTable`（`TableState`）による 4 列ファイル一覧・OS ファイル種別／実行ファイルアイコン描画・インラインリネームセル・空／エラー表示・行内 `+Tab` アクションの描画 |
| `src/ui/transient_inputs.rs` | `TransientInputs`（排他的な一時インラインエディタ：`WorkspaceName` / `AddressBar` / `NewFolder` / `EntryRename`、および `QuickSwitcher`・`FileFilterBar`）の所有・ライフサイクル・フォーカス復帰調停 |
| `src/ui/shortcuts.rs` | アプリケーション全体のキーボードショートカット定義・キーコンテキスト別バインド登録（`DataTable` / `KuraApp`・`Input` / `Tree` / `PopupMenu` 非競合）およびアクションハンドラ・フォーカス復帰ヘルパー |
| `src/ui/theme.rs` | `ActiveTheme`（`cx.theme()`）と連携する 3 段階サーフェス配色・共通ボタンスタイル用ヘルパー関数 |

#### `kura-core`（`crates/kura-core/` · ロジック・データ層 / GPUI 非依存）

| ファイル | 役割 |
| :--- | :--- |
| `src/lib.rs` | `kura-core` ライブラリクレートの公開モジュール定義 |
| `src/workspace.rs` | 複数 Workspace 管理（`WorkspaceManager`：一意な `WorkspaceId` / `TabId` 採番、作成・名前変更・削除・最後の 1 Workspace 保護、アクティブ切替）および個別 `Workspace` のブックマーク／タブ／履歴管理と単体テスト |
| `src/sidebar.rs` | サイドバー各セクション（`SidebarSection`：`Workspaces` / `Bookmarks` / `Folders` / `Drives`）の表示状態および一括最小化／復元スナップショット管理（`SidebarState`）と単体テスト |
| `src/folder_tree.rs` | フォルダツリー純粋状態管理（`FolderTree` / `FolderNode` / `VisibleFolderNode`：ドライブ一覧ルート構築、遅延読込状態管理、祖先自動展開計画・適用、展開ノードリフレッシュ。FS I/O を直接行わない）と単体テスト |
| `src/session.rs` | 複数 Workspace セッション（`workspaces` / `active_workspace_index` / `sidebar`）の JSON シリアライズ／デシリアライズ、単一 Workspace 形式および旧形式（`pinned` / `home_path` や `sidebar.workspaces`・`sidebar.folders` 欠落）からのマイグレーション、初回起動時・破損時のフォールバック生成 |
| `src/model.rs` | ドメイン型定義（`WorkspaceId`, `TabId`, `Tab`, `FileEntry`） |
| `src/path.rs` | パス正規化・プラットフォーム別比較・表示名抽出・パンくず生成・アドレスバー入力パース（`normalize_path`, `paths_equal`, `display_name_for_path`, `path_breadcrumbs`, `parse_address_input`）と単体テスト |
| `src/fs.rs` | ディレクトリ／サブディレクトリ読込・ソート・移動先ディレクトリ検証・ファイル名検証・新規フォルダ作成・リネーム・コピー／移動（再帰コピー・同一フォルダ複製名生成・別ドライブ間移動フォールバック）・ドライブ検出、および `fs/recycle_bin.rs`（Windows `IFileOperation` によるゴミ箱削除）と単体テスト |
| `src/clipboard.rs` | `FileClipboard` トレイト・Windows OS クリップボード（`CF_HDROP` + `Preferred DropEffect`）実装・`DROPFILES` バイナリ変換ヘルパーおよびテスト用 `InMemoryClipboard` と単体テスト |
| `src/external_app.rs` | 外部アプリ定義（`ExternalApp` / `ExternalAppTarget` / `ExternalAppError`）・Windows 実行ファイル探索（Zed / Windows Terminal・シェルフォールバック）・`explorer.exe /select,` 引数構築およびプロセス起動と単体テスト |
| `src/file_icon.rs` | ファイルアイコンキャッシュキー分類（`IconCacheKey`：拡張子単位・拡張子なし・パス単位）・BGRA ビットマップ表現（`ShellIconBitmap`）および `file_icon/win32.rs`（`SHGetFileInfoW`・COM 初期化・RAII GDI ハンドル解放・レガシーマスク対応）と単体テスト |
| `src/format.rs` | ファイルサイズ・更新日時の表示整形（`format_size`, `format_modified`）と単体テスト |
| `src/filter.rs` | 大文字小文字非区別のファイル名絞り込み（`matches_filename_filter`, `filter_entry_indices`）と単体テスト |
| `src/quick_switcher.rs` | `Tabs`・`Bookmarks`・他 `Workspaces` の候補収集（重複排除含む）と部分一致／Fuzzy 検索・スコアリング（`collect_candidates`, `search_candidates`）と単体テスト |

---

## 2. 設計上の境界と前提

* **依存方向の制限**: `crates/kura-core/`（`kura-core` クレート）は `gpui` / `gpui-kit` に依存せず、`kura` → `kura-core` の単方向依存のみを Cargo Workspace のクレート境界で強制する（GUI なしで高速にテスト可能にするため）。
* **コア不変条件**:
  * `WorkspaceManager` は常に 1 つ以上の `Workspace` を保持し、最後の 1 Workspace は削除できない。`WorkspaceId` と `TabId` は全 Workspace を通じて一意に採番し、Workspace 切替時も非アクティブ Workspace のタブ現在地・履歴スタック・ブックマークを保持する。
  * `Drives` および `Folders` ツリーは全 Workspace 共通のリソースとして扱い、`Drives` クリック時は現在アクティブな Workspace に対して `open_or_focus_path` を、`Folders` 行クリック時はアクティブタブに対して `navigate_active` を実行する。`Folders` セクション最小化中は自動 `reveal` を抑制し、再展開時に現在のアクティブパスへ即座に同期する。
  * 各 Workspace 内で `Bookmarks`（固定フォルダショートカット）と `Tabs`（作業状態を保持するタブ）を独立管理し、ブックマーク削除は開いているタブを閉じない。
  * 同一パスは既存タブへフォーカス移動し、明示的な `+ Tab` 操作以外で重複タブを作らない（ブックマーククリック時も現在タブを上書きせず、既存タブへフォーカスまたは新規タブを作成する）。
  * すべてのタブを通常タブとして統一し、各 Workspace の最後の 1 タブのみ閉じられない。
* **永続化境界**:
  * 複数 Workspace 構成・アクティブ選択・サイドバー表示状態（`workspaces`, `active_workspace_index`, `sidebar`）は `%APPDATA%\kura\session.json` へ保存し、履歴スタック（`back_stack`, `forward_stack`）およびランタイム ID は揮発データとして保存しない。
  * 単一 Workspace 形式（`bookmarks` / `tabs` / `active_index`）および旧形式（`pinned` / `home_path`）の `session.json` を読み込む際は、`Default` Workspace へ安全にマイグレーションしつつ、欠落した `sidebar.workspaces` および `sidebar.folders` は `true` として復元する（`pinned: true` タブの `home_path` または `current_path` を `bookmarks` へ移行し、開いていたタブは通常タブとして復元する）。旧形式に含まれる `sidebar.tabs` および `sidebar.restore_snapshot.tabs` キーはデシリアライズ時に無視し、再保存時には出力しない。
  * セッションファイル欠損・JSON 破損・有効 Workspace 欠落時は存在する標準フォルダを初期ブックマークおよび初期タブ（先頭 1 タブ）として持つ `Default` Workspace を生成して安全に起動する。
* **描画パフォーマンス**: ファイル一覧は `gpui-kit`（`gpui-component`）の仮想スクロール対応 `DataTable`（`TableState<FileTableDelegate>`・`Size::Small` 行高 `30px` 固定）を用い、左サイドバーの `Folders` ツリーは `gpui_kit::base::Tree` + `TreeState`（`uniform_list` 仮想スクロール・行高 `26px` 固定・`ScrollableElement::vertical_scrollbar`）と純粋オンデマンド遅延読み込み（1 階層先読みなし）を組み合わせて可視範囲のみを描画する。
* **ログ基盤と運用方針**:
  * **保存先とローテーション**: `%LOCALAPPDATA%\kura\logs\kura.YYYY-MM-DD.log`（UTC 日付による日次ローテーション、最大 14 ファイル保持、`KURA_LOG_DIR` で上書き可）へ `non_blocking` で出力し、デバッグビルドでは `stderr` 出力も併用する。`WorkerGuard` は `main` 終了まで保持し、ディレクトリ作成や初期化に失敗してもアプリ起動を妨げず安全にフォールバックする。
  * **フィルタとタイムスタンプ**: 既定 `EnvFilter` は `warn,kura=info,kura_core=info`（`RUST_LOG` で上書き可）とし、`tracing-log` ブリッジ経由で GPUI 等依存クレートの `log` 出力も集約する。タイムスタンプはローカル時刻（ミリ秒・タイムゾーンオフセット付き ISO 8601）を使用する。
  * **ログレベル運用**: `ERROR`（起動・セッション保存・既定アプリ起動失敗、および `std::panic::set_hook` による未捕捉パニック＋同期フォールバック書込）、`WARN`（破損 JSON 復旧、フォルダ読込失敗など継続可能な異常）、`INFO`（起動・終了・初回セッション生成）、`DEBUG`（初期化件数・通常操作のパス・読込件数）、`TRACE`（高頻度詳細イベント）を使い分ける。通常のローカルパスは `DEBUG` 側へ寄せ、`render()` などのフレーム描画ホットパス内に高頻度ログを置かない。

---

## 3. 主要な依存クレートと採用理由 (Dependencies)

※ 正確なバージョン番号はルートの `Cargo.toml` / `Cargo.lock` で管理し、ここでは設計上の役割と採用理由のみを記載する。

| クレート | 使用元 | 役割 | 採用理由 |
| :--- | :--- | :--- | :--- |
| `gpui-kit` | `kura` | GPUI 基盤（ウィンドウ管理・GPU 描画・イベント処理）および `gpui-component` UI コンポーネント群（`DataTable`・`ActiveTheme` 等） | WebView を使わず Rust ネイティブで軽量・高フレームレートな UI と Windows 日本語 IME 入力・共通コンポーネント基盤を実現するため |
| `image` | `kura` | ラスター画像バッファ（`RgbaImage` / `Frame`） | Windows Shell から抽出した 32bpp BGRA アイコンデータをエンコード無しで GPUI の `RenderImage` へ変換するため（`gpui-kit` と同一クレートを共有） |
| `notify` | `kura` | ファイルシステム変更監視 | Windows の `ReadDirectoryChangesW` を通じてアクティブディレクトリの外部変更を低負荷に検知し、一覧を自動リロードするため |
| `async-channel` | `kura` | 監視スレッドから GPUI UI タスクへの有界通知チャネル | 容量 1 の bounded チャネルで大量の OS 変更イベントを非ブロッキングに畳み込み、GPUI の非同期タスクへ安全に橋渡しするため |
| `open` | `kura` | ファイルの既定アプリ起動 | 選択したファイルを OS の関連付けアプリでそのまま開くため |
| `serde` / `serde_json` | `kura-core` | セッションデータの JSON 変換 | `session.json` の読み書きを型安全かつ簡潔に実装するため |
| `dirs` | `kura-core` | OS 標準フォルダ・設定保存先の取得 | Windows の `%APPDATA%` や標準ユーザーフォルダを安全に取得するため |
| `jiff` | `kura-core` / `kura` | ファイル更新日時の整形・ログ時刻整形 | `SystemTime` のローカル日時変換、`tracing-subscriber` 用カスタム `FormatTime` タイマー、およびパニック記録のタイムスタンプ整形に利用するため |
| `tracing` | `kura` / `kura-core` | 構造化ログ出力ファサード | コア層を GPUI 非依存に保ったまま統一的にイベントを記録するため |
| `tracing-subscriber` | `kura` | ログフィルタ・フォーマット・`log` ブリッジ | `EnvFilter`（`RUST_LOG`）制御と GPUI 等の `log` 出力集約を行うため |
| `tracing-appender` | `kura` | 日次ローテーション・非同期ファイル出力 | `windows_subsystem = "windows"` のリリース版でも保持世代上限付きで安定してログを永続化するため |
| `windows` | `kura-core`（Windows 専用） | Windows Shell COM API（`IFileOperation`）呼び出し | `FOFX_RECYCLEONDELETE` / `FOF_WANTNUKEWARNING` により、長パス対応かつゴミ箱不可ボリュームでの意図しないサイレント完全削除を防ぎつつ安全にゴミ箱へ削除するため |
| `windows-sys` | `kura-core` / `kura`（Windows 専用） | Win32 API（`GetLogicalDrives`・`WM_DEVICECHANGE` 非表示ウィンドウ監視・`CF_HDROP` クリップボード操作）呼び出し | 切断済みネットワークドライブ存在下でも UI スレッドを固めずに論理ドライブ一覧を取得し、OS のボリューム着脱通知および他アプリとのファイルクリップボード連携を軽量に実現するため |
| `winresource` | `kura`（Windows build-dependency） | Windows アイコンリソース・バージョン情報埋め込み | `kura.exe` に複数サイズの `.ico`（GPUI が参照するリソース ID `1`）と製品メタデータを組み込むため |
