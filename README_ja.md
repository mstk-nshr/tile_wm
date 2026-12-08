# 🪟 tile_wm

<img src="sample_taskbar.png" alt="tile_wm taskbar screenshot" width="700"/>

**tile_wm** は、Windows 11 向けのカスタムトップタスクバーアプリケーションです。  
仮想デスクトップの直感的な切り替えと、ウィンドウの自動タイリングをシンプルな UI で提供します。

[Tauri v2](https://v2.tauri.app/)（Rust + Web フロントエンド）で構築されており、軽量で高性能です。

---

## 目次

- [主な機能](#主な機能)
  - [🖥️ 仮想デスクトップ管理](#️-仮想デスクトップ管理)
  - [📐 ウィンドウタイリング](#-ウィンドウタイリング)
  - [🔄 レイアウトサイクル / カスタマイズ](#-レイアウトサイクル--カスタマイズ)
  - [📌 フロートモード](#-フロートモード)
  - [🎯 ウィンドウのドラッグ＆ドロップ（仮想デスクトップ間移動）](#-ウィンドウのドラッグドロップ仮想デスクトップ間移動)
  - [⌨️ ホットキー](#️-ホットキー)
  - [📋 ポップアップメニュー](#-ポップアップメニュー)
  - [⚙️ 設定ファイル](#️-設定ファイル)
- [必要要件](#必要要件)
- [ビルドと実行](#ビルドと実行)
  - [開発モード](#開発モード)
  - [プロダクションビルド](#プロダクションビルド)
- [設定](#設定)
  - [設定項目一覧](#設定項目一覧)
  - [設定例](#設定例)
- [プロジェクト構成](#プロジェクト構成)
- [使用技術](#使用技術)
- [ライセンス](#ライセンス)

---

## 主な機能

### 🖥️ 仮想デスクトップ管理

- タスクバー上のボタンで仮想デスクトップをワンクリック切り替え
- Windows 標準の `Ctrl+Win+←/→` による切り替えにもリアルタイムで追従
- レジストリ（`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops`）を監視し、現在のデスクトップ番号を正確に取得
- 各デスクトップごとに独立したタイリングモードを保持

### 📐 ウィンドウタイリング

アクティブな仮想デスクトップ上のウィンドウを、選択したレイアウトに自動整列します。

タスクバーには **Float** ボタン（<img src="public/icons/float.png" width="20" alt="float"/> タイリングなし・自由配置）と、**カスタマイズ可能なタイリングボタン** が配置されています（デフォルトは3個: `lr_left`, `lr_split_r_main_l`, `grid4_tl`）。`config.toml` の `tile_layouts` 配列の要素数を増減することで、タスクバーに表示するタイルボタンの数を自由に調整できます（例: 2個・4個・5個、空配列 `[]` で Float ボタンのみ、`""` を指定した場合はデフォルト候補で自動補完）。

各タイリングボタンを **右クリック** すると、**16種類のレイアウト候補** が 4×4 グリッドのポップアップで表示されます。候補を選択すると、ボタンの「Yes(変更)」か「No(追加)」かを問い合わせるダイアログボックスが表示されます。「変更」を選択した場合、ボタンのアイコン変更と押下時のタイルレイアウトが即座に変更され、「追加」時はタイルバー末尾に追加されます。変更／追加後のタイルボタン設定は `config.toml` の `tile_layouts` に自動保存されます。

マウスホイールボタンでタイルレイアウトボタンをクリックすると、当該ボタンを削除します。

| アイコン | レイアウト ID | レイアウト（メインウィンドウ位置） |
|----------|---------------|----------------------------------|
| <img src="public/icons/layout_tb_top.png" width="24" alt="tb_top"/> | `tb_top` | 上下2分割（上が main-window） |
| <img src="public/icons/layout_tb_bottom.png" width="24" alt="tb_bottom"/> | `tb_bottom` | 上下2分割（下が main-window） |
| <img src="public/icons/layout_lr_left.png" width="24" alt="lr_left"/> | `lr_left` | 左右2分割（左が main-window） |
| <img src="public/icons/layout_lr_right.png" width="24" alt="lr_right"/> | `lr_right` | 左右2分割（右が main-window） |
| <img src="public/icons/layout_lr_split_l_main_r.png" width="24" alt="lr_split_l_main_r"/> | `lr_split_l_main_r` | 左右2分割し、左を上下2分割（右が main-window） |
| <img src="public/icons/layout_lr_split_r_main_l.png" width="24" alt="lr_split_r_main_l"/> | `lr_split_r_main_l` | 左右2分割し、右を上下2分割（左が main-window） |
| <img src="public/icons/layout_tb_split_t_main_b.png" width="24" alt="tb_split_t_main_b"/> | `tb_split_t_main_b` | 上下2分割し、上を左右2分割（下が main-window） |
| <img src="public/icons/layout_tb_split_b_main_t.png" width="24" alt="tb_split_b_main_t"/> | `tb_split_b_main_t` | 上下2分割し、下を左右2分割（上が main-window） |
| <img src="public/icons/layout_grid4_tl.png" width="24" alt="grid4_tl"/> | `grid4_tl` | 4分割（左上が main-window） |
| <img src="public/icons/layout_grid4_tr.png" width="24" alt="grid4_tr"/> | `grid4_tr` | 4分割（右上が main-window） |
| <img src="public/icons/layout_col3_split_r.png" width="24" alt="col3_split_r"/> | `col3_split_r` | 縦方向に3分割し、右端を上下2分割（中央が main-window） |
| <img src="public/icons/layout_col3_split_c.png" width="24" alt="col3_split_c"/> | `col3_split_c` | 縦方向に3分割し、中央を上下2分割（中央上が main-window） |
| <img src="public/icons/layout_col3_split_l.png" width="24" alt="col3_split_l"/> | `col3_split_l` | 縦方向に3分割し、左端を上下2分割（中央が main-window） |
| <img src="public/icons/layout_col3_split_cr.png" width="24" alt="col3_split_cr"/> | `col3_split_cr` | 縦方向に3分割し、中央および右端を上下2分割（中央上が main-window） |
| <img src="public/icons/layout_col3_split_cl.png" width="24" alt="col3_split_cl"/> | `col3_split_cl` | 縦方向に3分割し、中央および左端を上下2分割（中央上が main-window） |
| <img src="public/icons/layout_col3_split_lr.png" width="24" alt="col3_split_lr"/> | `col3_split_lr` | 縦方向に3分割し、左端および右端を上下2分割（中央が main-window） |

- メインウィンドウを基準に、サブウィンドウが自動配置されます（縦3分割系では `split_ratio_x` が中央列の幅となり、左右列が残りを均等分割します）
- ウィンドウの増減を自動検出し、タイリングを再適用（デバウンス処理付き）
- タイリング対象から除外するウィンドウタイトル・プロセス名を設定可能

### 🔄 レイアウトサイクル / カスタマイズ

- **サイクル**: 現在アクティブなタイリングボタンをもう一度クリックすると、各スロットに割り当てられるウィンドウがローテーションし、メイン領域に表示されるウィンドウが切り替わります
- **ボタンのカスタマイズ**: 各タイリングボタンを右クリックすると、16候補のピッカーからレイアウトを変更できます。現在アクティブなボタンを変更した場合は、現在のデスクトップにも即座に新しいレイアウトが適用されます。また、`config.toml` の `tile_layouts` の要素数を増減することでボタン数自体も調整できます

### 🎯 ウィンドウのドラッグ＆ドロップ（仮想デスクトップ間移動）

- タスクバー上のアプリアイコンを別のデスクトップボタンにドラッグ＆ドロップすると、そのウィンドウを移動先の仮想デスクトップに移動できます
- 移動先のデスクトップに自動で切り替わり、移動したウィンドウにフォーカスが当たります

### 🚀 アプリ起動バー（apps-bar）

- デスクトップアイコンバーのアプリアイコンを apps-bar 領域にドラッグ＆ドロップすると、そのアプリの起動ボタンが追加されます（`config.toml` の `[[apps]]` に保存。重複は無視されます）
- 実行ファイルのパスと、その格納フォルダを作業ディレクトリ（`work_dir`）として登録します。引数は引き継がれません（必要なら `config.toml` を編集してください）
- 起動ボタンをマウスホイールボタンでクリックすると、apps-bar から削除されます
- **フォルダ**: apps-bar 上のアイコンを別のアイコンにドラッグ＆ドロップすると、それらを統合したフォルダが作成されます。フォルダアイコンにドロップすると、そのアプリがフォルダに追加されます
  - フォルダアイコンは Android のホーム画面のように、中のアプリアイコンを最大4つ（2×2）組み合わせて表示します
  - フォルダアイコンにマウスポインタをホバーすると、フォルダ内の全アイコンがポップアップ表示されます。アイコンをクリックするとアプリを起動し、ホイールボタンでクリックするとフォルダから削除します
  - フォルダ内のアプリが1つになると通常の起動ボタンに戻り、空になったフォルダは削除されます
  - フォルダは `config.toml` の `[[apps]]` に、入れ子の `[[apps.children]]` として保存されます

### ⌨️ ホットキー

低レベルキーボードフック（`WH_KEYBOARD_LL`）を使用し、以下のホットキーをアプリ横断で提供します：

| ホットキー | 機能 |
|-----------|------|
| `Ctrl + Alt + Win + F12` | フォアグラウンドウィンドウを右隣のデスクトップに移動 |
| `Ctrl + Alt + Win + F11` | フォアグラウンドウィンドウを左隣のデスクトップに移動 |
| `Ctrl + Alt + Win + F` | アクティブウィンドウを空きスペースにフィット |
| `Win + ←` | ウィンドウを左半分 / 左上 / 左下にスナップ |
| `Win + →` | ウィンドウを右半分 / 右上 / 右下にスナップ |
| `Win + ↑` | ウィンドウを上側（左上/右上）にスナップ、または作業領域へ最大化 |
| `Win + ↓` | ウィンドウを下側（左下/右下）にスナップ、元のサイズへ復元、または最小化 |

- **仮想デスクトップ間移動（`Ctrl+Alt+Win+F11/F12`）**: 移動先のデスクトップに自動で切り替わり、移動したウィンドウにフォーカスが戻ります。
- **空きスペースフィット（`Ctrl+Alt+Win+F`）**: 画面上の可視ウィンドウと設定されたスペーシング（マージン）を元に空き領域を計算し、アクティブウィンドウを自動配置・リサイズします。
- **ウィンドウのスナップ（`Win + 矢印キー`）**: 設定ファイル（`top_spacing`, `inner_spacing`, `split_ratio_x`, `flip_main` 等）のマージンや比率を考慮した独自のグリッドスナップを実行します。

### 📋 ポップアップメニュー

タスクバー左端のメニューボタン（⋮）をクリックすると表示されるコンテキストメニュー：

- **🚀 Add App Button** — 現在のデスクトップに表示されている全アプリの起動ボタンをアプリバーに追加します
- **📦 Register Window-Group** — 現在のデスクトップに表示されているウィンドウ（高さ 300px 超・非最小化）の実行ファイルパス、位置・サイズ、作業ディレクトリ、起動引数を、グループ名とショートカットキー（`0-9`, `A-Z`）付きで `config.toml` に保存
- **登録済み window-group 一覧** — 保存されているグループ名とショートカットキーを表示。クリックまたはメニュー表示中にショートカットキーを押すと、保存された全アプリを起動し記憶した位置・サイズに再配置（右クリックで確認ダイアログ後に削除可能）
- **📝 Edit config.toml** — 設定ファイルを規定のエディタで開く
- **❓ Help** — バージョン情報と簡単な使い方を表示
- **🔄 Reload** — アプリを再読み込み
- **Exit** — アプリケーションを終了

メニューは `Escape` キー、またはフォーカス喪失時に自動で閉じます。

### フローティングウィンドウ

- タスクバーの背景部分（**メニューボタン（⋮）**の左側など）をドラッグすることで、タスクバー自体をデスクトップ上の任意の位置に移動可能
- フロート位置は設定ファイルに自動保存され、次回起動時に復元されます

### ⚙️ 設定ファイル

- `%LOCALAPPDATA%\tile_wm\config.toml` に自動生成
- 外観（色・サイズ）、タイリングパラメータ、スペーシングなどを TOML 形式で設定可能
- 設定変更はメニューから直接ファイルを編集するか、アプリの設定 UI から即時反映

---

## 必要要件

| 項目 | バージョン / 要件 |
|------|------------------|
| **OS** | Windows 11 |
| **Rust** | 2021 Edition 以降（[rustup](https://rustup.rs/) でインストール） |
| **Node.js** | 18 以降（[Node.js](https://nodejs.org/)） |
| **npm** | 9 以降 |

---

## ビルドと実行
### 開発モード

```bash
# リポジトリをクローン
git clone https://github.com/yourusername/tile_wm.git
cd tile_wm

# フロントエンド依存関係をインストール
npm install

# 開発サーバー起動（ホットリロード付き Tauri デスクトップアプリ）
npm run tauri dev
```

### プロダクションビルド

```bash
# フロントエンドをビルドし、Rust バイナリをコンパイル
npm run tauri build
```

実行ファイルは `src-tauri/target/release/tile_wm.exe` に生成されます。

> **注意**: 初回ビルド時は Tauri のシステム依存関係のインストールが必要な場合があります。詳細は [Tauri v2 公式ドキュメント](https://v2.tauri.app/start/prerequisites/) を参照してください。

---

## 設定

設定ファイルは初回起動時に `%LOCALAPPDATA%\tile_wm\config.toml` に自動生成されます。
メニューの **📝 Edit config.toml** からも直接開くことができます。

### 設定項目一覧

| キー | 型 | デフォルト | 説明 |
|------|-----|-----------|------|
| `bar_height` | 整数 | `40` | タスクバーの高さ（ピクセル） |
| `split_ratio_x` | 整数 | `50` | 水平方向の分割比率（%） |
| `split_ratio_y` | 整数 | `50` | 垂直方向の分割比率（%） |
| `exclude_titles` | 文字列配列 | `[]` | タイリングから除外するウィンドウタイトルの部分一致リスト |
| `exclude_processes` | 文字列配列 | `["tile_wm.exe"]` | タイリングから除外するプロセス名リスト |
| `window_x` | 整数 | `12` | タスクバーウィンドウの X 座標（フロート位置） |
| `window_y` | 整数 | `7` | タスクバーウィンドウの Y 座標（フロート位置） |
| `window_bg_rgba` | 整数配列 | `[32, 32, 32, 255]` | タスクバー背景色 (RGBA) |
| `button_fg_rgb` | 整数配列 | `[136, 136, 136]` | ボタンの文字色 (RGB) |
| `button_bg_rgb` | 整数配列 | `[32, 32, 32]` | ボタンの背景色 (RGB) |
| `button_highlight_fg_rgb` | 整数配列 | `[255, 255, 255]` | ボタンホバー時の文字色 (RGB) |
| `button_highlight_bg_rgb` | 整数配列 | `[53, 155, 234]` | ボタンホバー時の背景色 (RGB) |
| `flip_main` | 真理値 | `false` | `Win + 矢印キー` スナップ時の左右の向きを反転 |
| `window_shadow` | 真理値 | `false` | tile_wm 自身のウィンドウ外側に OS の影を描画する |
| `tile_layouts` | 文字列配列 | `["lr_left", "lr_split_r_main_l", "grid4_tl"]` | タスクバーに表示するタイリングボタンのレイアウト ID リスト。配列の要素数がそのまま表示ボタン数になります（一覧は上記テーブル参照、`[]` で Float のみ） |
| `min_window_height` | 整数 | `220` | タイリング時の最小ウィンドウ高さ（ピクセル） |
| `top_spacing` | 整数 | `55` | 画面上部の余白（タスクバー分） |
| `bottom_spacing` | 整数 | `10` | 画面下部の余白 |
| `left_spacing` | 整数 | `10` | 画面左端の余白 |
| `right_spacing` | 整数 | `10` | 画面右端の余白 |
| `inner_spacing` | 整数 | `10` | ウィンドウ間の間隔（ピクセル） |
| `apps` | オブジェクト配列 | `[]` | タスクバーに表示するアプリ起動ボタンのリスト（`path`, `args`, `work_dir`）。`children` に同形式のリストを持つ項目はフォルダになります |
| `window_groups` | オブジェクト配列 | `[]` | メニューから呼び出せるウィンドウグループ定義（`name`, `shortcut`, `windows`）。各 `windows` 要素は `path`, `args`, `work_dir`, `x`, `y`, `width`, `height` を保持します |

> **補足**: 設定ファイル内のキー名はスネークケース（`snake_case`）で記述してください。

### 設定例

```toml
bar_height = 40
split_ratio_x = 55
split_ratio_y = 50
exclude_titles = ["のプロパティ", "文字コード表"]
exclude_processes = ["AutoHotkeyUX.exe"]
window_x = 100
window_y = 0
window_bg_rgba = [32, 32, 32, 255]
button_fg_rgb = [136, 136, 136]
button_bg_rgb = [32, 32, 32]
button_highlight_fg_rgb = [255, 255, 255]
button_highlight_bg_rgb = [59, 130, 246]
flip_main = false
tile_layouts = ["lr_left", "lr_split_r_main_l", "grid4_tl"]
min_window_height = 220
top_spacing = 40
bottom_spacing = 10
left_spacing = 10
right_spacing = 10
inner_spacing = 10

[[apps]]
path = "C:\\Windows\\System32\\cmd.exe"
args = []

[[apps]]
path = "notepad.exe"
args = []
```

---

## プロジェクト構成

```
tile_wm/
├── index.html                  # メインウィンドウ（タスクバー）の HTML
├── menu.html                   # ポップアップメニューの HTML
├── layout_picker.html          # 右クリック レイアウト選択ポップアップの HTML
├── package.json                # フロントエンド依存関係
├── vite.config.ts              # Vite ビルド設定
├── specification.md            # 設計仕様書
├── sample_taskbar.png          # スクリーンショット
├── public/
│   └── icons/                  # タイリングモードアイコン
│       ├── float.png
│       └── layout_*.png        # 16種類のレイアウトアイコン
├── src/                        # フロントエンド（JavaScript / CSS）
│   ├── main.js                 # メインウィンドウのロジック
│   ├── layouts.js              # 16種類のレイアウト定義・メタデータ
│   ├── layout_picker.js        # 右クリック レイアウト選択ポップアップのロジック
│   ├── layout_picker.css       # 右クリック レイアウト選択ポップアップのスタイル
│   ├── menu.js                 # ポップアップメニューのロジック
│   ├── styles.css              # タスクバーのスタイル
│   └── menu.css                # メニューのスタイル
└── src-tauri/                  # Rust バックエンド
    ├── Cargo.toml              # Rust 依存関係
    ├── tauri.conf.json         # Tauri 設定
    ├── icons/                  # アプリアイコン
    └── src/
        ├── main.rs             # エントリポイント
        ├── lib.rs              # アプリ初期化・モジュール管理
        ├── config.rs           # 設定ファイルの読み書き
        ├── app_bar.rs          # Windows AppBar 登録・ウィンドウ配置
        ├── desktop.rs          # 仮想デスクトップ管理（レジストリ / COM / winvd）
        ├── tiling.rs           # タイリングレイアウト計算エンジン（16レイアウト）
        ├── commands.rs         # Tauri IPC コマンド（フロントエンド↔バックエンド）
        ├── layout_picker.rs    # 右クリック レイアウト選択ポップアップウィンドウ
        ├── folder_popup.rs     # apps-bar フォルダのホバーポップアップウィンドウ
        ├── hotkey.rs           # グローバルホットキー（WH_KEYBOARD_LL）
        └── win_event.rs        # ウィンドウ増減検出・自動タイリング
```

---

## 使用技術

| カテゴリ | 技術 |
|---------|------|
| **フロントエンド** | [Vite](https://vitejs.dev/) + Vanilla JS + CSS |
| **デスクトップフレームワーク** | [Tauri v2](https://v2.tauri.app/) |
| **バックエンド** | [Rust](https://www.rust-lang.org/) 2021 Edition |
| **Windows API** | [windows-rs](https://github.com/microsoft/windows-rs) 0.58 |
| **シリアライゼーション** | [serde](https://serde.rs/) / [toml](https://github.com/toml-rs/toml) |
| **仮想デスクトップ API** | [winvd](https://crates.io/crates/winvd) 0.0.49 |
| **ロギング** | [log](https://crates.io/crates/log) |

---

## ライセンス

[MIT](./LICENSE)

---

> **tile_wm** — Windows 11 のデスクトップ管理を、より快適に。