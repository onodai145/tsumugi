# 一括生成と逐次生成の切り替え(比較用) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 内蔵エンジンの読み上げで、一括生成と逐次生成を設定画面から切り替えられるようにする(比較用の一時的な機能)。

**Architecture:** ワーカー(`tts/manager.rs`)の生成開始の1か所で分ける。内蔵で一括のときは `synthesize` を呼び、WAV を断片 1 個として流す。`SpeechEngine` trait とエンジンの実装は変えない。

**Tech Stack:** Rust / tokio、Tauri v2 + tauri-specta、Svelte 5、Vitest。

**Spec:** `docs/superpowers/specs/2026-11-30-speech-batch-compare-design.md`

## Global Constraints

- ブランチは `feat/speech-batch-compare`(`feat/issue-703-streaming-speech` から分岐)。**`main` にはマージしない**。push も PR もしない。
- 設定の既定は `false`(逐次)。外部エンジンの動きは変えない。
- チェックボックスの文言: 「一括生成にする(比較用の一時的な設定)」。説明: 「全部できてから鳴ります。停止した直後の次の読み上げは、作りかけが終わるまで待ちます。」
- 利用ガイドへの記載、カラムごとの切り替え、時間の記録や比較の表示はしない。
- コミットメッセージは件名のみ(本文は書かない。Co-Authored-By の行だけ付ける)。
- `cargo` は `CARGO_BUILD_JOBS=4` と `systemd-run --user --scope -p MemoryMax=8G -p MemoryHigh=7G` を付けて実行する。

## Review Focus

- 切り替える前に作った先読みが、切り替え後の項目に使われないこと。
- 内蔵で一括をオンにした後に外部エンジンへ切り替えても、外部の動きと先読みが変わらないこと。
- 一括の合成が失敗したら、逐次と同じく失敗として数えること。
- 一括の合成中に停止したら、何も鳴らず、成否も数えないこと。
- `batchSynthesis` の無い古い設定や応答を読んでも、画面が `false` として扱い、保存で壊れないこと。

---

### Task 1: 設定の項目とワーカーの分岐

**Files:**
- Modify: `src-tauri/src/domain/speech.rs`(`SpeechSettings` と `Default`)
- Modify: `src-tauri/src/tts/engine.rs`(`send_whole` の切り出し)
- Modify: `src-tauri/src/tts/manager.rs`(`EngineKey`、`Generation::start`、テスト)
- Modify: `frontend/src/bindings/tauri.gen.ts`(生成。手で編集しない)

**Interfaces:**
- Produces: `SpeechSettings.batch_synthesis: bool`(TS では `batchSynthesis?: boolean`)
- Produces: `pub(crate) fn send_whole(wav: Vec<u8>, sink: &ChunkSink)`(`tts/engine.rs`)

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/tts/manager.rs` の `mod tests` を変える。

`Job` に、どちらの呼び出しかを持たせる:

```rust
    /// テストが手で進める生成。
    struct Job {
        text: String,
        /// `synthesize`(一括)で呼ばれた。
        batch: bool,
        sink: ChunkSink,
        finish: oneshot::Sender<crate::error::Result<()>>,
    }
```

一括の呼び出しは、`finish` の結果が `Ok` なら固定の WAV を返す。`ScriptEngine` の `synthesize`(今は `unreachable!`)を置き換える:

```rust
        async fn synthesize(
            &self,
            text: &str,
            _v: &str,
            _p: &SynthParams,
        ) -> crate::error::Result<Vec<u8>> {
            let (finish, done) = oneshot::channel();
            // 一括は送り先を使わない。打ち切りを見張れるように、使わない送り先を持たせる。
            let (sink, _unused) = mpsc::unbounded_channel();
            let _ = self.0.send(Job {
                text: text.into(),
                batch: true,
                sink,
                finish,
            });
            done.await
                .expect("テストが終え方を指定する")
                .map(|()| b"whole".to_vec())
        }
