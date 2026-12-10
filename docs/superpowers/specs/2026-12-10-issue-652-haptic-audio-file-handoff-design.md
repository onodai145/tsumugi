# 触覚入り通知音を、base64 ではなくキャッシュファイルで Kotlin に渡す(Issue #652)

## 背景

Issue #592(PR #651)で、Android の触覚入り ogg の通知音を `MediaPlayer` で再生するようにした(設計は `2026-11-17-android-haptic-ogg-design.md`)。Rust から Kotlin へは、音声のバイト列を base64 の文字列にして、JNI(JSON)で渡している(`tauri-plugin-haptics` の `Haptics::play_haptic_audio` → `HapticsPlugin.kt` の `playHapticAudio`)。Tauri の `runCommand` はメインスレッドで動くので、引数の JSON の取り込みと base64 のデコードがメインスレッドで行われる。

## 計測結果(Issue #652 のコメントに記載)

Pixel 8 Pro(120Hz)、デバッグ版 0.14.0 の実機で、`play_notify_sound` を呼んだときの最大フレーム時間を、各サイズ 5 回測った。

| ogg サイズ | 最大フレーム時間 |
|---|---|
| 5KB(基準) | 約 22ms |
| 230KB | 約 40ms |
| 1MB | 約 105ms |
| 2.5MB | 約 213ms |
| 5.1MB(上限 `MAX_NOTIFY_SOUND_BYTES` = 5MiB の手前) | 約 435ms(Choreographer の `Skipped frames` も出た) |

- 停止はサイズにほぼ比例する(約 85ms/MB)。通知のたびに起きる。
- 触覚タグなしの同サイズのランダムなバイト列(Rust で base64 デコードされるだけで、Kotlin には届かない)は、最大 33ms で基準と同じだった。原因は、JS から Rust への受け渡しではなく、Kotlin 側(JNI の JSON 取り込み + base64 デコード + 再生開始)にある。
- JSON の取り込みと base64 のデコードの内訳は未計測。

## 決定事項

- Rust がバイト列をキャッシュ用のファイルに書き、Kotlin にはパスだけを渡す。JSON も base64 も、バイト列に触れなくなる。
- base64 のデコードだけを別スレッドに移す案は採らない。JSON の取り込みが残り、内訳が分からないので効果を保証できない。
- `content://` や FileProvider で渡す案は採らない(自分のキャッシュ内のファイルには過剰)。
- `setDataSource(パス / FileDescriptor)` は使わない。`2026-11-17` の spec に、Context の無い確認環境で NullPointerException になった記録があるため。実績のある `MediaDataSource` を使い続け、読み出し元だけをメモリからファイルに変える。
- 公開 API `Haptics::play_haptic_audio(&self, data: &[u8], haptics_enabled: bool)` は変えない。ファイルの書き出しはプラグインの内側で行う。`commands/sound.rs` は変更しない。

## 目標 / 非目標

目標:

- 5.1MB の触覚入り ogg でも、通知音の再生で UI スレッドが止まらない(最大フレーム時間が基準の範囲に戻る)。
- 再生の挙動は変えない: 後勝ち、結果を 1 回だけ返す、5 秒の準備タイムアウト、失敗時の beep への代替、触覚のミュート指定(`setHapticChannelsMuted`)、API 28 以下の扱い。

非目標:

- JS から Rust への data URL の受け渡し(計測で停止なしと確認済み)。
- Rust 側の `resolve_audio_bytes`(`async` ワーカー上の base64 デコード)。
- デスクトップ(`desktop.rs` は変更しない)、OS 通知、触覚なしの音の経路(rodio)。

## 構成

### 全体の流れ

```
Rust play_notify_sound → play_haptic_audio(app, state, bytes)        ← 変更なし
  └─ spawn_blocking: Haptics::play_haptic_audio(&bytes, haptics_enabled)   ← シグネチャ変更なし
       ├─ haptic_cache::store(dir, bytes) → <cache>/haptic-audio/<sha256>.ogg   ← 新規(プラグイン内)
       └─ run_mobile_plugin("playHapticAudio", { path, hapticsEnabled })        ← data → path
            └─ Kotlin: パスを検証 → HapticAudioPlayer.play(File, ...) → FileDataSource で再生
```

### Rust(`tauri-plugin-haptics`)

**`haptic_cache.rs`(新規)**: `std::fs` だけで書く、純粋に近い関数。デスクトップのテストでも動くよう、モジュールは `cfg` で絞らず、デスクトップでは `#[allow(dead_code)]` にする(`PlayHapticAudioRequest` のように `cfg(mobile)` で絞ると、テストが走らない)。

```rust
pub(crate) fn store(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf>
```

