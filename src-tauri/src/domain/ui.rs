use crate::domain::{UiMessage, UrlField, UrlProblem};
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;

/// 背景メディアの種類。ファイル拡張子から判定して保持する。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundKind {
    Image,
    Video,
}

/// テーマ1個分の配色（app.css の CSS変数11個に対応）。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColors {
    pub surface1: String,
    pub surface2: String,
    pub surface3: String,
    pub border: String,
    pub text: String,
    pub text_dim: String,
    pub accent: String,
    /// 成功/肯定的な意味の強調色（例: Renoteバナー）。追加前のカスタムテーマ読み込み用に既定値を持つ。
    #[serde(default = "default_success_color")]
    pub success: String,
    /// 情報的な意味の強調色（例: リプライバナー）。追加前のカスタムテーマ読み込み用に既定値を持つ。
    #[serde(default = "default_info_color")]
    pub info: String,
    /// 危険/エラーの意味の強調色。追加前のカスタムテーマ読み込み用に既定値を持つ。
    #[serde(default = "default_danger_color")]
    pub danger: String,
    /// 警告の意味の強調色。追加前のカスタムテーマ読み込み用に既定値を持つ。
    #[serde(default = "default_warning_color")]
    pub warning: String,
}

fn default_success_color() -> String {
    "#22c55e".into()
}

fn default_info_color() -> String {
    "#3b82f6".into()
}

fn default_danger_color() -> String {
    "#ef4444".into()
}

fn default_warning_color() -> String {
    "#eab308".into()
}

/// ユーザーが作成したカスタムテーマ。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub colors: ThemeColors,
}

/// ユーザーが作成したカスタムシンタックス（コードハイライト）テーマ。
/// 各フィールドは shiki の createCssVariablesTheme() が出力する
/// `--shiki-token-*` 系トークンに1対1で対応する（Issue #118）。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CustomSyntaxTheme {
    pub id: String,
    pub name: String,
    pub background: String,
    pub text: String,
    pub comment: String,
    pub string: String,
    pub keyword: String,
    pub function: String,
    pub constant: String,
    pub parameter: String,
    pub string_expression: String,
    pub punctuation: String,
    pub link: String,
}