```

`synthesize_stream` の `Job { ... }` に `batch: false,` を足す。`Job::done` の分解は `let Job { sink, finish, .. } = self;` のままでよい。

`Script` に、内蔵・一括の切り替えを足す:

```rust
        fn use_core(&self, batch: bool) {
            let mut s = self.ctx.settings.lock().unwrap();
            s.engine = crate::domain::SpeechEngineKind::VoicevoxCore;
            s.batch_synthesis = batch;
        }
```

テストを足す:

```rust
    #[tokio::test]
    async fn batch_mode_synthesizes_the_whole_utterance_and_plays_after_it_finishes() {
        let mut s = Script::new();
        s.use_core(true);
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        assert!(job.batch, "一括は synthesize を呼ぶ");
        s.quiet().await;
        job.done(Ok(()));
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("whole".into()));
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        assert_eq!(s.statuses(), vec![SpeechStatus::Ok]);
        w.abort();
    }

    #[tokio::test]
    async fn the_core_engine_streams_unless_batch_mode_is_on() {
        let mut s = Script::new();
        s.use_core(false);
        let w = s.run();
        s.enqueue("n1");
        assert!(!s.job().await.batch);
        w.abort();
    }

    #[tokio::test]
    async fn the_external_engine_ignores_batch_mode() {
        let mut s = Script::new();
        s.ctx.settings.lock().unwrap().batch_synthesis = true;
        let w = s.run();
        s.enqueue("n1");
        assert!(!s.job().await.batch);
        w.abort();
    }

    #[tokio::test]
    async fn a_batch_failure_is_counted_and_plays_nothing() {
        let mut s = Script::new();
        s.use_core(true);
        let w = s.run();
        for n in ["n1", "n2", "n3"] {
            s.enqueue(n);
        }
        for _ in 0..3 {
            s.job().await.done(Err(Error::Invalid("boom".into())));
        }
        s.quiet().await;
        assert!(matches!(
            s.statuses().as_slice(),
            [SpeechStatus::Error { .. }]
        ));
        w.abort();
    }

    #[tokio::test]
    async fn stopping_during_batch_synthesis_plays_and_counts_nothing() {
        let mut s = Script::new();
        s.use_core(true);
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        s.mgr.stop_all();
        job.cancelled().await;
        s.quiet().await;
        assert!(s.statuses().is_empty());
        w.abort();
    }

    #[tokio::test]
    async fn switching_the_mode_discards_the_prefetch_made_the_other_way() {
        let mut s = Script::new();
        s.use_core(false);
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        play_first(&mut s).await;
        let stale = s.job().await;
        assert!(!stale.batch);
        s.use_core(true);
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        stale.cancelled().await;
        let again = s.job().await;
        assert_eq!(again.text, "text-n2");
        assert!(again.batch, "新しい方式で作り直す");
        w.abort();
    }
```

`src-tauri/src/domain/speech.rs` の `mod tests` に足す:

```rust
    #[test]
    fn batch_synthesis_defaults_to_off_for_settings_saved_without_it() {
        let s: SpeechSettings = serde_json::from_str("{}").unwrap();
        assert!(!s.batch_synthesis);
        assert!(!SpeechSettings::default().batch_synthesis);
    }
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib tts::manager::tests`
Expected: コンパイルエラー(`SpeechSettings` に `batch_synthesis` が無い)

- [ ] **Step 3: 実装する**

`src-tauri/src/domain/speech.rs` の `SpeechSettings` の末尾に足し、`impl Default` の `Self { .. }` に `batch_synthesis: false,` を足す:

```rust
    /// 内蔵エンジンで一括合成にする(逐次生成と比べるための一時的な設定)。
    #[serde(default)]
    pub batch_synthesis: bool,
```

`src-tauri/src/tts/engine.rs`: 既定の `synthesize_stream` の中身を関数に出す。

```rust
    ) -> Result<()> {
        let wav = self.synthesize(text, voice_id, p).await?;
        send_whole(wav, &sink);
        Ok(())
    }
}

