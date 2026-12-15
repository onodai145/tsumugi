//! ソースに日本語の直書きが残っていないかを調べる(Issue #782)。
//! コメント、`#[cfg(test)]` の中、`log::*!`、`panic!` / `assert*!` / `unreachable!`、`.expect()` は数えない。

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::path::Path;

/// 直書きを許す範囲。ファイル全体は許さず、ここに当たるリテラルだけを許す。
enum Allowed {
    /// 挙げた文の一部を含むリテラル。
    Literals(&'static [&'static str]),
    /// 日本語が SQL の `--` コメントの中だけにあるリテラル。
    SqlComments,
}

impl Allowed {
    fn permits(&self, literal: &str) -> bool {
        match self {
            Allowed::Literals(parts) => parts.iter().any(|p| literal.contains(p)),
            Allowed::SqlComments => literal
                .lines()
                .all(|line| !is_japanese(line.split("--").next().unwrap_or_default())),
        }
    }
}

/// 日本語を直書きしてよい箇所(`src/` からの相対パス、許す範囲、理由)。
const PERMANENT: &[(&str, Allowed, &str)] = &[
    (
        "main_window.rs",
        Allowed::Literals(&["設定にメインウィンドウがありません"]),
        "起動時の設定の誤り(開発者向け)",
    ),
    ("store/db.rs", Allowed::SqlComments, "SQL の中のコメント"),
    (
        "native_text.rs",
        Allowed::Literals(&[
            "ファイルの貼り付け",
            "次のファイルを添付しますか?",
            "添付する",
            "やめる",
            "画像",
            "動画",
            "音声",
            "プラグインの追加",
            "プラグインの置き換え",
            "プラグインの権限の追加",
            "同じ ID のプラグインを置き換えます。保存領域は引き継ぎます。",
            "置き換えられるプラグイン",
            "バージョン",
            "投稿できるプラグインは、フォロワー限定などの内容を公開で投稿できます。URL を開けるプラグインは、URL に内容を入れて外へ送れます。信頼できるものだけを追加してください。",
            "注意が必要な書き込み",
            "書き込み",
            "参照",
            "端末の操作",
            "クリップボードに書き込む",
            "URL を開く",
            "なし",
            "追加する",
            "URL を開く",
            "プラグインが、次の URL を開こうとしています。",
            "開く",
        ]),
        "`ja` の対応表。Rust が自分で表示する文言",
    ),
    (
        "store/scheduled_post_legacy.rs",
        Allowed::Literals(&[
            "投稿結果が不明です。投稿されたか確認してください",
            "通信がタイムアウトしました。投稿されたか確認してください",
            "通信エラーのため投稿結果が不明です。投稿されたか確認してください",
        ]),
        "古い版が予約投稿のファイルに書いた固定文。読み込み時にコードへ変換する",
    ),
    (
        "sound.rs",
        Allowed::Literals(&[
            "チャンネル数が 0 です",
            "周波数が 0 です",
            "デコードに失敗: {e}",
            "デコード処理がパニックしました",
            "デコード処理が中断しました",
            "出力デバイスを開き直したため読み上げを中断しました",
            "再生スレッドが終了しているため再生できません",
            "再生スレッドが終了しました",
            "断片の形式が途中で変わりました",
        ]),
        "SpeakOutcome::Failed の理由。ログ(tts/manager.rs)にだけ出て、画面には出ない",
    ),
    (
        "tts/external.rs",
        Allowed::Literals(&["{name}（{}）"]),
        "声の表示名。エンジンが返すキャラクター名とスタイル名(データ)を組む",
    ),
    (
        "tts/voicevox/engine.rs",
        Allowed::Literals(&["{}（{}）"]),
        "声の表示名。同梱カタログのキャラクター名とスタイル名(データ)を組む",
    ),
    (
        "tls.rs",
        Allowed::Literals(&[
            "プラットフォームの証明書検証器が初期化されていない",
            "OS の CA 証明書を読み込めない",
        ]),
        "起動前チェックと、ログにだけ出る TLS の初期化失敗",
    ),
];

/// かな、漢字に加えて、句読点・括弧などの記号と全角の英数も数える。
fn is_japanese(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c,
            '\u{3000}'..='\u{30ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{ff00}'..='\u{ffef}')
    })
}

/// テストのときだけコンパイルされる条件か。`any(…, test)` は製品にも入るので飛ばさない。
fn is_test_only(attr: &str) -> bool {
    attr == "cfg(test)"
        || attr
            .strip_prefix("cfg(all(")
            .is_some_and(|rest| rest.trim_end_matches(')').split(',').any(|p| p == "test"))
}

/// `#[cfg(test)]` の付いた項目を飛ばす(最初の `{}` か `;` まで)。
fn skip_item(tokens: &[TokenTree], mut i: usize) -> usize {
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => return i + 1,
            TokenTree::Punct(p) if p.as_char() == ';' => return i + 1,
            _ => i += 1,
        }
    }
    i
}

fn is_punct(token: Option<&TokenTree>, c: char) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == c)
}