/// 表示まわりのグローバル設定。テーマ・新規カラムの既定幅・キーバインド上書き・フォント・背景。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UiPrefs {
    /// "auto" | "light" | "dark" | "preset:<id>"(フロント側定義) | "custom:<CustomTheme.id>"
    pub theme: String,
    /// 新規カラム（グループ）作成時の既定幅（px）
    pub default_column_width: i32,
    /// キーバインドの上書き（action -> chord）。空なら既定を使う。
    /// 中身の解釈はフロント（lib/keymap）に委ねる（Rust からは不透明に永続化）。
    #[serde(default)]
    pub keymap: HashMap<String, String>,
    /// CSS font-family 値をそのまま保持（例 `"Cascadia Code", monospace`）。
    /// 空文字なら既定フォントスタックを使う。
    #[serde(default)]
    pub font_family: String,
    /// 背景メディアの種類。None なら背景メディア未設定。
    #[serde(default)]
    pub background_kind: Option<BackgroundKind>,
    /// 背景メディアのファイルパス（app_data_dir()/backgrounds/ 配下にコピーした絶対パス）。
    /// None なら背景メディア未設定。
    #[serde(default)]
    pub background_path: Option<String>,
    /// 背景に乗せる黒オーバーレイの濃さ（0〜100%）。可読性確保用。
    #[serde(default)]
    pub background_dim: i32,
    /// 背景画像のぼかし量（px, 0〜40）。
    #[serde(default)]
    pub background_blur: i32,
    /// カラム背景の不透明度（60〜100%）。背景画像を透けさせる。
    #[serde(default = "default_column_opacity")]
    pub column_opacity: i32,
    /// 背景画像の配置方法。"cover" | "contain" | "fill" | "tile"（Issue #45）。
    #[serde(default = "default_background_fit_mode")]
    pub background_fit_mode: String,
    /// 背景画像の基準点（background-position）。9点グリッドから選択（Issue #76）。
    /// "top-left" | "top" | "top-right" | "left" | "center" | "right"
    /// | "bottom-left" | "bottom" | "bottom-right"
    #[serde(default = "default_background_position")]
    pub background_position: String,
    /// リアクションピッカーのピン留め絵文字（Issue #19）。Unicode絵文字はそのまま、
    /// カスタム絵文字は ":name:" 形式で保持する。フロント側で編集し、ここへ永続化する。
    #[serde(default = "default_pinned_emojis")]
    pub pinned_emojis: Vec<String>,
    /// リアクションピッカーで最近使った絵文字（Issue #108）。キー形式は pinned_emojis と同じ
    /// （Unicode絵文字はそのまま、カスタム絵文字は ":name@host:" 形式）。先頭が最新。
    #[serde(default)]
    pub recent_emojis: Vec<String>,
    /// モバイル版UI(投稿モーダル+FAB)かPC版UI(常時投稿欄)かの表示切替（Issue #51）。
    /// "auto"(OS判定に従う) | "desktop"(強制PC版) | "mobile"(強制モバイル版)。
    #[serde(default = "default_ui_mode")]
    pub ui_mode: String,
    /// PC版UIでの投稿欄の位置（Issue #548）。"top"(画面上部) | "bottom"(カラム領域の下)。
    /// モバイル版UI(FAB+モーダル)では参照されない。
    #[serde(default = "default_compose_position")]
    pub compose_position: String,
    /// カラムのタブバーの位置（Issue #577）。"top"(カラム上部) | "bottom"(カラム下部)。
    /// 全カラム共通。"bottom" 以外の値はフロント側で "top" として扱う。
    #[serde(default = "default_tab_bar_position")]
    pub tab_bar_position: String,
    /// 既定アカウントの id。空文字なら未設定（アカウント一覧の先頭を使う）。
    #[serde(default)]
    pub default_account_id: String,
    /// Unicode絵文字の表示スタイル。"native" | "twemoji" | "fluentEmoji"（本家 emojiStyle 準拠）。
    #[serde(default = "default_emoji_style")]
    pub emoji_style: String,
    /// 起動時、キャッシュに無い間(閉じていた間)のノートをRESTで遡って埋める件数の上限。
    /// 0 なら無効（従来どおりキャッシュのみ表示）。
    #[serde(default = "default_gap_fill_limit")]
    pub gap_fill_limit: i32,
    /// ユーザーが作成したカスタムテーマの一覧。
    #[serde(default)]
    pub custom_themes: Vec<CustomTheme>,
    /// コードハイライトのテーマ選択。"auto"（OSのlight/darkに追従） |
    /// "shiki:<bundled-theme-id>"（shiki同梱テーマ） | "custom:<CustomSyntaxTheme.id>"。
    /// UI全体の配色（`theme`フィールド）とは独立（Issue #118）。
    #[serde(default = "default_code_highlight_theme")]
    pub code_highlight_theme: String,
    /// ユーザーが作成したカスタムシンタックステーマの一覧。
    #[serde(default)]
    pub custom_syntax_themes: Vec<CustomSyntaxTheme>,
    /// メディア添付ノートのサムネイル高さ上限（px）。ノートを詰めたい人は小さく、
    /// 大きく見たい人は大きくできるようにする。
    #[serde(default = "default_media_thumbnail_height")]
    pub media_thumbnail_height: i32,
    /// ローカルキャッシュに保持するノート件数の上限。超えた分は古い順に削除する
    /// （Issue #6: 無制限に溜まり続けないようにする）。0 なら無制限。
    #[serde(default = "default_note_cache_limit")]
    pub note_cache_limit: i32,
    /// ローカルキャッシュに保持するノートの経過日数上限。created_at がこれより古いノートは
    /// 削除する。0 なら無制限。
    #[serde(default)]
    pub note_cache_max_age_days: i32,
    /// ローカルキャッシュDBのサイズ上限（MB）。超えている間は古い順に削除し続ける。0 なら無制限。
    #[serde(default)]
    pub note_cache_max_size_mb: i32,
    /// Rust側ログ(WS再接続/pingタイムアウト等)をアプリのログディレクトリへファイル永続化するか
    /// （Issue #12: 「謎のタイミングで通知が来る」の調査用）。切替はアプリ再起動後に反映される。
    #[serde(default)]
    pub enable_file_logging: bool,
    /// MFM装飾関数($[shake]/$[spin]/$[rainbow]等)のCSSアニメーションを有効にするか。
    /// このアプリはWebKitGTKのDMABUFレンダラーを無効化している(wlroots環境でのクラッシュ回避、
    /// main.rs参照)。この場合Wayland環境ではWPEのネストされたコンポジタ経由のEGL/GLパスに
    /// フォールバックする（完全なソフトウェアレンダリングではなく引き続きGPUを使う）が、
    /// WebKit自身の小さなWaylandコンポジタで描画した内容をさらに実コンポジタへコピー/同期する
    /// 二重の合成パイプラインになるため、無限ループのCSSアニメーションは毎フレームこの
    /// オーバーヘッドを発生させ続け、画面内に1件でもあるとCPU使用率が跳ね上がる。
    /// OSのprefers-reduced-motionとは別に、アプリ側でも無効化できるようにする（Issue #175）。
    /// 既定はON(従来動作維持)。
    #[serde(default = "default_mfm_animation_enabled")]
    pub mfm_animation_enabled: bool,
    /// MFM検索構文($[search]相当、`<query>\n検索`)をクリックしたときに開く検索URLのテンプレート。
    /// `{query}` をURLエンコード済みクエリで置換する。`{query}` を含まない/空文字なら
    /// 既定のGoogle検索にフォールバックする（Issue #217）。
    #[serde(default = "default_search_engine_url")]
    pub search_engine_url: String,
    /// 投稿本文中のURLにリンクプレビュー(OGP相当)カードを表示するか（Issue #9）。既定はON。
    #[serde(default = "default_url_preview_enabled")]
    pub url_preview_enabled: bool,
    /// カスタムsummalyプロキシのベースURL。空文字なら接続先インスタンスの`/url`を使う（Issue #9）。
    /// 設定すると、プレビュー対象のURLはインスタンスではなくここへ直接送られる。
    #[serde(default)]
    pub summaly_proxy_url: String,
    /// Instance Ticker の表示モード（Issue #103）。
    /// "off" = 表示しない / "remote" = リモートユーザーの投稿にのみ表示(既定) /
    /// "always" = ローカルユーザー（自分と同一インスタンス）の投稿にも表示。
    #[serde(default = "default_instance_ticker")]
    pub instance_ticker: String,
    /// 猫化モード（Issue #42）。"respect" = ユーザーの isCat に従う(既定) /
    /// "cat" = 全ユーザーを猫扱い / "human" = 全ユーザーを人間扱い。
    /// nyaize と アバターの猫耳の両方に影響する。
    #[serde(default = "default_cat_mode")]
    pub cat_mode: String,
    /// アバター画像の角丸（0=直角 〜 100=真円、%）。既定は20（Issue #94）。
    #[serde(default = "default_avatar_radius")]
    pub avatar_radius: i32,
    /// ハプティクス(振動)を有効にするか（モバイル版のみ意味を持つ。Issue #26）。既定はON。
    #[serde(default = "default_haptics_enabled")]
    pub haptics_enabled: bool,
    /// 隠し機能「開発者オプション」タブの解除状態（Issue #326）。
    /// 「Tsumugiについて」タブのバージョン表示を7回タップすると true になり、以後タブを表示し続ける。
    /// 一度trueになったら無効化する手段は用意しない（Androidの開発者向けオプション解除と同様）。
    #[serde(default)]
    pub developer_options_enabled: bool,
    /// ユーザーが書いた任意のCSS。アプリ全体に適用する（Issue #93）。空文字なら何も適用しない。
    /// 環境変数 `TSUMUGI_SAFE_MODE` で起動した場合は保存値を保ったまま適用だけを止める
    /// （`commands::app::is_safe_mode` 参照）。
    #[serde(default)]
    pub custom_css: String,
    /// UI全体の拡大率（%、50〜200）。既定は100（Issue #40, #425）。デスクトップは Webview::set_zoom、
    /// Android はメタビューポートで反映する（iOS は対象外）。値の clamp はフロント（lib/uiScale）が
    /// 適用時に行うため、Rust 側では不透明に永続化する。
    #[serde(default = "default_ui_scale")]
    pub ui_scale: i32,
    /// ノート翻訳（Issue #440）の翻訳先言語コード。サーバーの `notes/translate` の `targetLang` へ
    /// そのまま渡す。空文字や空白のみの値は翻訳時に `ja` として扱う（`commands::note::effective_translate_lang`）。
    #[serde(default = "default_translate_target_lang")]
    pub translate_target_lang: String,
    /// ノート翻訳のエンジン（Issue #603）。`"server"`（Misskey サーバーの翻訳、既定）か `"local"`（端末内の
    /// PLaMo 3 Translate）。未知の値は翻訳時に `"server"` として扱う（`commands::note::effective_translate_engine`）。
    #[serde(default = "default_translate_engine")]
    pub translate_engine: String,
    /// 表示言語(Issue #782)。`"auto"`(OS に合わせる、既定)か言語コード。未知の値は `auto` として扱う。
    #[serde(default = "default_ui_language")]
    pub ui_language: String,
    /// 低帯域幅モード(Issue #591)。オンの間、ノート添付・アバター・カスタム絵文字・URL プレビューを
    /// 自動では取得しない。端末依存のため、設定のエクスポートには含めず、インポートでも現在の値を維持する
    /// (`store/settings_transfer.rs`)。
    #[serde(default)]
    pub low_bandwidth: bool,
}