/// 一括で作った WAV を、断片 1 個として送る。
pub(crate) fn send_whole(wav: Vec<u8>, sink: &ChunkSink) {
    let duration = wav_duration(&wav);
    // 受け手がいないのは打ち切りで、エンジンの失敗ではない。
    let _ = sink.send(SpeechChunk {
        audio: AudioData::Wav(wav),
        duration,
        total: duration,
        render_time: None,
    });
}
```

`src-tauri/src/tts/manager.rs`:

```rust
/// エンジンの設定のうち、生成結果や生成の方式が変わるもの。
type EngineKey = (SpeechEngineKind, String, bool);

/// 内蔵エンジンを一括合成で使うか。
fn batch_mode(s: &SpeechSettings) -> bool {
    s.engine == SpeechEngineKind::VoicevoxCore && s.batch_synthesis
}

fn engine_key(s: &SpeechSettings) -> EngineKey {
    (s.engine, s.external_url.clone(), batch_mode(s))
}
```

`Generation::start` の task を差し替える:

```rust
        let batch = batch_mode(settings);
        let task = tokio::spawn(async move {
            if batch {
                // CORE の一括合成は途中で打ち切れない。停止しても、合成は最後まで走る。
                let wav = engine
                    .synthesize(&job.text, &job.voice_id, &job.params)
                    .await?;
                send_whole(wav, &sink);
                Ok(())
            } else {
                engine
                    .synthesize_stream(&job.text, &job.voice_id, &job.params, sink)
                    .await
            }
        });
```

`send_whole` を `use` に足す。

- [ ] **Step 4: 通ることを確認する**

Run: `cd src-tauri && cargo test`
Expected: 失敗 0(`generates_frontend_bindings` が `tauri.gen.ts` を更新する)

Run: `git diff --stat -- frontend/src/bindings/tauri.gen.ts`
Expected: `batchSynthesis` が増えている

Run: `cd src-tauri && cargo +stable fmt --all --check && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`
Expected: 指摘なし

- [ ] **Step 5: コミットする**

```bash
git add src-tauri/src/domain/speech.rs src-tauri/src/tts/engine.rs src-tauri/src/tts/manager.rs frontend/src/bindings/tauri.gen.ts
git commit -m "feat(tts): 内蔵エンジンを一括合成に切り替える設定を足す(比較用)"
```

---

### Task 2: 設定画面のチェックボックス

**Files:**
- Modify: `frontend/src/lib/speechDefaults.ts`
- Modify: `frontend/src/ui/settings/SpeechSection.svelte`
- Test: `frontend/src/lib/speechDefaults.test.ts`, `frontend/src/lib/store.speech.test.ts`, `frontend/src/ui/settings/SpeechSection.test.ts`

**Interfaces:**
- Consumes: Task 1 の `batchSynthesis?: boolean`

- [ ] **Step 1: 失敗するテストを書く**

`speechDefaults.test.ts`: 43 行目付近の期待するキーの一覧を `["batchSynthesis", "defaultVoiceId", "enabled", "engine", "externalUrl", "speedScale", "volume"]` にし、57 行目付近の期待値に `batchSynthesis: false,` を足す。

`store.speech.test.ts`: 31 行目の `saved` に `batchSynthesis: false` を足し、41 行目の期待値に `batchSynthesis: false` を足す。

`SpeechSection.test.ts`: 23 行目の `app.speech` に `batchSynthesis: false` を足し、保存のテストの期待値(`volume: 1,` の後)に `batchSynthesis: false,` を足す。内蔵エンジンの `describe` の中にテストを足す:

```ts
    it("一括生成のチェックは、内蔵を選んだときだけ出て、保存する値に入る", async () => {
      vi.spyOn(commands, "getSpeechCoreInfo").mockResolvedValue(ok(coreInfo()) as never);
      const spy = vi.spyOn(app, "setSpeechSettings").mockResolvedValue(undefined);
      const { getByTestId, queryByTestId, getByText } = render(SpeechSection);
      expect(queryByTestId("speech-batch")).toBeNull();
      await fireEvent.click(getByTestId("speech-engine-core"));
      await fireEvent.click(getByTestId("speech-batch"));
      await fireEvent.click(getByText("保存"));
      await vi.waitFor(() => expect(spy).toHaveBeenCalledWith(expect.objectContaining({ engine: "voicevoxCore", batchSynthesis: true })));
    });

    it("外部エンジンに切り替えて保存しても、一括生成の値は保持する", async () => {
      app.speech = { ...app.speech, batchSynthesis: true };
      const spy = vi.spyOn(app, "setSpeechSettings").mockResolvedValue(undefined);
      const { getByText } = render(SpeechSection);
      await fireEvent.click(getByText("保存"));
      await vi.waitFor(() => expect(spy).toHaveBeenCalledWith(expect.objectContaining({ engine: "external", batchSynthesis: true })));
    });
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd frontend && npx vitest run src/ui/settings/SpeechSection.test.ts src/lib/speechDefaults.test.ts src/lib/store.speech.test.ts`
Expected: FAIL(`speech-batch` が見つからない、期待値に `batchSynthesis` が無い)

- [ ] **Step 3: 実装する**

`speechDefaults.ts`: `DEFAULT_SPEECH_SETTINGS` に `batchSynthesis: false,` を足し、`withSpeechSettingsDefaults` の戻り値に次を足す:

```ts
    batchSynthesis: s?.batchSynthesis ?? DEFAULT_SPEECH_SETTINGS.batchSynthesis,