1. `dir` を `create_dir_all` する。
2. ファイル名は、`bytes` の SHA-256 の 16 進(小文字)+ `.ogg`。
3. 同名のファイルがあって、長さが `bytes.len()` と等しければ、書き直さずに再利用する。更新時刻を現在に更新する(`File::set_modified`)。更新できないとき(読み取り専用のファイルなど)は、再利用せず書き直す(古い更新時刻のままだと、直後の掃除で追い出されうるため)。
4. なければ、同じディレクトリの一時ファイル(`.<名前>.<pid>.<連番>.tmp`)に書いて `sync_all` し、`rename` で目的の名前にする。書きかけのファイルが再生されることはなく、再利用の長さ検査が、途中で止まった書き込みを拾わない。
5. 新しく書いたときだけ、掃除をする。目的のファイルと、更新時刻が新しい上位 3 件(合計 4 件)を残し、ほかの `.ogg`(古い音)と、60 秒より古い `.tmp`(書き込みが途中で止まった一時ファイル)を消す。新しい `.tmp` は、別の呼び出しが書き込み中かもしれないので残す。`.ogg` / `.tmp` 以外のファイルとサブディレクトリには触らない。消すのに失敗しても、`store` は成功とする(警告ログだけ)。
   - **「最新の 1 つだけ」にしない理由**: 通知の種類ごとに別の音が選ばれている場合、交互に鳴るたびに 5MB を書き直すことになる。また、別の呼び出しが、再生を始める直前のファイルを消す競合が起きうる。件数は固定の定数(`KEEP_FILES = 4`)で、キャッシュ全体は最大で 4 × 5MiB = 20MiB。
6. エラーは `io::Error` で返す。

**`mobile.rs`**: `init` で `app.path().app_cache_dir()` を取り、`<cache>/haptic-audio` を `Haptics` に持たせる(`Haptics(PluginHandle<R>, PathBuf)`)。`play_haptic_audio` は、`haptic_cache::store` でファイルに書いて、`PlayHapticAudioRequest { path, haptics_enabled }` を渡す。`path` は UTF-8 でなければエラー(Android のパスは UTF-8)。

**`models.rs`**: `PlayHapticAudioRequest` の `data: String` を `path: String` に置き換える(ドキュメントコメントも直す)。

**`error.rs`**: `Io(#[from] std::io::Error)` と、パスが取れない・UTF-8 でない場合のエラーを足す。`app_cache_dir()` の失敗は `tauri::Error` なので、`#[from]` で受けるか、メッセージ付きの別の variant にする。

**`Cargo.toml`**: `base64` を外し(プラグインでは使わなくなる)、`sha2 = "0.10"` と `log = "0.4"`(掃除の失敗を警告ログに出す)を足す(どちらも本体の `src-tauri/Cargo.toml` と同じメジャーで、`Cargo.lock` に既にある)。テストは `std` だけで書き、一時ディレクトリには `std::env::temp_dir()` 配下に一意な名前のディレクトリを作る(新しい dev-dependency は足さない)。

**`commands/sound.rs`**: 変更なし。ただし、`spawn_blocking` の中で呼ぶので、ファイルの書き出し(最大 5MB の書き込みと SHA-256)は async ワーカーを塞がない。失敗(`Err`)は既存の beep への代替に落ちる。

### Kotlin

**`HapticsPlugin.kt`**:

- `PlayHapticAudioArgs` を `path: String?` と `hapticsEnabled` にする。`Base64` の import を外す。
- パスを検証する。次の全部を満たさなければ `invoke.reject("invalid audio path")`:
  - `File(path).canonicalFile` が、`activity.cacheDir.canonicalFile` の配下である。
  - その親ディレクトリの名前が `haptic-audio` である。
  - 拡張子が `.ogg` で、通常のファイルとして存在する。
- 検証は防御のためで、パスは Rust の内部からしか届かない(前提は「リスクと未確認事項」)。`app_cache_dir()` が `cacheDir` そのものか、識別子のサブディレクトリが付くかは未確認なので、`cacheDir` との一致ではなく「配下」で見る。

**`HapticAudioPlayer.kt`**:

- `play(data: ByteArray, ...)` を `play(file: File, ...)` にする。
- `BytesDataSource` を `FileDataSource` に置き換える。`RandomAccessFile(file, "r")` を `Session.begin()` の `setDataSource` の前に開く(メインスレッドでの `open` は軽い)。`readAt` は `synchronized` で `seek` + `read` し、終端は `-1`。`getSize()` は `length()`。`close()` で閉じる。
- 失敗時(`begin()` の例外、`release()`)に、`FileDataSource` を確実に閉じる(`MediaDataSource.close()` は `MediaPlayer.release()` が呼ぶが、`setDataSource` の前に失敗した場合は自分で閉じる)。
- 開いたままのハンドルは、Rust 側の掃除でファイルが消えても読み続けられる(Linux のファイルシステム)ので、掃除と再生は競合しない。
- 後勝ち・結果を 1 回だけ返す・タイムアウト・API 28 以下の扱いは、今のまま。

