# プラグインの実行を wasm に分離する (Issue #559)

[プラグイン機能の設計](2026-12-14-issue-559-plugins-design.md)の「残るリスク」にある、QuickJS の欠陥への歯止めを作る。他人のプラグインを扱う(共有する)前に必須の項目。

## 目的

QuickJS(C 製)の欠陥でスクリプトが実行エンジンを乗っ取っても、トークンを持つアプリ本体には届かないようにする。

背景(2026-12-26 の調査。詳細は Issue #559):

- 同梱の `rquickjs` 0.15.0 の QuickJS-NG は、タグの無いスナップショットで、RUSTSEC-2026-0709 の 6 件の修正を含む。ただし、上流のその後の修正(非同期ジェネレータの再入、`Error.stackTraceLimit` への代入で abort)は含まない。`disable-assertions` は無効なので、後者は `abort` でアプリ全体を落とせる見込み(実行では未確認)
- 上流の修正は `rquickjs` のリリースより速く、エンジンの更新だけでは追いつけない
- 同じプロセスで動く限り、エンジンの欠陥はトークン(OS の鍵束)を持つプロセスの侵害になりうる

## 方針

QuickJS を `wasm32-wasip1` にしたものを**ゲスト**とし、アプリ側が `wasmi`(純 Rust のインタープリタ)で実行する。いまのネイティブの QuickJS 実行は残さず、**wasm に一本化する**(経路が 1 つで、ネイティブの QuickJS が攻撃面として残らない)。

別プロセスと OS のサンドボックスは採らない: 同じユーザーの別プロセスは鍵束に届くので OS のサンドボックスが必須になり、OS ごとに別の実装(Windows / macOS は確かめる手段が無い、Android は別プロセスのサービスと Kotlin)になる。

## 範囲

### 作るもの

- ゲストの crate `src-tauri/plugin-guest`(`wasm32-wasip1`、ワークスペースの外)。QuickJS と、いまの `PRELUDE` 相当の処理を持つ
- `engine.rs` の `execute` の中身を、wasmi での実行に置き換える
- ゲストのビルドのスクリプト(`scripts/build-plugin-guest.sh`)と、CI の 1 つのジョブ
- ライセンス表示(ゲストに入る QuickJS-NG と wasi-libc)

### 作らないもの

- 別プロセスへの分離、OS のサンドボックス
- ゲストの QuickJS の組み込みの絞り込み。ゲストの中は信頼しない前提なので、絞る意味が薄い。必要が出たら足す
- 速度の改善。ネイティブより遅くなる(下記)ことは受け入れる
- ネイティブ実行と wasm の併存、設定での切り替え

## 構成

### 変えるもの・変えないもの

- **変えない**: `Host` トレイト(`api`、`storage_get`、`storage_set`、`call_limit_hit`)、`host.rs`(権限、回数、トークンの扱い)、`runtime.rs` の呼び出し側、`RunError` の種類、`Limits` の項目。UI と他のモジュールには波及させない
- **変える**: `engine.rs` の `execute` の中身(関数名と引数は変えない)、`Cargo.toml`(`rquickjs` を外し `wasmi` を足す)、ビルドと CI

### ホストとゲスト

- コンパイル済みのモジュールは、プロセスで 1 つだけ持つ(検証に約 7 ms)。呼び出しのたびに新しい `Store` とインスタンスを作る(約 0.1〜0.2 ms)。「呼び出しのたびにランタイムを作り直す」性質は、いまと同じ
- ゲストは、ホスト関数を呼ぶだけで、ホスト関数の中で待たない。`tsumugi.api` は、ホスト関数に呼び出しを登録して `Promise` を返す。登録は呼び出した時点で回数に数える(いまと同じ)
- ゲストの出力は「保留中の呼び出しの一覧」か「完了(JSON)」か「失敗」。ホストは、保留中の API 呼び出しを実行し(`await` を忘れた呼び出しも含め、最後まで動かす)、結果をゲストに戻して続きを進める。完了または失敗まで繰り返す
- 境界で渡すものは、UTF-8 の JSON 文字列だけ。ゲストのメモリ越しに、ホストが長さの上限を確かめて読み書きする(ゲストが渡したポインタと長さは、すべて範囲を検査する)

### WASI

ゲストが必要とする 10 個(`environ_get`、`environ_sizes_get`、`clock_time_get`、`fd_close`、`fd_fdstat_get`、`fd_seek`、`fd_write`、`proc_exit`、`random_get`、`sched_yield`)だけを、ホストが自前で実装する。

- ファイル、ソケット、環境変数は渡さない。`fd_write` は捨てる。`environ_*` は空
- 時刻(`clock_time_get`)と乱数(`random_get`)だけを実物にする
- `wasi-common` のような、権限を広く渡す部品は使わない

### 上限

| 上限 | いま | wasm での実現 |
|---|---|---|
| メモリ(32 MiB) | `set_memory_limit` | wasm の線形メモリの上限(`StoreLimits`)と、ゲスト内の QuickJS の上限の両方 |
| スタック(256 KiB) | `set_max_stack_size` | ゲスト内の QuickJS の上限と、wasmi のスタックの上限 |
| スクリプトの時間(5 秒、ホストの待ちは除く) | 割り込みハンドラと `Meter` | 燃料(fuel)の小さな単位で実行し、単位ごとに `Instant` で実行時間を足す |
| 全体の時間(60 秒)と取り消し | ホストの `select` | 変えない。燃料の単位の切れ目で、取り消しと全体の上限を確かめる |
| API の回数 | `Host::call_limit_hit` | 変えない |

スクリプトの時間は、燃料の消費量ではなく**時間**で数える。「スクリプトの実行が 5 秒」という意味を保つため(燃料は命令数で、マシンの速さに依らない)。

### 失敗の扱い

`RunError` の種類は増やさない。

- ゲストの trap(メモリの範囲外、`unreachable`、assert による abort): `RunError::Panicked`。`Error.stackTraceLimit` の abort は、アプリ全体の落ちではなく、その 1 回の失敗になる
- 線形メモリの上限に達した: `RunError::Memory`
- 時間の上限: `RunError::ScriptTimeout` / `RunError::TotalTimeout`
- 呼び出しごとにインスタンスを作り直すので、壊れた状態は次の実行に残らない

## 安全の境界

**守るもの**: QuickJS の欠陥でゲストが乗っ取られても、ファイル、ソケット、OS の鍵束、トークンには届かない。ゲストの手段はホスト関数だけで、それぞれの呼び出しで `host.rs` が宣言済みの API かと回数を確かめる。乗っ取られても、プラグインが元々できたことより多くはできない。

**守らないもの**:

- wasmi 自体の欠陥。Rust 製の小さなインタープリタで、QuickJS よりずっと攻撃面が小さいと見ているが、ゼロではない
- ホスト関数の境界の実装ミス(ポインタと長さの検査漏れ)。テストで固める
- 同じプロセス内なので、wasmi の `unsafe` の欠陥は本体の侵害になりうる

## ビルドと配布

- ゲストは、CI の 1 つのジョブ(Linux)でビルドし、成果物として保存する。他のジョブ(`cargo test`、clippy、Android のビルド)とリリースは、それをダウンロードして、`src-tauri/plugin-guest/dist/guest.wasm`(git の管理外)に置く。バイナリはコミットしない
- 本体の `build.rs` が、ファイルを `include_bytes!` で読む。無ければ、作り方(スクリプトと必要な道具)を言って止まる
- ゲストの C(QuickJS)は、**wasi-sdk 24.0** の clang と wasi-libc でビルドする。システムの clang は要らない。`rquickjs-sys` 0.15.0 は、環境変数 `WASI_SDK` が無いと、wasi-sdk を GitHub から `curl` で取得して**検証せずに**使う(ゲストの試作が「設定なしで通った」のはこのため)。配布物に入る道具なので、これには任せず、`scripts/build-plugin-guest.sh` が版(24.0)と SHA-256 を固定して取得・検証し、`WASI_SDK` に渡す。ハッシュを固定するのは Linux と macOS(x86_64、arm64)。Windows は、自分で入れた wasi-sdk 24.0 を `WASI_SDK` に渡す(ハッシュは未固定、ビルドは未確認)
- 手元の開発は、`scripts/build-plugin-guest.sh` で初回に作る(wasi-sdk の取得は約 110〜120 MB、ゲストのビルドは約 30 秒)。必要な道具は `curl`、`tar`、rustup のターゲット `wasm32-wasip1`。macOS と Windows での実行は未確認
- AUR のソースビルド: `tsumugi-git` の PKGBUILD は、wasi-sdk 24.0 をチェックサム付きの `source`(アーキテクチャごと)に足し、`prepare()` でゲストの crate を `cargo fetch --locked` し、`build()` で `WASI_SDK` を展開先に向けて `scripts/build-plugin-guest.sh` を動かす。`makedepends` に `rust-wasm`(wasm32-wasip1 を含む)を足した。`makepkg -o`(取得・検証・展開・`prepare()`)と、オフラインでのゲストのビルドまでは、作業用のコピーで確かめた。空の `CARGO_HOME` では、`prepare()` の取得が無いと失敗する。`cargo tauri build` を含む `makepkg` の通しは未確認。**`tsumugi`(タグのソース)は、ゲストを含む最初のリリースまで変えない**(今のタグのソースにはスクリプトが無く、足すと壊れる)。そのリリースの `update-pkgbuild` の PR と合わせて、同じ変更を `tsumugi` にも入れる。
- wasm の SHA-256 を、リリースのビルドのログに残す
- ゲストのビルドの再現性(同じソースから同じバイト列になるか)は未確認。コミットしないので必須ではないが、確かめて分かったことは spec に追記する
- 副産物として、本体の crate から `rquickjs` を外せる。Android の `bindgen` の指定(`BINDGEN_EXTRA_CLANG_ARGS_<target>`、CI の該当ステップ)が不要になる(llama.cpp 側は別。CLAUDE.md は QuickJS の部分だけ直す)。`rust-alloc` / `allocator` を有効にしてはいけない、という注意は、ゲストの crate に移す
- ライセンス: `wasmi` は `cargo-about` が拾う。ゲストの中身(QuickJS-NG、`rquickjs`、wasi-libc)はバイナリに入るので、`licenses/supplement.json` の `components` に手で足す。wasi-sdk のアーカイブには wasi-libc のライセンス本文が入っていないので、wasi-libc のリポジトリ(wasi-sdk 24 が指すコミット)から取る。本文と条件は計画で調べる

## テスト

- 合格の条件: いまの `engine.rs` のテスト(15 件)を、**変更せずに**通す。挙動を変えない入れ替えなので
- 追加:
  - `Error.stackTraceLimit` で abort する入力が、`RunError::Panicked` になり、プロセスが落ちないこと(wasm の中なら安全に実行して確かめられる)
  - メモリの上限(線形メモリの伸長の失敗)、時間の上限、取り消し(燃料の切れ目で効くこと)
  - ホスト関数への不正なポインタと長さ(範囲外、巨大、オーバーフロー)で、ホストが落ちず、エラーになること
  - 1 回の実行が、別の実行に何も残さないこと
  - 速度の予算(`1+1`、JSON 200 件の組み立てと解析)。回帰の検知用で、上限は計測してから決める
- CI: ゲストのビルドのジョブと、それを使うジョブの依存

## 検証の順序

1. **試作(計画の最初のタスク)**: wasmi で、燃料切れからの再開と、保留中の呼び出しの橋渡しが成り立つかを確かめる。成り立たなければ、設計に戻る
2. 試作が通れば、`execute` を置き換え、いまのテストを通す
3. 速度を、デスクトップと Android のエミュレーター(x86_64)で測る。実機の armv7 は実行できる環境が無いので未確認のまま

## 残るリスク

- **速度**: ネイティブの約 12〜33 倍遅い(測定: `1+1` が 4.2 ms 対 0.1 ms、JSON 200 件が 25 ms 対 0.76 ms、100 万回のループが 0.9 秒対 74 ms)。重い処理を書いたプラグインは、5 秒の上限で止まりやすくなる。実際のプラグインの重さは未見積もり
- **Android の armv7**: wasmi は `cargo check` が通っただけで、実行は未確認。速度は未測定
- **アプリのサイズ**: ゲストが約 846 KB 増える
- **開発の手間**: 全開発者がゲストを作る(または CI の成果物を取る)必要がある。macOS と Windows での手順は未確認
- **ビルドの道具の信頼**: wasi-sdk(clang と wasi-libc)がゲストの中身を決める。版とハッシュを固定して検証するが、ハッシュは公式の配布元から自分で取得して計算したもので(公式のチェックサムは見当たらなかった)、初回の取得を信頼している
- ゲストの QuickJS は、上流の修正を取り込むたびに、ゲストの再ビルドが要る。いまと同じく、`rquickjs` のリリースを待つ形のまま
- 同じプロセス内の分離であり、wasmi の欠陥と境界の実装ミスへの歯止めは無い

## 実装の結果

実装で分かったこと(計画: `docs/superpowers/plans/2026-12-26-issue-559-plugin-wasm-isolation.md`)。

- **WASI は 10 個。** 設計は 9 個だったが、ゲストは `sched_yield`(dlmalloc が使う)も要求した。`sandbox.rs` のテスト `the_guest_imports_only_the_expected_functions` が検出した。何もしない関数(0 を返す)として実装した。このテストは、ゲストの import が増えたら必ず落ちる
- **ゲストの大きさ**は約 882 KB。同じ環境・同じパスで 2 回ビルドして、SHA-256 が一致した(最初のビルドで確認。その後、ゲストを変えたので、現在の値は `403f821c…`)。パスや OS が違うときの一致は未確認
- **燃料の 1 単位**(`FUEL_SLICE` = 200 万)は、最適化したデバッグ版で約 6.8 ms。取り消しと時間の上限は、この間隔で確かめる(100 ms の上限に 15 単位)
- **遅さ。** wasm の中の QuickJS は、ネイティブより桁違いに遅い(空ループ 1 回が約 0.28 µs、`push` 10 万回が約 85 ms、デバッグ版で測った)。スクリプトの時間の上限(5 秒)で動かせる計算量は、その分だけ減る。API 応答の整形程度のプラグインでは問題にならない(起動は数 ms、JSON 200 件の往復は数十 ms)。リリース版の速度と、Android(armv7 を含む)の速度は未測定
- **デバッグ版の wasmi。** 最適化なしだと燃料の 1 単位が約 420 ms で、時間の上限の確認が粗くなる。`Cargo.toml` の `[profile.dev.package.wasmi*]` で、最適化(opt-level 3)と `debug-assertions` / `overflow-checks` の無効化をしている。後者で、さらに約 5 倍速くなる
- **`Error.stackTraceLimit` の入力**(ネイティブの QuickJS では、上流の記述どおりならアプリ全体が落ちる)は、ゲストの中では `Ok` で終わり、次の実行も動いた。インスタンスを捨てるので、状態も残らない
- **ホストとゲストの境界。** 範囲外、巨大、オーバーフローするポインタと長さは、いずれもその呼び出しの失敗(`Panicked`)になり、ホストは落ちず、API 呼び出しも登録されない。1 MiB の応答、日本語と絵文字(サロゲートペア)の往復も通る
- **wasi-libc のライセンス。** wasi-sdk 24 のアーカイブには本文が無いので、wasi-sdk 24 が指すコミット(`b9ef79d7dbd4`)の `LICENSE`、`LICENSE-MIT`、`LICENSE-APACHE-LLVM`、musl の `COPYRIGHT`(MIT)、cloudlibc の `LICENSE`(BSD-2-Clause)を `licenses/texts/` に置いた。どれも許容的で、条件は通知の再掲。dlmalloc は CC0 で通知は要らない
- **ゲストの Rust クレートの通知。** `cargo-about` は本体の `Cargo.lock` だけを見る。ゲストの実行時のクレートのうち、本体に名前が無いのは `rquickjs` 系だけで、`components` に足した。他は、別のバージョンで既に通知されている(同じ許容的ライセンス)。ゲストの `Cargo.lock` は走査していないので、ゲストだけにあるクレートが増えたら、手で足す
- **CI は未確認。** `plugin-guest` ジョブ、成果物の受け渡し(upload-artifact v7 と download-artifact v8 の組み合わせ)、Windows と macOS のジョブ、Android のビルドは、push して初めて確かめられる