```

`SpeechSection.svelte`: `let volume = $state(app.speech.volume);` の後に足す:

```ts
  let batchSynthesis = $state(app.speech.batchSynthesis);
```

`save()` の `setSpeechSettings` の引数に `batchSynthesis,` を足す。音量の `<label>` の直後に足す:

```svelte
{#if engine === "voicevoxCore"}
  <label class="mb-1 flex items-center gap-2 text-sm">
    <input type="checkbox" data-testid="speech-batch" bind:checked={batchSynthesis} /> 一括生成にする(比較用の一時的な設定)
  </label>
  <p class="my-1 mb-3 text-xs text-muted-foreground">全部できてから鳴ります。停止した直後の次の読み上げは、作りかけが終わるまで待ちます。</p>
{/if}
```

- [ ] **Step 4: 通ることを確認する**

Run: `cd frontend && pnpm check && pnpm lint && pnpm test`
Expected: エラー 0、失敗 0

- [ ] **Step 5: コミットする**

```bash
git add frontend/src/lib/speechDefaults.ts frontend/src/lib/speechDefaults.test.ts frontend/src/lib/store.speech.test.ts frontend/src/ui/settings/SpeechSection.svelte frontend/src/ui/settings/SpeechSection.test.ts
git commit -m "feat(ui): 一括生成の切り替えを読み上げの設定に足す(比較用)"
```

---

### Task 3: Pixel のデバッグ版に入れて確かめる

**Files:** なし(コードは変えない)

- [ ] **Step 1: デバッグ版をビルドする**

Run(`src-tauri` で実行する。直下から実行すると失敗する):

```bash
JAVA_HOME=/usr/lib/jvm/java-21-openjdk ANDROID_HOME=$HOME/Android/Sdk \
ANDROID_NDK_ROOT=$HOME/Android/Sdk/ndk/27.2.12479018 NDK_HOME=$HOME/Android/Sdk/ndk/27.2.12479018 \
ANDROID_PLATFORM=android-26 CARGO_BUILD_JOBS=3 GRADLE_OPTS=-Dorg.gradle.daemon=false \
systemd-run --user --scope -p MemoryMax=8G -p MemoryHigh=7G -p MemorySwapMax=0 \
cargo tauri android build --debug --apk --target aarch64
```

Expected: 終了コード 0

- [ ] **Step 2: 検査して入れる**

`scripts/check-android-libcxx.sh` と `scripts/check-android-page-size.sh` が `OK:` を出すことを確かめてから、`adb install -r` で入れる(利用者のリリース版には触れない。アンインストールしない)。

Expected: `Success`

- [ ] **Step 3: 両方の方式で鳴ることを確かめる**

利用者に端末のロック解除を頼んでから、計測用スクリプトで両方の方式を流す。読み上げの設定は、終わったら元に戻し、デバッグ版は停止する。

Expected: 逐次は約1秒、一括は生成の完了後に鳴る。聞き比べは利用者が行う。