## エラー処理

- 書き込み失敗(容量不足・権限): `play_haptic_audio` が `Err` を返し、`commands/sound.rs` が warn ログを出して beep を鳴らす(今までの失敗時と同じ)。
- Kotlin がファイルを開けない・検証に失敗: `reject` → 同じく beep。
- 壊れた ogg(触覚タグだけある不正なデータ): 今までどおり、`MediaPlayer` のエラーで失敗して beep。キャッシュファイルは残る(次の掃除で消える)。

## テスト

Rust(`haptic_cache.rs` の単体テスト。デスクトップの `cargo test` で動く):

- 書いたファイルの内容が、渡したバイト列と一致する。名前が SHA-256 の 16 進 + `.ogg`。
- 同じバイト列で 2 回呼ぶと、同じパスを返し、2 回目は書き直さない(1 回目のあとで、同じ長さの別の内容にファイルを書き換えておき、2 回目のあとも書き換えた内容のままであることで確認する)。
- 長さの違う同名ファイルは、書き直される。更新時刻を更新できない(読み取り専用の)同名ファイルは、再利用されずに書き直され、更新時刻が新しくなる(Unix のみ)。
- 5 種類の別のバイト列を続けて書くと、4 件までに掃除される。直近のものが残る。
- 古い一時ファイル(`.tmp`)は掃除で消え、新しいものは残る。`.ogg` / `.tmp` 以外のファイルとサブディレクトリは残る。
- 同じバイト列で同時に何度も呼んでも、全部成功し、一時ファイルが残らない。
- ディレクトリが作れない・書き込めない場合は `Err`(読み取り専用のディレクトリなどで)。

Kotlin: 単体テストの基盤がないので、実機で確認する。

実機(Pixel 8 Pro。計測と同じ方法で、`measure.mjs` と同じ手順を再実行する):

- 5.1MB・2.5MB・1MB・230KB の最大フレーム時間が、基準の範囲(約 22〜33ms)に戻る。
- 音と触覚が従来どおり出る(`dumpsys vibrator_manager` の `external` 振動)。ハプティクスを OFF にすると、触覚はミュートで音だけ鳴る。
- 続けて同じ音を鳴らしても、キャッシュファイルが増えず、書き直されない。別の音を挟んでも、4 件までに収まる。
- 後勝ち(再生中に別の音を鳴らすと置き換わる)と、5 秒のタイムアウトの挙動が変わらない。
- 検証に失敗する経路(キャッシュ外のパス)は、Kotlin を直接叩けないので、コードレビューで確認する。

## リスクと未確認事項

- **`app_cache_dir()` の Android での値**: tauri のコードでは `getCacheDir` を使うが、識別子のサブディレクトリが付くかは未確認。Kotlin の検証は「`cacheDir` の配下」で見るので、どちらでも動くはずだが、実機で実際のパスを確認する。
- **Kotlin のコマンドが画面から届かないこと**: 画面から呼べない理由は、`invoke_handler` に登録がないことではなく、ACL である。Tauri はモバイルで、Rust の `invoke_handler` が処理しなかったプラグインのコマンドを Kotlin に転送する(tauri 2.12.7 の `webview/mod.rs`、`plugin::mobile::run_command`)。一方、プラグインのコマンドには ACL の検査が必ずかかり、`build.rs` の `COMMANDS` に `playHapticAudio` が無いので permission が存在せず、`capabilities/` も haptics を許可していない。このため、現状では画面から届かない(コードを読んで確認した。実機で画面から呼ぶ試行はしていない)。将来、haptics の permission を capability に足しても、`playHapticAudio` の permission を作らない限り届かないが、Kotlin 側のパス検証が最後の防御になる。
- **ファイルの書き込み時間**: 5MB の書き込みと SHA-256(数十 ms 程度の見込み)は、`spawn_blocking` のスレッドで行う。計測で確認する。初回だけで、2 回目以降は再利用される。
- **ディスクの使用量**: 最大 20MiB。`cacheDir` なので、OS やユーザーが消してもよい。消えても、次の再生で書き直される。
- **端末依存**: 実機は Pixel 8 Pro だけ。

## 影響を受けるファイル

- `src-tauri/plugins/tauri-plugin-haptics/src/haptic_cache.rs`(新規)
- `src-tauri/plugins/tauri-plugin-haptics/src/{mobile.rs,models.rs,error.rs,lib.rs}`、`Cargo.toml`
- `src-tauri/plugins/tauri-plugin-haptics/android/src/main/java/com/onodai/tsumugi/haptics/{HapticsPlugin.kt,HapticAudioPlayer.kt}`
- `src-tauri/Cargo.lock`(プラグインの依存の変更による)
- `docs/superpowers/specs/2026-11-17-android-haptic-ogg-design.md`(「リスクと未確認事項」の base64 の項を、この spec への参照に直す)