fn default_column_opacity() -> i32 {
    100
}

fn default_background_fit_mode() -> String {
    "cover".into()
}

fn default_background_position() -> String {
    "center".into()
}

fn default_pinned_emojis() -> Vec<String> {
    ["👍", "❤️", "😆", "🎉", "🤔", "😢", "😮", "🙏"]
        .into_iter()
        .map(String::from)
        .collect()
}

fn default_ui_mode() -> String {
    "auto".into()
}

fn default_compose_position() -> String {
    "top".into()
}

fn default_tab_bar_position() -> String {
    "top".into()
}

fn default_emoji_style() -> String {
    "twemoji".into()
}

fn default_gap_fill_limit() -> i32 {
    200
}

fn default_media_thumbnail_height() -> i32 {
    200
}

fn default_note_cache_limit() -> i32 {
    10000
}

fn default_code_highlight_theme() -> String {
    "auto".into()
}

fn default_mfm_animation_enabled() -> bool {
    true
}

fn default_search_engine_url() -> String {
    "https://www.google.com/search?q={query}".into()
}

/// 外部サービスのURL(検索エンジン、URLプレビューの取得先)の最大長(文字数)。
pub const MAX_EXTERNAL_URL_LEN: usize = 2048;

/// 検索エンジンURLの、クエリを差し込む位置を表すプレースホルダ。
const QUERY_PLACEHOLDER: &str = "{query}";

