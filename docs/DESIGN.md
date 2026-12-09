# Kura 内部設計ドキュメント

## 1. ソフトウェア構成

Kura は Cargo Workspace により **UI 層（`kura` バイナリクレート・GPUI 依存）** と **ロジック・データ層（`kura-core` ライブラリクレート・GPUI 非依存）** に責務を分離している。
クレート境界で `kura-core` から `gpui` / `gpui-kit` や UI 層への依存をコンパイラレベルで禁止することで、ウィンドウを起動せず、また GPUI をビルドせずにコア層の単体テストを実行できる構造にしている。

```mermaid
flowchart LR
    Main["crates/kura/src/main.rs (エントリーポイント)"]

    subgraph UI["UI 層 (crates/kura/src/ui/ · GPUI 依存)"]
        App["ui/app.rs (KuraApp: 状態・ルート描画・ステータスバー)"]
        Sidebar["ui/sidebar.rs (サイドバー・タブ行・ドライブ)"]
        Toolbar["ui/toolbar.rs (ナビゲーション・パンくず・操作)"]
        FileList["ui/file_list.rs (ファイル一覧・uniform_list)"]
        Theme["ui/theme.rs (テーマ色定数・共通ボタン)"]
        App --> Sidebar
        App --> Toolbar
        App --> FileList
        App --> Theme
        Sidebar --> Theme
        Toolbar --> Theme
        FileList --> Theme
    end

    subgraph Core["ロジック・データ層 (crates/kura-core/src/ · GPUI 非依存)"]
        WS["workspace.rs (Workspace: タブ管理・履歴)"]
        Session["session.rs (JSON 保存・復元)"]
        Model["model.rs (Tab / FileEntry / フォルダ読込)"]
        WS --> Session
        WS --> Model
        Session --> Model
    end

    subgraph External["外部リソース"]
        JSON["session.json (%APPDATA%/kura)"]
        FS["ローカルファイルシステム / OS 既定アプリ"]
    end

    Main --> App
    App --> WS
    App --> Session
    App --> Model
    Session --> JSON
    Model --> FS
    FileList --> FS
```

### モジュール責務

#### `kura`（`crates/kura/` · UI 層 / GPUI 依存）

| ファイル | 役割 |
| :--- | :--- |
| `src/main.rs` | `gpui-kit` の初期化（アセット登録・`gpui_kit::init`）と `Root` ラッパー付きメインウィンドウの生成 |
| `src/ui.rs` | `crate::ui` モジュール定義 |
| `src/ui/app.rs` | `KuraApp` の状態管理・セッション永続化連携・ステータスバー描画・ルート `Render` 実装 |
| `src/ui/sidebar.rs` | 左サイドバー（`Pinned` / `Tabs` / `Drives`）とタブ行の描画・入力処理 |
| `src/ui/toolbar.rs` | 履歴ナビゲーション・`Return Home`・パンくず・ピン留め・更新ボタンの描画・入力処理 |
| `src/ui/file_list.rs` | カラムヘッダー・空／エラー表示・`uniform_list` 仮想スクロール一覧の描画およびファイル起動処理 |
| `src/ui/theme.rs` | ダークテーマの色定数および共通ボタンスタイル用ヘルパー関数 |

#### `kura-core`（`crates/kura-core/` · ロジック・データ層 / GPUI 非依存）

| ファイル | 役割 |
| :--- | :--- |
| `src/lib.rs` | `kura-core` ライブラリクレートの公開モジュール定義 |
| `src/workspace.rs` | タブ管理のドメインロジック（重複タブ防止・ピン留め保護・ホーム復帰・履歴操作）と単体テスト |
| `src/session.rs` | セッションの JSON シリアライズ／デシリアライズ、初回起動時・破損時のフォールバック生成 |
| `src/model.rs` | ドメイン型（`TabId`, `Tab`, `FileEntry`）、Windows ドライブ検出、ディレクトリ読込・ソート、パンくず生成、パス比較 |

---

## 2. 設計上の境界と前提

* **依存方向の制限**: `crates/kura-core/`（`kura-core` クレート）は `gpui` / `gpui-kit` に依存せず、`kura` → `kura-core` の単方向依存のみを Cargo Workspace のクレート境界で強制する（GUI なしで高速にテスト可能にするため）。
* **コア不変条件**:
  * 同一パスは既存タブへフォーカス移動し、明示的な `+ Tab` 操作以外で重複タブを作らない。
  * ピン留めタブ（`pinned == true`）および最後の 1 タブは閉じられない。
  * ピン留め時は現在パスを `home_path` として記憶し、別フォルダへ移動後もホームへ戻せる。
* **永続化境界**:
  * タブ構成（`tabs`, `active_index`）は `%APPDATA%\kura\session.json` へ保存し、履歴スタック（`back_stack`, `forward_stack`）は揮発データとして保存しない。
  * セッションファイル欠損・JSON 破損時は存在する標準フォルダを初期ピン留めタブとして安全に起動する。
* **描画パフォーマンス**: ファイル一覧は行高 `30px` 固定の `uniform_list` を用い、可視範囲のみを描画する。

---

## 3. 主要な依存クレートと採用理由 (Dependencies)

※ 正確なバージョン番号はルートの `Cargo.toml` / `Cargo.lock` で管理し、ここでは設計上の役割と採用理由のみを記載する。

| クレート | 使用元 | 役割 | 採用理由 |
| :--- | :--- | :--- | :--- |
| `gpui-kit` | `kura` | GPUI 基盤（ウィンドウ管理・GPU 描画・イベント処理・`uniform_list`）および `gpui-component` UI コンポーネント群 | WebView を使わず Rust ネイティブで軽量・高フレームレートな UI と Windows 日本語 IME 入力・共通コンポーネント基盤を実現するため |
| `open` | `kura` | ファイルの既定アプリ起動 | 選択したファイルを OS の関連付けアプリでそのまま開くため |
| `serde` / `serde_json` | `kura-core` | セッションデータの JSON 変換 | `session.json` の読み書きを型安全かつ簡潔に実装するため |
| `dirs` | `kura-core` | OS 標準フォルダ・設定保存先の取得 | Windows の `%APPDATA%` や標準ユーザーフォルダを安全に取得するため |
| `chrono` | `kura-core` | ファイル更新日時の整形 | `SystemTime` をローカルタイムゾーンの日時表記に変換するため |