fn collect(stream: TokenStream, out: &mut Vec<String>) {
    let t: Vec<TokenTree> = stream.into_iter().collect();
    let mut i = 0;
    while i < t.len() {
        match &t[i] {
            TokenTree::Punct(p) if p.as_char() == '#' => {
                let j = if is_punct(t.get(i + 1), '!') {
                    i + 2
                } else {
                    i + 1
                };
                if let Some(TokenTree::Group(g)) = t.get(j) {
                    if g.delimiter() == Delimiter::Bracket {
                        // 飛ばすのは doc コメントと `cfg(test)` だけ。`#[error("…")]` などの中の文言は数える。
                        let attr = g.stream().to_string().replace(' ', "");
                        if is_test_only(&attr) {
                            i = skip_item(&t, j + 1);
                            continue;
                        }
                        if attr.starts_with("doc=") {
                            i = j + 1;
                            continue;
                        }
                    }
                }
            }
            TokenTree::Ident(id) => {
                let name = id.to_string();
                if is_punct(t.get(i + 1), '!') {
                    let is_log = i >= 3 && t[i - 3].to_string() == "log";
                    if is_log
                        || matches!(
                            name.as_str(),
                            "panic"
                                | "assert"
                                | "assert_eq"
                                | "assert_ne"
                                | "debug_assert"
                                | "unreachable"
                        )
                    {
                        i += 3;
                        continue;
                    }
                }
                if name == "expect" && i > 0 && is_punct(t.get(i - 1), '.') {
                    i += 2;
                    continue;
                }
            }
            TokenTree::Literal(l) => {
                let s = l.to_string();
                if is_japanese(&s) {
                    out.push(s);
                }
            }
            TokenTree::Group(g) => collect(g.stream(), out),
            _ => {}
        }
        i += 1;
    }
}

fn japanese_literals(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    collect(source.parse().expect("Rust として読めない"), &mut out);
    out
}

fn files_with_japanese(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            files_with_japanese(root, &path, out);
        } else if name.ends_with(".rs")
            && !(name.ends_with("_tests.rs")
                || name == "tests.rs"
                || name == "search_contract.rs"
                || name == "i18n_guard.rs")
            && !japanese_literals(&std::fs::read_to_string(&path).unwrap()).is_empty()
        {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
}

#[test]
fn japanese_literals_skip_comments_tests_and_logs() {
    let src = r#"
        // 日本語
        /// 日本語
        fn a() { log::warn!("日本語 {x}"); x.expect("日本語"); }
        #[cfg(test)]
        mod tests { const T: &str = "日本語"; }
        fn b() -> &'static str { "本番" }
        #[derive(thiserror::Error)]
        enum E { #[error("属性の文言")] A }
    "#;
    assert_eq!(
        japanese_literals(src),
        vec!["\"本番\"".to_string(), "\"属性の文言\"".to_string()]
    );
}

#[test]
fn only_test_only_items_are_skipped() {
    let src = r#"
        #[cfg(any(desktop, test))]
        fn a() -> &'static str { "製品" }
        #[cfg(all(test, unix))]
        fn b() -> &'static str { "試験" }
        #[cfg(not(test))]
        fn c() -> &'static str { "本体" }
    "#;
    assert_eq!(
        japanese_literals(src),
        vec!["\"製品\"".to_string(), "\"本体\"".to_string()]
    );
}

#[test]
fn japanese_punctuation_and_fullwidth_forms_count() {
    for s in ["、", "。", "（", "）", "：", "！", "〜", "㐂"] {
        assert!(is_japanese(s), "{s}");
    }
    assert!(!is_japanese("a, b (c) … —"));
}

#[test]
fn permanent_exceptions_do_not_cover_other_literals() {
    let literals = Allowed::Literals(&["許した文"]);
    assert!(literals.permits("\"許した文です\""));
    assert!(!literals.permits("\"別の文\""));

    assert!(Allowed::SqlComments.permits("\"SELECT 1 -- 説明\nFROM t -- 説明\""));
    assert!(!Allowed::SqlComments.permits("\"SELECT '値' -- 説明\""));
    assert!(!Allowed::SqlComments.permits("\"SELECT 1 -- 説明\nWHERE a = '値'\""));
}

#[test]
fn permanent_files_contain_only_the_permitted_literals() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for (file, allowed, _) in PERMANENT {
        let literals = japanese_literals(&std::fs::read_to_string(root.join(file)).unwrap());
        let unexpected: Vec<&String> = literals.iter().filter(|l| !allowed.permits(l)).collect();
        assert!(
            unexpected.is_empty(),
            "{file} の日本語の直書き: {unexpected:?}"
        );
        if let Allowed::Literals(parts) = allowed {
            let stale: Vec<&&str> = parts
                .iter()
                .filter(|p| !literals.iter().any(|l| l.contains(**p)))
                .collect();
            assert!(stale.is_empty(), "{file} の許可リストから消す: {stale:?}");
        }
    }
}

#[test]
fn no_japanese_outside_the_allowlist() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    files_with_japanese(&root, &root, &mut found);
    found.sort();
    let allowed: Vec<&str> = PERMANENT.iter().map(|(f, _, _)| *f).collect();
    let unexpected: Vec<&String> = found
        .iter()
        .filter(|f| !allowed.contains(&f.as_str()))
        .collect();
    let stale: Vec<&&str> = allowed
        .iter()
        .filter(|f| !found.iter().any(|x| x == **f))
        .collect();
    assert!(unexpected.is_empty(), "日本語の直書き: {unexpected:?}");
    assert!(stale.is_empty(), "許可リストから消す: {stale:?}");
}