fn invalid_url(problem: UrlProblem) -> Error {
    UiMessage::ExternalUrl {
        field: None,
        problem,
    }
    .into()
}

/// `http` / `https` で、ホストがあり、認証情報を含まないURLだけ通す(Issue #549)。
fn parse_http_url(raw: &str) -> Result<url::Url> {
    if raw.chars().count() > MAX_EXTERNAL_URL_LEN {
        return Err(invalid_url(UrlProblem::TooLong));
    }
    // `url::Url::parse` は前後の空白や途中のタブ・改行を黙って取り除くので、検証した形と実際に
    // 使う(保存・OSに渡す)文字列が食い違う。前後の空白と制御文字を含む値は拒否する。
    if raw != raw.trim() || raw.chars().any(char::is_control) {
        return Err(invalid_url(UrlProblem::Whitespace));
    }
    let parsed = url::Url::parse(raw).map_err(|_| invalid_url(UrlProblem::Invalid))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid_url(UrlProblem::Scheme));
    }
    if parsed.host().is_none() {
        return Err(invalid_url(UrlProblem::NoHost));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid_url(UrlProblem::Credentials));
    }
    Ok(parsed)
}

/// 検索エンジンURLのテンプレートを検証する。`{query}` を含み、`{query}` を置換したURLが
/// `http` / `https` として正しく、かつ `{query}` が宛先(ホスト・ポート)の位置に入っていないこと。
/// ノート本文のテキストが宛先を決められないようにするため、`{query}` を `x` と `y` に置換した
/// 2つのURLのスキーム・ホスト・ポートが一致することで確かめる。
pub fn validate_search_engine_url(template: &str) -> Result<()> {
    if !template.contains(QUERY_PLACEHOLDER) {
        return Err(invalid_url(UrlProblem::NeedsQuery));
    }
    let with_x = parse_http_url(&template.replacen(QUERY_PLACEHOLDER, "x", 1))?;
    let with_y = parse_http_url(&template.replacen(QUERY_PLACEHOLDER, "y", 1))?;
    if with_x.scheme() != with_y.scheme()
        || with_x.host_str() != with_y.host_str()
        || with_x.port() != with_y.port()
    {
        return Err(invalid_url(UrlProblem::QueryInHost));
    }
    Ok(())
}

/// URLプレビューの取得先を検証する。空欄(空白のみを含む)は「接続先インスタンスの `/url`」で有効。
pub fn validate_summaly_proxy_url(raw: &str) -> Result<()> {
    if raw.trim().is_empty() {
        return Ok(());
    }
    parse_http_url(raw).map(|_| ())
}

/// URL の検証エラーに、どの項目かを付ける。
fn with_label(field: UrlField, e: Error) -> Error {
    match e {
        Error::Localized(UiMessage::ExternalUrl { problem, .. }) => UiMessage::ExternalUrl {
            field: Some(field),
            problem,
        }
        .into(),
        other => other,
    }
}

impl UiPrefs {
    /// 外部サービスの2つのURLを検証する(保存・インポートの入口で使う)。
    pub fn validate_external_urls(&self) -> Result<()> {
        validate_search_engine_url(&self.search_engine_url)
            .map_err(|e| with_label(UrlField::SearchEngine, e))?;
        validate_summaly_proxy_url(&self.summaly_proxy_url)
            .map_err(|e| with_label(UrlField::SummalyProxy, e))?;
        Ok(())
    }

    /// URLプレビューの取得先が(空欄を含めて)有効な形か。検証を通らない経路で入った値の判定用。
    pub fn summaly_proxy_url_is_valid(&self) -> bool {
        validate_summaly_proxy_url(&self.summaly_proxy_url).is_ok()
    }

    /// 不正な値を既定値に戻す(読み込み時用)。戻したら `true`。値そのものはログに出さない。
    pub fn reset_invalid_external_urls(&mut self) -> bool {
        let mut changed = false;
        if validate_search_engine_url(&self.search_engine_url).is_err() {
            log::warn!("検索エンジンのURLが不正だったため既定値に戻しました");
            self.search_engine_url = default_search_engine_url();
            changed = true;
        }
        if validate_summaly_proxy_url(&self.summaly_proxy_url).is_err() {
            log::warn!("URLプレビューの取得先が不正だったため空欄に戻しました");
            self.summaly_proxy_url = String::new();
            changed = true;
        }
        changed
    }
}

fn default_translate_target_lang() -> String {
    "ja".into()
}

fn default_translate_engine() -> String {
    "server".into()
}

fn default_ui_language() -> String {
    "auto".into()
}

fn default_url_preview_enabled() -> bool {
    true
}

fn default_instance_ticker() -> String {
    "remote".into()
}

fn default_cat_mode() -> String {
    "respect".into()
}

fn default_avatar_radius() -> i32 {
    20
}

fn default_haptics_enabled() -> bool {
    true
}

fn default_ui_scale() -> i32 {
    100
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            theme: "auto".into(),
            default_column_width: 300,
            keymap: HashMap::new(),
            font_family: String::new(),
            background_kind: None,
            background_path: None,
            background_dim: 0,
            background_blur: 0,
            column_opacity: default_column_opacity(),
            background_fit_mode: default_background_fit_mode(),
            background_position: default_background_position(),
            pinned_emojis: default_pinned_emojis(),
            recent_emojis: Vec::new(),
            ui_mode: default_ui_mode(),
            compose_position: default_compose_position(),
            tab_bar_position: default_tab_bar_position(),
            default_account_id: String::new(),
            emoji_style: default_emoji_style(),
            gap_fill_limit: default_gap_fill_limit(),
            custom_themes: Vec::new(),
            code_highlight_theme: default_code_highlight_theme(),
            custom_syntax_themes: Vec::new(),
            media_thumbnail_height: default_media_thumbnail_height(),
            note_cache_limit: default_note_cache_limit(),
            note_cache_max_age_days: 0,
            note_cache_max_size_mb: 0,
            enable_file_logging: false,
            mfm_animation_enabled: default_mfm_animation_enabled(),
            search_engine_url: default_search_engine_url(),
            url_preview_enabled: default_url_preview_enabled(),
            summaly_proxy_url: String::new(),
            instance_ticker: default_instance_ticker(),
            cat_mode: default_cat_mode(),
            avatar_radius: default_avatar_radius(),
            haptics_enabled: default_haptics_enabled(),
            developer_options_enabled: false,
            custom_css: String::new(),
            ui_scale: default_ui_scale(),
            translate_target_lang: default_translate_target_lang(),
            translate_engine: default_translate_engine(),
            ui_language: default_ui_language(),
            low_bandwidth: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_bandwidth_defaults_to_false_and_reads_true() {
        // 古い JSON(フィールドなし)も既定の false で読めること(Issue #591)。
        let legacy: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert!(!legacy.low_bandwidth);
        assert!(!UiPrefs::default().low_bandwidth);

        let on: UiPrefs = serde_json::from_str(
            r#"{"theme":"dark","defaultColumnWidth":320,"lowBandwidth":true}"#,
        )
        .unwrap();
        assert!(on.low_bandwidth);
    }

    #[test]
    fn deserializes_legacy_json_without_new_fields() {
        // keymap/font_family/background_* 追加前に保存された JSON も読めること（#[serde(default)]）
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.theme, "dark");
        assert_eq!(v.default_column_width, 320);
        assert!(v.keymap.is_empty());
        assert_eq!(v.font_family, "");
        assert_eq!(v.background_kind, None);
        assert_eq!(v.background_path, None);
        assert_eq!(v.background_dim, 0);
        assert_eq!(v.background_blur, 0);
        // column_opacity は #[serde(default = ...)] で 0 ではなく 100（不透明）にフォールバックすること。
        // 既存ユーザの見た目を壊さないための後方互換。
        assert_eq!(v.column_opacity, 100);
        // background_fit_mode も同様に既定値(cover, 追加前の見た目)へフォールバックすること。
        assert_eq!(v.background_fit_mode, "cover");
        // background_position も同様に既定値(center, 追加前の見た目)へフォールバックすること。
        assert_eq!(v.background_position, "center");
        // pinned_emojis も同様に既定値(追加前のハードコード8種)へフォールバックすること。
        assert_eq!(
            v.pinned_emojis,
            vec!["👍", "❤️", "😆", "🎉", "🤔", "😢", "😮", "🙏"]
        );
        // recent_emojis も同様に既定値(追加前は履歴なし)へフォールバックすること。
        assert!(v.recent_emojis.is_empty());
        // ui_mode も同様に既定値(auto, 追加前のOS判定のみの挙動)へフォールバックすること。
        assert_eq!(v.ui_mode, "auto");
        // compose_position も同様に既定値(top, 追加前の上部固定)へフォールバックすること(Issue #548)。
        assert_eq!(v.compose_position, "top");
        // tab_bar_position も同様に既定値(top, 追加前の上部固定)へフォールバックすること(Issue #577)。
        assert_eq!(v.tab_bar_position, "top");
        // emoji_style も同様に既定値(twemoji, 本家準拠)へフォールバックすること。
        assert_eq!(v.emoji_style, "twemoji");
        assert_eq!(v.gap_fill_limit, 200);
        assert_eq!(v.media_thumbnail_height, 200);
        assert_eq!(v.note_cache_limit, 10000);
        assert_eq!(v.note_cache_max_age_days, 0);
        assert_eq!(v.note_cache_max_size_mb, 0);
        assert!(!v.enable_file_logging);
        assert_eq!(v.code_highlight_theme, "auto");
        assert!(v.custom_syntax_themes.is_empty());
        assert!(v.url_preview_enabled);
        assert_eq!(v.summaly_proxy_url, "");
        // avatar_radius も同様に既定値(20%, Issue #94追加前の rounded-md 相当の見た目)へ
        // フォールバックすること。
        assert_eq!(v.avatar_radius, 20);
        // haptics_enabled も同様に既定値(true, 追加前は常にON相当の挙動)へフォールバックすること。
        assert!(v.haptics_enabled);
        // developer_options_enabled も同様に既定値(false, 追加前は開発者オプションタブ自体が
        // 存在しなかった)へフォールバックすること。
        assert!(!v.developer_options_enabled);
    }

    #[test]
    fn custom_css_defaults_to_empty_for_legacy_json() {
        // customCss（Issue #93）追加前に保存された JSON も空文字として読めること。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.custom_css, "");
    }

    #[test]
    fn custom_css_roundtrips_as_camel_case() {
        let mut p = UiPrefs::default();
        p.custom_css = ".note { margin: 0 }\n/* </style> */".into();
        let s = serde_json::to_string(&p).unwrap();
        assert!(s.contains("\"customCss\":"));
        let back: UiPrefs = serde_json::from_str(&s).unwrap();
        assert_eq!(back.custom_css, p.custom_css);
    }

    #[test]
    fn theme_colors_deserializes_legacy_json_without_success_info() {
        // success/info/danger/warning 追加前に保存されたカスタムテーマも読めること（#[serde(default)]）
        let v: ThemeColors = serde_json::from_str(
            r##"{"surface1":"#111","surface2":"#222","surface3":"#333","border":"#444",
                "text":"#eee","textDim":"#999","accent":"#ff8800"}"##,
        )
        .unwrap();
        assert_eq!(v.success, "#22c55e");
        assert_eq!(v.info, "#3b82f6");
        assert_eq!(v.danger, "#ef4444");
        assert_eq!(v.warning, "#eab308");
    }

    #[test]
    fn ui_language_defaults_to_auto_for_legacy_json() {
        let mut v = serde_json::to_value(UiPrefs::default()).unwrap();
        v.as_object_mut().unwrap().remove("uiLanguage");
        let v: UiPrefs = serde_json::from_value(v).unwrap();
        assert_eq!(v.ui_language, "auto");
    }

    #[test]
    fn roundtrips_keymap() {
        let mut km = HashMap::new();
        km.insert("note.next".to_string(), "down".to_string());
        let p = UiPrefs {
            theme: "auto".into(),
            default_column_width: 300,
            keymap: km,
            font_family: "\"Cascadia Code\", monospace".into(),
            background_kind: Some(BackgroundKind::Video),
            background_path: Some("/tmp/backgrounds/a.mp4".into()),
            background_dim: 40,
            background_blur: 8,
            column_opacity: 85,
            background_fit_mode: "tile".into(),
            background_position: "top-left".into(),
            pinned_emojis: vec!["👍".into(), ":blob_cat:".into()],
            recent_emojis: vec![":blob_cat@misskey.io:".into(), "😆".into()],
            ui_mode: "mobile".into(),
            compose_position: "bottom".into(),
            tab_bar_position: "bottom".into(),
            default_account_id: "a1".into(),
            emoji_style: "fluentEmoji".into(),
            gap_fill_limit: 500,
            custom_themes: vec![CustomTheme {
                id: "t1".into(),
                name: "My Theme".into(),
                colors: ThemeColors {
                    surface1: "#111111".into(),
                    surface2: "#222222".into(),
                    surface3: "#333333".into(),
                    border: "#444444".into(),
                    text: "#eeeeee".into(),
                    text_dim: "#999999".into(),
                    accent: "#ff8800".into(),
                    success: "#16a34a".into(),
                    info: "#2563eb".into(),
                    danger: "#dc2626".into(),
                    warning: "#ca8a04".into(),
                },
            }],
            media_thumbnail_height: 320,
            note_cache_limit: 8000,
            note_cache_max_age_days: 30,
            note_cache_max_size_mb: 200,
            enable_file_logging: true,
            code_highlight_theme: "shiki:github-dark".into(),
            custom_syntax_themes: vec![CustomSyntaxTheme {
                id: "s1".into(),
                name: "My Syntax Theme".into(),
                background: "#1e1e1e".into(),
                text: "#d4d4d4".into(),
                comment: "#6a9955".into(),
                string: "#ce9178".into(),
                keyword: "#569cd6".into(),
                function: "#dcdcaa".into(),
                constant: "#b5cea8".into(),
                parameter: "#9cdcfe".into(),
                string_expression: "#d7ba7d".into(),
                punctuation: "#d4d4d4".into(),
                link: "#569cd6".into(),
            }],
            mfm_animation_enabled: false,
            search_engine_url: "https://duckduckgo.com/?q={query}".into(),
            url_preview_enabled: false,
            summaly_proxy_url: "https://my-proxy.example.com/preview".into(),
            instance_ticker: "always".into(),
            cat_mode: "cat".into(),
            avatar_radius: 65,
            haptics_enabled: true,
            developer_options_enabled: true,
            custom_css: "body { background: #000 }".into(),
            ui_scale: 130,
            translate_target_lang: "en".into(),
            translate_engine: "local".into(),
            ui_language: "ja".into(),
            low_bandwidth: true,
        };
        let s = serde_json::to_string(&p).unwrap();
        let back: UiPrefs = serde_json::from_str(&s).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn background_kind_and_path_roundtrip() {
        let mut p = UiPrefs::default();
        p.background_kind = Some(BackgroundKind::Video);
        p.background_path = Some("/home/user/.local/share/tsumugi/backgrounds/a.mp4".into());
        let s = serde_json::to_string(&p).unwrap();
        assert!(s.contains("\"backgroundKind\":\"video\""));
        let back: UiPrefs = serde_json::from_str(&s).unwrap();
        assert_eq!(back.background_kind, Some(BackgroundKind::Video));
        assert_eq!(
            back.background_path,
            Some("/home/user/.local/share/tsumugi/backgrounds/a.mp4".to_string())
        );
    }

    #[test]
    fn background_kind_and_path_default_to_none_for_legacy_json() {
        // background_image(Base64)時代のJSONにも background_kind/background_path 追加後の
        // UiPrefs でそのまま読める(移行処理自体は settings.rs の責務、ここではデフォルト値のみ確認)。
        let v: UiPrefs = serde_json::from_str(
            r#"{"theme":"dark","defaultColumnWidth":320,"backgroundImage":"data:image/png;base64,AAAA"}"#,
        )
        .unwrap();
        assert_eq!(v.background_kind, None);
        assert_eq!(v.background_path, None);
    }

    #[test]
    fn custom_themes_defaults_to_empty_for_legacy_json() {
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert!(v.custom_themes.is_empty());
    }

    #[test]
    fn mfm_animation_enabled_defaults_to_true_for_legacy_json() {
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert!(v.mfm_animation_enabled);
    }

    #[test]
    fn search_engine_url_defaults_to_google_for_legacy_json() {
        // search_engine_url 追加前に保存されたJSONも読めること（#[serde(default)]）。
        // 既定はGoogle検索(追加前の固定挙動を維持)。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(
            v.search_engine_url,
            "https://www.google.com/search?q={query}"
        );
    }

    #[test]
    fn url_preview_enabled_defaults_to_true_for_legacy_json() {
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert!(v.url_preview_enabled);
        assert_eq!(v.summaly_proxy_url, "");
    }

    #[test]
    fn translate_target_lang_defaults_to_ja_for_legacy_json() {
        // translate_target_lang 追加前に保存されたJSONも読めること（#[serde(default)]）。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.translate_target_lang, "ja");
        assert_eq!(UiPrefs::default().translate_target_lang, "ja");
    }

    #[test]
    fn translate_target_lang_round_trips_camel_case() {
        let v: UiPrefs = serde_json::from_str(
            r#"{"theme":"dark","defaultColumnWidth":320,"translateTargetLang":"en"}"#,
        )
        .unwrap();
        assert_eq!(v.translate_target_lang, "en");
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["translateTargetLang"], "en");
    }

    #[test]
    fn translate_engine_defaults_to_server_for_legacy_json() {
        // translate_engine 追加前に保存された JSON も読めること（#[serde(default)]）。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.translate_engine, "server");
        assert_eq!(UiPrefs::default().translate_engine, "server");
    }

    #[test]
    fn translate_engine_round_trips_camel_case() {
        let v: UiPrefs = serde_json::from_str(
            r#"{"theme":"dark","defaultColumnWidth":320,"translateEngine":"local"}"#,
        )
        .unwrap();
        assert_eq!(v.translate_engine, "local");
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["translateEngine"], "local");
    }

    #[test]
    fn developer_options_enabled_defaults_to_false_for_legacy_json() {
        // developer_options_enabled 追加前に保存されたJSONも読めること（#[serde(default)]）。
        // 既定はOFF(追加前は開発者オプションタブが存在しなかった挙動を維持)。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert!(!v.developer_options_enabled);
    }

    #[test]
    fn instance_ticker_defaults_to_remote_for_legacy_json() {
        // instance_ticker 追加前に保存された JSON も読めること（#[serde(default)]）。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.instance_ticker, "remote");
    }

    #[test]
    fn cat_mode_defaults_to_respect_for_legacy_json() {
        // cat_mode 追加前に保存された JSON も読めること（#[serde(default)]）。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.cat_mode, "respect");
    }

    #[test]
    fn avatar_radius_defaults_to_20_for_legacy_json() {
        // avatar_radius 追加前に保存された JSON も読めること（#[serde(default)]）。
        // 既定は20%(追加前の rounded-md に近い見た目、Issue #94)。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.avatar_radius, 20);
    }

    #[test]
    fn ui_scale_defaults_to_100_for_legacy_json() {
        // ui_scale 追加前に保存された JSON も読めること（#[serde(default)]）。
        // 0 ではなく 100（等倍）にフォールバックすること（Issue #40）。
        let v: UiPrefs =
            serde_json::from_str(r#"{"theme":"dark","defaultColumnWidth":320}"#).unwrap();
        assert_eq!(v.ui_scale, 100);
        assert_eq!(UiPrefs::default().ui_scale, 100);
    }

    #[test]
    fn ui_scale_roundtrips_as_camel_case() {
        let mut p = UiPrefs::default();
        p.ui_scale = 130;
        let s = serde_json::to_string(&p).unwrap();
        assert!(s.contains("\"uiScale\":130"));
        let back: UiPrefs = serde_json::from_str(&s).unwrap();
        assert_eq!(back.ui_scale, 130);
    }

    #[test]
    fn search_engine_url_accepts_http_and_https_templates() {
        for ok in [
            "https://www.google.com/search?q={query}",
            "http://localhost:8080/s?q={query}",
            "https://example.com/{query}/x",
            "HTTPS://Example.com/?q={query}",
        ] {
            assert!(validate_search_engine_url(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn search_engine_url_rejects_dangerous_or_malformed_templates() {
        for bad in [
            "javascript:alert({query})",
            "JavaScript:alert({query})",
            " javascript:alert({query})",
            "data:text/html,{query}",
            "file:///etc/passwd?{query}",
            "ftp://example.com/{query}",
            "https://example.com/",
            "",
            "https://user:pass@example.com/?q={query}",
            "https://{query}@example.com/",
            "https://{query}.example.com/",
            "https://{query}/",
            "https://example.com:{query}/",
            "https://example.com{query}",
            "not a url {query}",
            "ht\ntps://good.example/?q={query}",
            "https://good.example/?q={query}\n",
            " https://good.example/?q={query}",
            "https://exa\tmple.com/?q={query}",
            "https://example.com/\u{0}?q={query}",
        ] {
            assert!(validate_search_engine_url(bad).is_err(), "{bad:?}");
        }
        let too_long = format!(
            "https://example.com/?q={{query}}{}",
            "a".repeat(MAX_EXTERNAL_URL_LEN)
        );
        assert!(validate_search_engine_url(&too_long).is_err());
    }

    #[test]
    fn summaly_proxy_url_accepts_empty_and_http_urls() {
        for ok in [
            "",
            "   ",
            "https://summaly.example.com/",
            "http://192.168.1.10:3030/url",
            "http://localhost:3030",
            "http://[::1]:3030/url",
        ] {
            assert!(validate_summaly_proxy_url(ok).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn summaly_proxy_url_rejects_other_schemes_and_malformed_urls() {
        for bad in [
            "javascript:alert(1)",
            "data:,x",
            "ftp://example.com",
            "file:///x",
            "https://u:p@example.com/",
            "example.com/url",
            "http://",
            "//example.com",
            " https://example.com/",
            "https://example.com/\n",
            "ht\ntps://example.com/",
            "https://exa\tmple.com/",
        ] {
            assert!(validate_summaly_proxy_url(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn summaly_proxy_url_is_valid_reflects_only_the_summaly_field() {
        let mut p = UiPrefs::default();
        p.search_engine_url = "javascript:alert({query})".into(); // 検索URL側が不正でも関係しない
        p.summaly_proxy_url = "http://192.168.1.10:3030/url".into();
        assert!(p.summaly_proxy_url_is_valid());
        p.summaly_proxy_url = "ftp://192.168.1.10/".into();
        assert!(!p.summaly_proxy_url_is_valid());
        p.summaly_proxy_url = String::new();
        assert!(p.summaly_proxy_url_is_valid());
    }

    #[test]
    fn ui_prefs_default_passes_external_url_validation() {
        assert!(UiPrefs::default().validate_external_urls().is_ok());
    }

    #[test]
    fn validate_external_urls_names_the_offending_field() {
        let mut p = UiPrefs::default();
        p.search_engine_url = "javascript:alert({query})".into();
        assert!(matches!(
            p.validate_external_urls(),
            Err(Error::Localized(UiMessage::ExternalUrl {
                field: Some(UrlField::SearchEngine),
                problem: UrlProblem::Scheme,
            }))
        ));

        let mut p = UiPrefs::default();
        p.summaly_proxy_url = "ftp://example.com".into();
        assert!(matches!(
            p.validate_external_urls(),
            Err(Error::Localized(UiMessage::ExternalUrl {
                field: Some(UrlField::SummalyProxy),
                problem: UrlProblem::Scheme,
            }))
        ));
    }

    #[test]
    fn reset_invalid_external_urls_restores_defaults_only_for_invalid_fields() {
        let mut p = UiPrefs::default();
        p.search_engine_url = "javascript:alert({query})".into();
        p.summaly_proxy_url = "data:text/plain,x".into();
        assert!(p.reset_invalid_external_urls());
        assert_eq!(p.search_engine_url, UiPrefs::default().search_engine_url);
        assert_eq!(p.summaly_proxy_url, "");

        let mut ok = UiPrefs::default();
        ok.search_engine_url = "https://duckduckgo.com/?q={query}".into();
        ok.summaly_proxy_url = "http://192.168.1.10:3030/url".into();
        assert!(!ok.reset_invalid_external_urls());
        assert_eq!(ok.search_engine_url, "https://duckduckgo.com/?q={query}");
        assert_eq!(ok.summaly_proxy_url, "http://192.168.1.10:3030/url");
    }
}
