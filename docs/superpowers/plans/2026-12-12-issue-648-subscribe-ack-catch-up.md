# 購読の応答を受けた追いかけ取得(Issue #648)Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 購読が有効になる前に投稿されたノート・通知を、購読の応答 `connected` を受けた追いかけ取得で拾う。

**Architecture:** `connect` に `pong: true` を付け、購読(ソース)ごとに「購読を送る前に決めた起点」を持たせる。`connected` を受けたら、起点より新しい分を今のギャップ埋めの仕組み(`fill_gap` / 通知の補完)で取り直す。今ある取得の流れは変えず、足すだけにする。

**Tech Stack:** Rust(tokio / tokio-tungstenite / wiremock)、Svelte 5 + TypeScript(Vitest)

**Spec:** `docs/superpowers/specs/2026-12-12-issue-648-subscribe-ack-catch-up-design.md`

## Global Constraints

- 今ある取得の流れ(初回取得、起動時・再接続時のギャップ埋め、`reconnect_column` の補完)は変えない。
- 何も `connected` を待たない。時間切れの処理を足さない。
- 起点は `connect` を送る前に決め、その後のライブのノート・通知では動かさない。
- `pong: true` は `connect` の `body`(`channel` / `id` / `params` と同じ階層)に置く。
- コマンドとイベントの定義(生成される TypeScript)は変えない。
- 追いかけ取得と一時保管で拾ったノートは、通知音・デスクトップ通知・読み上げの対象にしない。
- コミットは件名 1 行(Conventional Commits)+ `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`。`--no-verify` は使わない。コミットが失敗したら止めて報告する。
- コミットするのは、各タスクに書いたパスだけ。作業ツリーの `src-tauri/pnpm-lock.yaml` と `packaging/aur/*` は、この作業の前からあるので触らない。
- ビルドとテストは、メモリと並列数を制限して実行する(以降の `cargo` は、すべてこの前置きを付ける):
  `systemd-run --user --scope -q -p MemoryMax=10G -p MemoryHigh=8G env CARGO_BUILD_JOBS=4 cargo ...`
- コミットの前に `cd src-tauri && cargo +stable fmt --all`。

## Review Focus

- サーバーがチャンネルを拒否した・無視した(削除されたアンテナ、2 つ目の `main`): そのソースは今と同じ動きになり、他のソースは追いかける → Task 5 の複数ソースのテスト。
- 追いかけ取得の REST が失敗した(レート制限など): キャッシュは変わらず、そのソースの境界は未確定に戻る → Task 4。
- 追いかけ取得の依頼が待っている間に、カラムが閉じられた・編集された: 何も書かない → Task 4。
- カラムのフィルタで落ちるノートが、追いかけ取得で混ざらない → Task 4。
- タブが出ないままのカラム(`resumeColumn` の失敗)の一時保管が、後で混ざらない → Task 6。

## 前提

ブランチは `test/issue-648-startup-note-loss`。再現テストは未コミットで作業ツリーにあり、Task 0 でコミットする。

Task 1〜4 で足すものは、Task 5 で配線するまで使われない。その間の「未使用」の警告はそのままでよい
(clippy は Task 7 でまとめて通す)。

## File Structure

| ファイル | 役割 |
|---|---|
| `src-tauri/src/stream/catch_up.rs`(新規) | 追いかけ取得の型と判断(起点、深さ、依頼のまとめ、実行中の管理)。I/O なし |
| `src-tauri/src/stream/protocol.rs` | `pong` と `connected` |
| `src-tauri/src/stream/connection.rs` | 起点を購読に持たせ、`connected` で追いかけ取得を起動する |
| `src-tauri/src/commands/column.rs` | 起点を作る。ソースごとの `fill_gap`。追いかけ取得の本体 |
| `src-tauri/src/state.rs` / `src-tauri/src/fence.rs` | 実行中の管理の型。世代の比較 |
| `frontend/src/lib/pendingColumnEvents.ts`(新規) | タブが無いカラム宛てのイベントの一時保管。I/O なし |
| `frontend/src/lib/store.svelte.ts` | 一時保管の配線 |

---

### Task 0: 再現テストをコミットする

**Files:**
- Add: `src-tauri/src/commands/column/startup_race_tests.rs`(作業ツリーにある)
- Modify: `src-tauri/src/commands/column.rs`(`mod startup_race_tests;`、作業ツリーにある)、`src-tauri/src/stream/connection.rs`(`new_for_test_plain_ws`、作業ツリーにある)

- [ ] **Step 1: 2 件のテストを `ignore` にする**

`startup_race_tests.rs` の 2 件のテストの `#[tokio::test(flavor = "multi_thread")]` の下に、それぞれ足す。

```rust
#[ignore = "Issue #648: Task 5 で有効にする"]
```

- [ ] **Step 2: 修正前は失敗することを確認する**

Run: `cd src-tauri && cargo test --lib startup_race_tests -- --ignored`
Expected: 2 件とも FAIL(`n3` が無い)

- [ ] **Step 3: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/commands/column/startup_race_tests.rs src-tauri/src/commands/column.rs \
  src-tauri/src/stream/connection.rs
git commit -m "test: 購読前の投稿の取りこぼしを再現するテストを追加 (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 1: 追いかけ取得の型と判断

**Files:**
- Create: `src-tauri/src/stream/catch_up.rs`
- Modify: `src-tauri/src/stream/mod.rs`、`src-tauri/src/fence.rs`(`Epoch`)

**Interfaces:**
- Consumes: `crate::fence::Epoch`
- Produces:
  - `Anchor { newest_id: String, fresh: bool }`、`Anchor::fresh(id)`、`Anchor::restored(id)`、`Anchor::merge(self, other) -> Anchor`
  - `enum Depth { Skip, OnePage, Configured(u32) }`、`depth(gap_limit: i32, anchor: &Anchor) -> Depth`
  - `CatchUpSeed { source_index: usize, epoch: Epoch }`、`CatchUpSeed::new(source_index, epoch, Option<Anchor>)`、`take(&mut self) -> Option<Anchor>`、`rearm(&mut self, current_newest: Option<String>)`
  - `CatchUpRequest { epoch: Epoch, anchors: BTreeMap<usize, Anchor> }`、`CatchUpRequest::single(epoch, source_index, anchor)`
  - `InFlight`(`Default`)、`try_start(&mut self, column_id) -> bool`、`start_or_queue(&mut self, column_id, request) -> Option<CatchUpRequest>`、`next_or_finish(&mut self, column_id) -> Option<CatchUpRequest>`、`abort(&mut self, column_id)`
  - `Epoch::same_column_generation(&self, other: &Epoch) -> bool`

- [ ] **Step 1: 型の骨格とテストを書く**

`src-tauri/src/stream/mod.rs` に `pub mod catch_up;` を足す。`src-tauri/src/stream/catch_up.rs` を作る。
関数の中身は `todo!()` にする。

```rust
//! 追いかけ取得(Issue #648)の型と判断。I/O を持たない。
//!
//! 購読が有効になる前に投稿されたノートは、REST にもライブにも現れない。購読の応答 `connected` を
//! 受けたら、「購読を送る前に決めた起点」より新しい分を REST で取り直す。

use crate::fence::Epoch;
use std::collections::{BTreeMap, HashMap};

/// 追いかけ取得の起点(ソース 1 つ分)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    /// これより新しいノート(通知)を取る。空文字は「起点なし」(最新から取る)。
    pub newest_id: String,
    /// 今 REST で取得した結果から決まった起点か。`gap_fill_limit` が 0 でも 1 ページ取る。
    pub fresh: bool,
}

impl Anchor {
    pub fn fresh(newest_id: impl Into<String>) -> Self {
        Self {
            newest_id: newest_id.into(),
            fresh: true,
        }
    }

    pub fn restored(newest_id: impl Into<String>) -> Self {
        Self {
            newest_id: newest_id.into(),
            fresh: false,
        }
    }

    /// 同じソースの起点が 2 つになったとき: id は小さい方(空文字が一番小さい)、`fresh` はどちらか。
    pub fn merge(self, other: Anchor) -> Anchor {
        todo!()
    }
}

/// 追いかけ取得で、そのソースをどこまで取るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Skip,
    OnePage,
    /// 設定の「起動時のギャップ埋め」の件数まで。
    Configured(u32),
}

pub fn depth(gap_limit: i32, anchor: &Anchor) -> Depth {
    todo!()
}

/// 購読 1 つが持つ、追いかけ取得の情報。
#[derive(Debug, Clone)]
pub struct CatchUpSeed {
    pub source_index: usize,
    /// 購読を開いた時点のカラムの世代。
    pub epoch: Epoch,
    /// まだ `connected` を受けていない起点。
    pending: Option<Anchor>,
    /// 最後に使った起点。再接続で今の最新が分からないときに使う。
    last: Option<Anchor>,
}

impl CatchUpSeed {
    pub fn new(source_index: usize, epoch: Epoch, anchor: Option<Anchor>) -> Self {
        Self {
            source_index,
            epoch,
            pending: anchor,
            last: None,
        }
    }

    /// `connected` を受けた: 未消費の起点を取り出す。
    pub fn take(&mut self) -> Option<Anchor> {
        todo!()
    }

    /// 再接続で `connect` を送る前: 今の最新(無ければ前回の起点)から決め直し、未消費の起点とまとめる。
    pub fn rearm(&mut self, current_newest: Option<String>) {
        todo!()
    }
}

/// 追いかけ取得の依頼。
#[derive(Debug, Clone)]
pub struct CatchUpRequest {
    pub epoch: Epoch,
    /// ソースの番号 -> 起点。通知カラムは番号 0。
    pub anchors: BTreeMap<usize, Anchor>,
}

impl CatchUpRequest {
    pub fn single(epoch: Epoch, source_index: usize, anchor: Anchor) -> Self {
        Self {
            epoch,
            anchors: BTreeMap::from([(source_index, anchor)]),
        }
    }

    /// 待っている依頼に、後から来た依頼をまとめる。カラムの世代が違えば、後から来た方に置き換える。
    fn merge(&mut self, newer: CatchUpRequest) {
        todo!()
    }
}

/// カラムごとの「補完が実行中か」と、実行中に届いて待っている依頼。
#[derive(Default)]
pub struct InFlight(HashMap<String, Option<CatchUpRequest>>);

impl InFlight {
    /// 今ある再接続時の補完用: 実行中なら `false`(依頼は捨てる)。
    pub fn try_start(&mut self, column_id: &str) -> bool {
        todo!()
    }

    /// 追いかけ取得用: すぐ走れるなら依頼を返す。実行中なら待たせて `None`。
    pub fn start_or_queue(
        &mut self,
        column_id: &str,
        request: CatchUpRequest,
    ) -> Option<CatchUpRequest> {
        todo!()
    }

    /// 1 回分が終わった: 待っている依頼があれば返す(実行中のまま)。無ければ実行中を解く。
    pub fn next_or_finish(&mut self, column_id: &str) -> Option<CatchUpRequest> {
        todo!()
    }

    pub fn abort(&mut self, column_id: &str) {
        self.0.remove(column_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fence::ColumnFence;

    fn epoch() -> Epoch {
        ColumnFence::default().begin("c1")
    }

    fn request(e: &Epoch, source: usize, anchor: Anchor) -> CatchUpRequest {
        CatchUpRequest::single(e.clone(), source, anchor)
    }

    #[test]
    fn merge_takes_the_older_id_and_keeps_fresh() {
        assert_eq!(
            Anchor::restored("n5").merge(Anchor::fresh("n3")),
            Anchor::fresh("n3")
        );
        assert_eq!(
            Anchor::fresh("n3").merge(Anchor::restored("")),
            Anchor::fresh("")
        );
        assert_eq!(
            Anchor::restored("n3").merge(Anchor::restored("n5")),
            Anchor::restored("n3")
        );
    }

    #[test]
    fn depth_follows_the_setting_and_the_origin_of_the_anchor() {
        assert_eq!(depth(200, &Anchor::restored("n1")), Depth::Configured(200));
        assert_eq!(depth(200, &Anchor::fresh("n1")), Depth::Configured(200));
        assert_eq!(depth(200, &Anchor::restored("")), Depth::OnePage);
        assert_eq!(depth(1000, &Anchor::fresh("")), Depth::OnePage);
        assert_eq!(depth(0, &Anchor::fresh("n1")), Depth::OnePage);
        assert_eq!(depth(0, &Anchor::restored("n1")), Depth::Skip);
        assert_eq!(depth(-1, &Anchor::restored("n1")), Depth::Skip);
    }

    #[test]
    fn seed_hands_out_its_anchor_once() {
        let mut seed = CatchUpSeed::new(0, epoch(), Some(Anchor::fresh("n2")));
        assert_eq!(seed.take(), Some(Anchor::fresh("n2")));
        assert_eq!(seed.take(), None);
    }

    #[test]
    fn rearm_uses_the_current_newest_after_the_anchor_was_consumed() {
        let mut seed = CatchUpSeed::new(0, epoch(), Some(Anchor::fresh("n2")));
        seed.take();
        seed.rearm(Some("n9".into()));
        assert_eq!(seed.take(), Some(Anchor::restored("n9")));
    }

    #[test]
    fn rearm_keeps_an_unconsumed_older_anchor() {
        let mut seed = CatchUpSeed::new(0, epoch(), Some(Anchor::fresh("n2")));
        seed.rearm(Some("n9".into()));
        assert_eq!(seed.take(), Some(Anchor::fresh("n2")));
    }

    #[test]
    fn rearm_falls_back_to_the_previous_anchor_when_nothing_is_known() {
        let mut seed = CatchUpSeed::new(0, epoch(), Some(Anchor::fresh("n2")));
        seed.take();
        seed.rearm(None);
        assert_eq!(seed.take(), Some(Anchor::restored("n2")));

        let mut never = CatchUpSeed::new(0, epoch(), None);
        never.rearm(None);
        assert_eq!(never.take(), None);
    }

    #[test]
    fn a_second_request_waits_and_is_merged_per_source() {
        let e = epoch();
        let mut inflight = InFlight::default();
        assert!(inflight
            .start_or_queue("c1", request(&e, 0, Anchor::restored("n1")))
            .is_some());
        assert!(inflight
            .start_or_queue("c1", request(&e, 0, Anchor::restored("n5")))
            .is_none());
        assert!(inflight
            .start_or_queue("c1", request(&e, 1, Anchor::fresh("n7")))
            .is_none());
        assert!(inflight
            .start_or_queue("c1", request(&e, 0, Anchor::restored("n3")))
            .is_none());

        let next = inflight.next_or_finish("c1").unwrap();
        assert_eq!(
            next.anchors,
            BTreeMap::from([(0, Anchor::restored("n3")), (1, Anchor::fresh("n7"))])
        );
        assert!(inflight.next_or_finish("c1").is_none());
        assert!(inflight.try_start("c1"), "実行中が解けている");
    }

    #[test]
    fn try_start_refuses_while_running() {
        let mut inflight = InFlight::default();
        assert!(inflight.try_start("c1"));
        assert!(!inflight.try_start("c1"));
        assert!(inflight.try_start("c2"));
        inflight.abort("c1");
        assert!(inflight.try_start("c1"));
    }

    #[tokio::test]
    async fn a_request_of_a_new_column_generation_replaces_the_queued_one() {
        let fence = ColumnFence::default();
        let old = fence.begin("c1");
        fence.invalidate("c1", || async {}).await;
        let new = fence.begin("c1");
        let mut inflight = InFlight::default();
        assert!(inflight.try_start("c1"));
        inflight.start_or_queue("c1", request(&old, 0, Anchor::restored("n1")));
        inflight.start_or_queue("c1", request(&new, 1, Anchor::fresh("n9")));

        let next = inflight.next_or_finish("c1").unwrap();
        assert_eq!(next.anchors, BTreeMap::from([(1, Anchor::fresh("n9"))]));
    }
}
```

- [ ] **Step 2: テストが失敗することを確認する**

Run: `cd src-tauri && cargo test --lib stream::catch_up`
Expected: FAIL(`not yet implemented`)

- [ ] **Step 3: 実装する**

`src-tauri/src/fence.rs` の `struct Epoch` の直後に足す。

```rust
impl Epoch {
    /// カラムの世代が同じか(境界の世代は見ない)。
    pub fn same_column_generation(&self, other: &Epoch) -> bool {
        self.column == other.column
    }
}
```

`catch_up.rs` の `todo!()` を置き換える。

```rust
    // Anchor::merge
    pub fn merge(self, other: Anchor) -> Anchor {
        Anchor {
            newest_id: self.newest_id.min(other.newest_id),
            fresh: self.fresh || other.fresh,
        }
    }
```

```rust
pub fn depth(gap_limit: i32, anchor: &Anchor) -> Depth {
    match u32::try_from(gap_limit) {
        Ok(limit) if limit > 0 => {
            if anchor.newest_id.is_empty() {
                Depth::OnePage
            } else {
                Depth::Configured(limit)
            }
        }
        _ if anchor.fresh => Depth::OnePage,
        _ => Depth::Skip,
    }
}
```

```rust
    // CatchUpSeed
    pub fn take(&mut self) -> Option<Anchor> {
        let anchor = self.pending.take()?;
        self.last = Some(anchor.clone());
        Some(anchor)
    }

    pub fn rearm(&mut self, current_newest: Option<String>) {
        let recomputed = current_newest.map(Anchor::restored).or_else(|| {
            self.last
                .as_ref()
                .map(|a| Anchor::restored(a.newest_id.clone()))
        });
        self.pending = match (self.pending.take(), recomputed) {
            (Some(a), Some(b)) => Some(a.merge(b)),
            (a, b) => a.or(b),
        };
    }
```

```rust
    // CatchUpRequest
    fn merge(&mut self, newer: CatchUpRequest) {
        if !self.epoch.same_column_generation(&newer.epoch) {
            *self = newer;
            return;
        }
        for (source, anchor) in newer.anchors {
            self.anchors
                .entry(source)
                .and_modify(|current| *current = current.clone().merge(anchor.clone()))
                .or_insert(anchor);
        }
        self.epoch = newer.epoch;
    }
```

```rust
    // InFlight
    pub fn try_start(&mut self, column_id: &str) -> bool {
        if self.0.contains_key(column_id) {
            return false;
        }
        self.0.insert(column_id.to_string(), None);
        true
    }

    pub fn start_or_queue(
        &mut self,
        column_id: &str,
        request: CatchUpRequest,
    ) -> Option<CatchUpRequest> {
        let Some(queued) = self.0.get_mut(column_id) else {
            self.0.insert(column_id.to_string(), None);
            return Some(request);
        };
        match queued {
            Some(current) => current.merge(request),
            None => *queued = Some(request),
        }
        None
    }

    pub fn next_or_finish(&mut self, column_id: &str) -> Option<CatchUpRequest> {
        let next = self.0.get_mut(column_id).and_then(Option::take);
        if next.is_none() {
            self.0.remove(column_id);
        }
        next
    }
```

- [ ] **Step 4: テストが通ることを確認する**

Run: `cd src-tauri && cargo test --lib stream::catch_up`
Expected: PASS(9 件)

- [ ] **Step 5: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/stream/catch_up.rs src-tauri/src/stream/mod.rs src-tauri/src/fence.rs
git commit -m "feat(stream): 追いかけ取得の起点と依頼の型を追加 (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: `pong` と `connected`

**Files:**
- Modify: `src-tauri/src/stream/protocol.rs`、`src-tauri/src/stream/connection.rs`(`handle_text` の `match` に腕を足すだけ)

**Interfaces:**
- Produces: `Incoming::Connected { channel_id: String }`。`protocol::connect` の戻りに `body.pong = true`。

- [ ] **Step 1: テストを書く**

`protocol.rs` の `connect_message_shape` に 1 行足し、テストを 1 つ足す。

```rust
        assert_eq!(v["body"]["pong"], true, "params の中ではなく body に置く");
```

```rust
    #[test]
    fn parses_the_connect_acknowledgement() {
        let text = json!({ "type": "connected", "body": { "id": "sub1" } }).to_string();
        let Incoming::Connected { channel_id } = parse_incoming(&text) else {
            panic!("connected として解釈する");
        };
        assert_eq!(channel_id, "sub1");

        let broken = json!({ "type": "connected", "body": {} }).to_string();
        assert!(matches!(parse_incoming(&broken), Incoming::Other));
    }
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib stream::protocol`
Expected: FAIL(`no variant named Connected`)

- [ ] **Step 3: 実装する**

`connect` の `body` を次にする。

```rust
        "body": { "channel": channel, "id": id, "params": params, "pong": true }
```

`enum Incoming` に足す。

```rust
    /// 購読(`connect` の `pong`)への応答。チャンネルの初期化が終わり、購読が有効になった。
    Connected { channel_id: String },
```

`parse_incoming` の `Some("noteUpdated")` の腕の前に足す。

```rust
        Some("connected") => {
            match v
                .get("body")
                .and_then(|b| b.get("id"))
                .and_then(Value::as_str)
            {
                Some(id) => Incoming::Connected {
                    channel_id: id.to_string(),
                },
                None => Incoming::Other,
            }
        }
```

`connection.rs` の `handle_text` の `Incoming::Other => HandleResult::None,` の前に足す(Task 5 で中身を書く)。

```rust
        Incoming::Connected { .. } => HandleResult::None,
```

- [ ] **Step 4: 通ることを確認する**

Run: `cd src-tauri && cargo test --lib stream::`
Expected: PASS(`reconnect_tests` を含む全部)

- [ ] **Step 5: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/stream/protocol.rs src-tauri/src/stream/connection.rs
git commit -m "feat(stream): 購読に pong を付け、connected を解釈する (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: ソースごとの `fill_gap` と、ソースごとの一番大きい ID

**Files:**
- Modify: `src-tauri/src/commands/column.rs`

**Interfaces:**
- Produces:
  - `struct SourcePlan { newest_known_id: String, max_pages: u32 }`、`fn uniform_plans(sources: usize, newest_known_id: &str) -> Vec<Option<SourcePlan>>`
  - `async fn fill_gap(state, account_id, resolved, plans: &[Option<SourcePlan>], limit: i32) -> Result<GapFillResult>`
  - `async fn publish_gap_fill(app, state, column_id, account_id, use_cache, epoch, gap_result, target_id: Option<String>)`
  - `FilteredFetch.source_newest: Vec<Option<String>>`(`resolved.kinds` と同じ並び)

- [ ] **Step 1: テストを書く**

`column.rs` の末尾の `mod tests`(`command_state` がある方)に足す。

```rust
    #[tokio::test(flavor = "multi_thread")]
    async fn fill_gap_skips_unrequested_sources_and_stops_at_the_page_cap() {
        let mock = MockServer::start().await;
        mount_one_note_page(&mock).await; // 起点 "" には追いつかない
        let state = command_state(&mock);
        let resolved = ResolvedSources {
            kinds: vec![ColumnKind::Home, ColumnKind::Local],
            use_cache: false,
            filter: CompiledFilter::PassAll,
        };
        let plans = vec![
            None,
            Some(SourcePlan {
                newest_known_id: String::new(),
                max_pages: 1,
            }),
        ];

        let result = fill_gap(&state, "acc1", &resolved, &plans, 100)
            .await
            .unwrap();

        let requests = mock.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1, "依頼の無いソースは取らず、1 ページで止める");
        assert_eq!(requests[0].url.path(), "/notes/local-timeline");
        assert!(result.sources[0].reached_target);
        assert!(!result.sources[1].reached_target);
        assert!(!result.all_reached);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetch_reports_the_newest_raw_id_of_each_source() {
        let mock = MockServer::start().await;
        mount_one_note_page(&mock).await;
        let state = command_state(&mock);
        let resolved = ResolvedSources {
            kinds: vec![ColumnKind::Local],
            use_cache: false,
            filter: CompiledFilter::compile(&FilterQuery::Keywords(vec!["zzz".into()])).unwrap(),
        };

        let fetch = fetch_and_filter_multi(&state, "acc1", &resolved, None)
            .await
            .unwrap();

        assert!(fetch.notes.is_empty(), "フィルタで落ちる");
        assert_eq!(
            fetch.source_newest,
            vec![Some("n9".to_string())],
            "起点はフィルタ前の生ページから取る"
        );
    }
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib commands::column::tests::fill_gap_skips`
Expected: コンパイルエラー(`SourcePlan` が無い)

- [ ] **Step 3: 実装する**

`GapSourceState` の定義の前に足す。

```rust
/// `fill_gap` の 1 ソース分の依頼。
#[derive(Debug, Clone, PartialEq, Eq)]
struct SourcePlan {
    /// これ以前の id が現れたら追いついたとみなす。空文字は起点なし。
    newest_known_id: String,
    max_pages: u32,
}

/// 全ソースを同じ起点で取る依頼。
fn uniform_plans(sources: usize, newest_known_id: &str) -> Vec<Option<SourcePlan>> {
    vec![
        Some(SourcePlan {
            newest_known_id: newest_known_id.to_string(),
            max_pages: GAP_FILL_MAX_PAGES,
        });
        sources
    ]
}
```

`fill_gap` を次のように変える。引数の `newest_known_id: &str` を `plans: &[Option<SourcePlan>]` にする。

```rust
    // done / reached_target の初期化を差し替える。依頼の無いソースは「追いついた」扱いにする
    // (境界を落とさないため)。
    let skipped: Vec<bool> = (0..resolved.kinds.len())
        .map(|i| plans.get(i).is_none_or(Option::is_none))
        .collect();
    let mut done: Vec<bool> = skipped.clone();
    let mut reached_target: Vec<bool> = skipped;
    let mut pages: Vec<u32> = vec![0; resolved.kinds.len()];
```

ソースのループの先頭を次にする。

```rust
        for (i, k) in resolved.kinds.iter().enumerate() {
            if done[i] {
                continue;
            }
            let Some(plan) = plans.get(i).and_then(Option::as_ref) else {
                continue;
            };
            if pages[i] >= plan.max_pages {
                done[i] = true;
                continue;
            }
```

`any_fetched = true;` の直後に `pages[i] += 1;` を足し、比較を
`if n.id.as_str() <= plan.newest_known_id.as_str() {` にする。

呼び出し側は 2 か所(下の置き換えのとおり、`uniform_plans` を渡す)。

2 か所にある「書き込み → イベント」を 1 つの関数にまとめる(`commit_gap_fill_writes` の前に置く)。

```rust
/// ギャップ埋め・追いかけ取得の結果を、キャッシュと境界へ書き、画面へ送る。`epoch` が古ければ
/// 何もしない。`target_id` は、打ち切られたときにマーカーが目指す id。
#[allow(clippy::too_many_arguments)]
async fn publish_gap_fill<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    column_id: &str,
    account_id: &str,
    use_cache: bool,
    epoch: &Epoch,
    gap_result: GapFillResult,
    target_id: Option<String>,
) {
    // 打ち切られた(=穴が残りうる)なら境界を引き上げる。収集が0件でも未取得の範囲は残るので、
    // 空判定の前に行う(Issue #432)。取得中に update_column / close_column が走っていた(世代が
    // 古い)なら、何も書かず、イベントも出さない(Issue #446)。
    let attribute_to = crate::attribution::attribution_target(account_id, use_cache);
    if !commit_gap_fill_writes(
        &state.column_fence,
        &state.cache,
        column_id,
        epoch,
        &gap_result,
        attribute_to.as_deref(),
    )
    .await
    {
        return;
    }
    if gap_result.notes.is_empty() {
        return;
    }
    // キャッシュへの書き込みは済んでいる(失敗時は境界を動かしていない。Issue #611)。UI へ出すコピーだけ除去する(Issue #486)。
    let mut gap_notes = gap_result.notes;
    state.strip_muted_replies(account_id, &mut gap_notes);
    let _ = crate::events::ColumnGapFill {
        column_id: column_id.to_string(),
        notes: gap_notes,
        truncated: gap_result.truncated,
        boundary_id: gap_result.boundary_id,
        target_id: if gap_result.truncated {
            target_id
        } else {
            None
        },
    }
    .emit(app);
}
```

`gap_fill_on_reconnect` の `let Ok(gap_result) = fill_gap(` から関数の末尾までを、次に置き換える。

```rust
    let plans = uniform_plans(resolved.kinds.len(), &newest_known_id);
    let Ok(gap_result) =
        fill_gap(&state, &column.account_id, &resolved, &plans, gap_limit).await
    else {
        return;
    };
    publish_gap_fill(
        app,
        &state,
        &column.id,
        &column.account_id,
        resolved.use_cache,
        &epoch,
        gap_result,
        Some(newest_known_id),
    )
    .await;
}
```

`resume_column_core` の `tauri::async_runtime::spawn` の中の、`let gap_result =` から `.emit(&app2);` までを、
次に置き換える(取得がエラーのときに境界を落とす今の動きは変えない)。

```rust
                let plans = uniform_plans(resolved.kinds.len(), &newest_known_id);
                let gap_result = fill_gap(&state, &account_id, &resolved, &plans, gap_limit)
                    .await
                    .unwrap_or(GapFillResult {
                        notes: vec![],
                        truncated: false,
                        boundary_id: None,
                        sources: vec![],
                        all_reached: false,
                        dropped_floor: None,
                    });
                publish_gap_fill(
                    &app2,
                    &state,
                    &column_id,
                    &account_id,
                    resolved.use_cache,
                    &epoch,
                    gap_result,
                    Some(newest_known_id),
                )
                .await;
```

ソースごとの一番大きい ID:

- `struct FilteredFetch` と `struct BackfillPass` に、それぞれ足す。

```rust
    /// `resolved.kinds` と同じ並びの、生ページ(フィルタ前)の一番大きい id。失敗・空は `None`。
    source_newest: Vec<Option<String>>,   // BackfillPass では `newest`
```

- `fetch_backfill_pass`: `let mut newest: Vec<Option<String>> = Vec::with_capacity(resolved.kinds.len());` を
  足し、ループの先頭で `let mut source_newest = None;`、`Ok(raw)` の中で
  `source_newest = raw.iter().map(|n| n.id.clone()).max();`、`outcomes.push(outcome);` の後に
  `newest.push(source_newest);`。戻り値の `BackfillPass` に `newest` を足す。
- `collect_backfill_pages`: `let mut source_newest: Vec<Option<String>> = Vec::new();` を足し、
  `if pass_no == 1 {` の中で `source_newest = pass.newest.clone();`。戻り値の `FilteredFetch` に
  `source_newest` を足す。
- テストにある `BackfillPass { ... }` の構造体リテラル(`bp` を含む 3 か所)に `newest: Vec::new(),` を足す。

- [ ] **Step 4: 通ることを確認する**

Run: `cd src-tauri && cargo test --lib commands::column::tests`
Expected: PASS(既存を含む全部)

- [ ] **Step 5: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/commands/column.rs
git commit -m "refactor(column): ギャップ埋めをソースごとの起点で取れるようにする (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: 実行中の管理と、追いかけ取得の本体

**Files:**
- Modify: `src-tauri/src/state.rs`、`src-tauri/src/commands/column.rs`

**Interfaces:**
- Consumes: Task 1 の `InFlight` / `CatchUpRequest` / `depth` / `Depth` / `Anchor`、Task 3 の `SourcePlan` / `fill_gap` / `publish_gap_fill`
- Produces: `pub(crate) async fn catch_up<R: Runtime>(app: &AppHandle<R>, column_id: &str, request: CatchUpRequest)`

- [ ] **Step 1: テストを書く**

`column.rs` の `mod tests` に足す。

```rust
    use crate::stream::catch_up::{Anchor, CatchUpRequest};

    /// 追いかけ取得がイベントを出せて、`AppState` を引ける mock の App。
    fn app_with_state(state: AppState) -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        tauri_specta::Builder::<tauri::test::MockRuntime>::new()
            .events(tauri_specta::collect_events![
                crate::events::ColumnGapFill,
                crate::events::ColumnNotificationGapFill,
            ])
            .mount_events(&app);
        app.manage(state);
        app
    }

    fn local_column_state(mock: &MockServer, filter: FilterQuery) -> AppState {
        let state = command_state(mock);
        let mut column = command_column("c1", ColumnKind::Local);
        column.filter = filter;
        state.settings.upsert_column(&column).unwrap();
        state
    }

    fn catch_up_request(state: &AppState, anchor: Anchor) -> CatchUpRequest {
        CatchUpRequest::single(state.column_fence.begin("c1"), 0, anchor)
    }

    async fn cached_ids(state: &AppState) -> Vec<String> {
        state
            .cache
            .load_cached("c1", 10)
            .await
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn catch_up_caches_the_notes_newer_than_the_anchor() {
        let mock = MockServer::start().await;
        mount_one_note_page(&mock).await;
        let app = app_with_state(local_column_state(&mock, FilterQuery::Keywords(vec![])));
        let state = app.state::<AppState>();
        let request = catch_up_request(&state, Anchor::restored("n1"));

        catch_up(app.handle(), "c1", request).await;

        assert_eq!(cached_ids(&state).await, ["n9"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn catch_up_applies_the_column_filter() {
        let mock = MockServer::start().await;
        mount_one_note_page(&mock).await; // 本文は "hello"
        let app = app_with_state(local_column_state(
            &mock,
            FilterQuery::Keywords(vec!["zzz".into()]),
        ));
        let state = app.state::<AppState>();
        let request = catch_up_request(&state, Anchor::restored("n1"));

        catch_up(app.handle(), "c1", request).await;

        assert!(cached_ids(&state).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn catch_up_does_nothing_for_a_stale_column_generation() {
        let mock = MockServer::start().await;
        mount_one_note_page(&mock).await;
        let app = app_with_state(local_column_state(&mock, FilterQuery::Keywords(vec![])));
        let state = app.state::<AppState>();
        let request = catch_up_request(&state, Anchor::restored("n1"));
        state.column_fence.invalidate("c1", || async {}).await;

        catch_up(app.handle(), "c1", request).await;

        assert!(mock.received_requests().await.unwrap().is_empty());
        assert!(cached_ids(&state).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failing_catch_up_drops_the_boundary_and_keeps_the_cache() {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(429))
            .mount(&mock)
            .await;
        let app = app_with_state(local_column_state(&mock, FilterQuery::Keywords(vec![])));
        let state = app.state::<AppState>();
        state.cache.cache_notes("c1", &[note("n1", 100)]).await.unwrap();
        state
            .cache
            .replace_fetch_boundaries("c1", &[(0, "n1".to_string())])
            .await
            .unwrap();
        let request = catch_up_request(&state, Anchor::restored("n1"));

        catch_up(app.handle(), "c1", request).await;

        assert_eq!(cached_ids(&state).await, ["n1"]);
        assert!(state
            .cache
            .get_fetch_boundaries("c1")
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn catch_up_waits_while_another_fill_is_running() {
        let mock = MockServer::start().await;
        mount_one_note_page(&mock).await;
        let app = app_with_state(local_column_state(&mock, FilterQuery::Keywords(vec![])));
        let state = app.state::<AppState>();
        assert!(state.gap_fill_in_flight.lock().unwrap().try_start("c1"));
        let request = catch_up_request(&state, Anchor::restored("n1"));

        catch_up(app.handle(), "c1", request).await;

        assert!(mock.received_requests().await.unwrap().is_empty());
        assert!(state
            .gap_fill_in_flight
            .lock()
            .unwrap()
            .next_or_finish("c1")
            .is_some());
    }
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib commands::column::tests::catch_up`
Expected: コンパイルエラー(`catch_up` が無い)

- [ ] **Step 3: 実装する**

`state.rs`: 型と初期化を差し替える(`HashSet` は他のフィールドで使うので、`use` は残す)。

```rust
    /// カラムごとの、ギャップ埋め・追いかけ取得の実行中の管理(Issue #147 / #648)。
    pub gap_fill_in_flight: Mutex<crate::stream::catch_up::InFlight>,
```

```rust
            gap_fill_in_flight: Mutex::new(Default::default()),
```

`column.rs`: `use crate::stream::catch_up::{depth, Anchor, CatchUpRequest, Depth};` を足し
(`Anchor` は Task 5 で使うので、このタスクでは `depth, CatchUpRequest, Depth` でよい)、
`GapFillGuard` を次に置き換える。

```rust
/// カラムごとの補完の「実行中」を持つガード。`finished` にしないまま落ちたら(パニックなど)、
/// 実行中を解く。
struct GapFillGuard<R: Runtime> {
    app: AppHandle<R>,
    column_id: String,
    finished: bool,
}

impl<R: Runtime> Drop for GapFillGuard<R> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        if let Some(state) = self.app.try_state::<AppState>() {
            state
                .gap_fill_in_flight
                .lock()
                .unwrap()
                .abort(&self.column_id);
        }
    }
}

impl<R: Runtime> GapFillGuard<R> {
    fn new(app: &AppHandle<R>, column_id: &str) -> Self {
        Self {
            app: app.clone(),
            column_id: column_id.to_string(),
            finished: false,
        }
    }

    /// 再接続時の補完用。既に実行中なら None(依頼は捨てる)。
    fn try_acquire(app: &AppHandle<R>, state: &AppState, column_id: &str) -> Option<Self> {
        state
            .gap_fill_in_flight
            .lock()
            .unwrap()
            .try_start(column_id)
            .then(|| Self::new(app, column_id))
    }

    /// 追いかけ取得用。実行中なら依頼を待たせて None。
    fn acquire_or_queue(
        app: &AppHandle<R>,
        state: &AppState,
        column_id: &str,
        request: CatchUpRequest,
    ) -> Option<(Self, CatchUpRequest)> {
        let request = state
            .gap_fill_in_flight
            .lock()
            .unwrap()
            .start_or_queue(column_id, request)?;
        Some((Self::new(app, column_id), request))
    }

    fn next_queued(&mut self, state: &AppState) -> Option<CatchUpRequest> {
        let next = state
            .gap_fill_in_flight
            .lock()
            .unwrap()
            .next_or_finish(&self.column_id);
        self.finished = next.is_none();
        next
    }
}

fn gap_fill_limit(state: &AppState) -> i32 {
    state
        .settings
        .load_ui()
        .map(|p| p.gap_fill_limit)
        .unwrap_or(0)
        .max(0)
}

/// 実行中に届いた追いかけ取得の依頼を、なくなるまで走らせる。
async fn run_queued_catch_ups<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    mut guard: GapFillGuard<R>,
) {
    let column_id = guard.column_id.clone();
    while let Some(request) = guard.next_queued(state) {
        catch_up_once(app, state, &column_id, request).await;
    }
}

/// 購読の応答 `connected` を受けたときの追いかけ取得(Issue #648)。
pub(crate) async fn catch_up<R: Runtime>(
    app: &AppHandle<R>,
    column_id: &str,
    request: CatchUpRequest,
) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Some((guard, request)) = GapFillGuard::acquire_or_queue(app, &state, column_id, request)
    else {
        return;
    };
    catch_up_once(app, &state, column_id, request).await;
    run_queued_catch_ups(app, &state, guard).await;
}

/// 依頼を `fill_gap` の計画にする。戻りの 2 つ目は、全ソース合計の件数の上限。
fn catch_up_plans(
    sources: usize,
    gap_limit: i32,
    anchors: &std::collections::BTreeMap<usize, crate::stream::catch_up::Anchor>,
) -> (Vec<Option<SourcePlan>>, i32) {
    let mut configured = 0u32;
    let mut one_pages = 0u32;
    let plans = (0..sources)
        .map(|i| {
            let anchor = anchors.get(&i)?;
            let max_pages = match depth(gap_limit, anchor) {
                Depth::Skip => return None,
                Depth::OnePage => {
                    one_pages += 1;
                    1
                }
                Depth::Configured(limit) => {
                    configured = limit;
                    GAP_FILL_MAX_PAGES
                }
            };
            Some(SourcePlan {
                newest_known_id: anchor.newest_id.clone(),
                max_pages,
            })
        })
        .collect();
    let limit = configured + one_pages * GAP_FILL_PAGE_SIZE;
    (plans, i32::try_from(limit).unwrap_or(i32::MAX))
}

async fn catch_up_once<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    column_id: &str,
    request: CatchUpRequest,
) {
    if !state.column_fence.is_current(column_id, &request.epoch) {
        return;
    }
    let Ok(column) = load_column(state, column_id) else {
        return;
    };
    let gap_limit = gap_fill_limit(state);

    if matches!(column.kind, ColumnKind::Notifications) {
        let Some(anchor) = request.anchors.get(&0) else {
            return;
        };
        let (max_pages, limit) = match depth(gap_limit, anchor) {
            Depth::Skip => return,
            Depth::OnePage => (1, GAP_FILL_PAGE_SIZE),
            Depth::Configured(limit) => (GAP_FILL_MAX_PAGES, limit),
        };
        fill_notifications(app, state, &column, &anchor.newest_id, max_pages, limit).await;
        return;
    }

    let Ok(resolved) =
        resolve_sources(state, &column.account_id, &column.kind, &column.filter).await
    else {
        return;
    };
    let (plans, limit) = catch_up_plans(resolved.kinds.len(), gap_limit, &request.anchors);
    if plans.iter().all(Option::is_none) {
        return;
    }
    let target_id = plans
        .iter()
        .flatten()
        .map(|p| p.newest_known_id.as_str())
        .min()
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let Ok(gap_result) = fill_gap(state, &column.account_id, &resolved, &plans, limit).await else {
        return;
    };
    publish_gap_fill(
        app,
        state,
        &column.id,
        &column.account_id,
        resolved.use_cache,
        &request.epoch,
        gap_result,
        target_id,
    )
    .await;
}
```

今ある `gap_fill_on_reconnect` を、次の 2 つの関数に置き換える。

```rust
/// Stream再接続時のノートギャップ埋め(Issue #147)。起動時(resume_column)と同じ fill_gap を
/// 使い、SQLiteキャッシュの最新ノートidを起点にRESTで遡って補完する。初回接続では呼ばれない
/// 前提（呼び出し判定は stream/connection.rs の is_reconnect 側で行う）。
pub(crate) async fn gap_fill_on_reconnect<R: Runtime>(app: &AppHandle<R>, column_id: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Some(guard) = GapFillGuard::try_acquire(app, &state, column_id) else {
        // 同一カラムの前回ギャップ埋めが実行中(フラッピング再接続対策)。
        return;
    };
    reconnect_gap_fill_once(app, &state, column_id).await;
    run_queued_catch_ups(app, &state, guard).await;
}

async fn reconnect_gap_fill_once<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    column_id: &str,
) {
    let Ok((epoch, column)) = begin_and_load_column(state, column_id) else {
        return;
    };
    if matches!(column.kind, ColumnKind::Notifications) {
        return;
    }
    let Ok(resolved) =
        resolve_sources(state, &column.account_id, &column.kind, &column.filter).await
    else {
        return;
    };
    let Ok(cached) = state.cache.load_cached(&column.id, 1).await else {
        return;
    };
    let Some(newest) = cached.first() else {
        return;
    };
    let newest_known_id = newest.id.clone();
    let gap_limit = gap_fill_limit(state);
    if gap_limit == 0 {
        return;
    }
    let plans = uniform_plans(resolved.kinds.len(), &newest_known_id);
    let Ok(gap_result) =
        fill_gap(state, &column.account_id, &resolved, &plans, gap_limit).await
    else {
        return;
    };
    publish_gap_fill(
        app,
        state,
        &column.id,
        &column.account_id,
        resolved.use_cache,
        &epoch,
        gap_result,
        Some(newest_known_id),
    )
    .await;
}
```

今ある `notification_gap_fill_on_reconnect` を、次の 3 つの関数に置き換える(直前の doc コメントは残す)。

```rust
pub(crate) async fn notification_gap_fill_on_reconnect<R: Runtime>(
    app: &AppHandle<R>,
    column_id: &str,
    last_seen_id: &str,
) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Some(guard) = GapFillGuard::try_acquire(app, &state, column_id) else {
        // 同一カラムの前回ギャップ埋めが実行中(フラッピング再接続対策)。
        return;
    };
    reconnect_notification_fill_once(app, &state, column_id, last_seen_id).await;
    run_queued_catch_ups(app, &state, guard).await;
}

async fn reconnect_notification_fill_once<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    column_id: &str,
    last_seen_id: &str,
) {
    let Ok(column) = load_column(state, column_id) else {
        return;
    };
    let Ok(limit) = u32::try_from(gap_fill_limit(state)) else {
        return;
    };
    if limit == 0 {
        return;
    }
    fill_notifications(app, state, &column, last_seen_id, GAP_FILL_MAX_PAGES, limit).await;
}

/// `anchor_id` より新しい通知を、`max_pages` ページ・`limit` 件まで取って画面へ送る。
async fn fill_notifications<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    column: &Column,
    anchor_id: &str,
    max_pages: u32,
    limit: u32,
) {
    let Ok(client) = state.client_for(&column.account_id) else {
        return;
    };
    let mut collected: Vec<Notification> = Vec::new();
    let mut until_id: Option<String> = None;
    for _ in 0..max_pages {
        if collected.len() >= limit as usize {
            break;
        }
        let Ok(mut page) =
            fetch_notifications(&client, GAP_FILL_PAGE_SIZE, until_id.as_deref()).await
        else {
            break;
        };
        if page.is_empty() {
            break;
        }
        page.sort_by(|a, b| b.id.cmp(&a.id));
        let oldest_this_page = page.last().map(|n| n.id.clone());
        let mut hit_known = false;
        for n in page {
            if n.id.as_str() <= anchor_id {
                hit_known = true;
                continue;
            }
            collected.push(n);
        }
        until_id = oldest_this_page;
        if hit_known {
            break;
        }
    }

    if collected.is_empty() {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    collected.retain(|n| seen.insert(n.id.clone()));
    collected.sort_by(|a, b| b.id.cmp(&a.id));
    collected.truncate(limit as usize);

    let notifications = filter_notifications(state, &column.account_id, collected);
    if notifications.is_empty() {
        return;
    }
    let _ = crate::events::ColumnNotificationGapFill {
        column_id: column.id.clone(),
        notifications,
    }
    .emit(app);
}
```

- [ ] **Step 4: 通ることを確認する**

Run: `cd src-tauri && cargo test --lib commands::column::tests`
Expected: PASS

- [ ] **Step 5: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/commands/column.rs src-tauri/src/state.rs
git commit -m "feat(column): 追いかけ取得の本体と、実行中の依頼の待ち合わせを追加 (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: 配線と、経路ごとのテスト

**Files:**
- Modify: `src-tauri/src/stream/connection.rs`、`src-tauri/src/stream/connection/reconnect_tests.rs`、`src-tauri/src/commands/column.rs`、`src-tauri/src/commands/account.rs:474`
- Test: `src-tauri/src/commands/column/startup_race_tests.rs`(全体を差し替える)

**Interfaces:**
- Consumes: Task 1〜4 のすべて
- Produces:
  - `ConnectionManager::open_channel(..., ctx, catch_up: Option<CatchUpSeed>)`
  - `ConnectionManager::open_notifications(..., initial_last_seen_id, catch_up: Option<CatchUpSeed>)`
  - `open_streams_only(app, state, column, resolved, host, token, epoch: &Epoch, anchors: &[Option<Anchor>])`

- [ ] **Step 1: テストを差し替える**

`startup_race_tests.rs` を次の内容にする。

```rust
//! 起動時の「REST 取得」と「ストリーム購読が有効になる」の間に投稿されたノートの取りこぼし(Issue #648)。
//!
//! 偽の Misskey を立てる。REST(wiremock)と WebSocket は、同じ 1 本のタイムラインを見る。
//! WebSocket は、`connect` を受けても、すぐには購読を有効にしない(本家もチャンネルの初期化が
//! 非同期)。REST が応答するか、`ACTIVATION_DELAY` が過ぎてから、隙間の投稿をして、そのあとで
//! 購読を有効にする。隙間の投稿は購読中の相手がいないので、ライブでは届かない。
//! `connect` に `pong: true` があれば、有効にしたあとで `connected` を返す。

use super::*;
use crate::domain::Account;
use crate::events::{
    ColumnConnectionState, ColumnGapFill, ColumnNote, ColumnNotification, ColumnNotificationGapFill,
};
use crate::stream::ConnectionManager;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::test::{mock_app, MockRuntime};
use tauri_specta::{collect_events, Builder, Event};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// REST が来ないまま、購読を有効にするまでの時間。
const ACTIVATION_DELAY: Duration = Duration::from_secs(1);
/// テストが待つ上限。
const WAIT: Duration = Duration::from_secs(8);
/// 「届かないこと」「呼ばれないこと」を見るときに待つ時間。
const SETTLE: Duration = Duration::from_secs(2);

#[derive(Default, Clone, Copy)]
struct Options {
    /// 通知カラム向け: タイムラインの中身を通知として返す。
    notifications: bool,
    /// 最初の WebSocket 接続を拒否する(経路 3)。
    reject_first: bool,
    /// `connected` を返さないサーバー。
    no_ack: bool,
    /// このチャンネルにだけ `connected` を返さない。
    mute_channel: Option<&'static str>,
    /// 最初の接続は、追いかけ取得の応答が作られた後に切る。切断中に `n5` を投稿する。
    drop_first: bool,
    /// 2 回目以降の接続は、購読を有効にした後、応答の前に `n7` をライブで投稿する。
    live_before_ack_on_reconnect: bool,
    /// この番号(1 始まり)の REST の応答を遅らせる。
    delay_request: Option<usize>,
    /// 最初の接続は、REST がこの回数より多く応答してから購読を有効にする。
    first_baseline: usize,
}

#[derive(Default)]
struct Timeline {
    /// 投稿順(古い順)の id。
    notes: Vec<String>,
    /// 有効になった購読: (sub_id, その接続への送信口)。
    subscribers: Vec<(String, mpsc::UnboundedSender<String>)>,
}

struct Fake {
    options: Options,
    timeline: Mutex<Timeline>,
    /// REST が応答を作った回数。
    served: watch::Sender<usize>,
    /// 有効になった購読の数。
    subscribed: watch::Sender<usize>,
    connections: AtomicUsize,
}

fn created_at(id: &str) -> String {
    // id の順と投稿日時の順を一致させる。
    format!("2026-07-05T12:00:{:0>2}.000Z", id.trim_start_matches('n'))
}

fn note_json(id: &str) -> Value {
    json!({
        "id": id,
        "createdAt": created_at(id),
        "text": "hello",
        "user": { "id": "u2", "username": "alice", "host": null },
        "visibility": "public"
    })
}

impl Fake {
    fn new(existing: &[&str], options: Options) -> Arc<Self> {
        Arc::new(Self {
            options,
            timeline: Mutex::new(Timeline {
                notes: existing.iter().map(|s| s.to_string()).collect(),
                subscribers: vec![],
            }),
            served: watch::channel(0).0,
            subscribed: watch::channel(0).0,
            connections: AtomicUsize::new(0),
        })
    }

    fn item(&self, id: &str) -> Value {
        if self.options.notifications {
            json!({
                "id": id,
                "createdAt": created_at(id),
                "type": "follow",
                "user": { "id": "u2", "username": "alice", "host": null }
            })
        } else {
            note_json(id)
        }
    }

    /// 投稿する。その時点で有効な購読にだけ、ライブで届く。
    fn post(&self, id: &str) {
        let kind = if self.options.notifications {
            "notification"
        } else {
            "note"
        };
        let body = self.item(id);
        let mut t = self.timeline.lock().unwrap();
        t.notes.push(id.to_string());
        for (sub_id, tx) in &t.subscribers {
            let frame = json!({
                "type": "channel",
                "body": { "id": sub_id, "type": kind, "body": body }
            });
            let _ = tx.send(frame.to_string());
        }
    }

    fn post_once(&self, id: &str) {
        let exists = self.timeline.lock().unwrap().notes.iter().any(|n| n == id);
        if !exists {
            self.post(id);
        }
    }

    async fn wait_served_more_than(&self, count: usize) {
        let mut served = self.served.subscribe();
        let _ = tokio::time::timeout(ACTIVATION_DELAY, served.wait_for(|n| *n > count)).await;
    }

    async fn serve_connection(self: Arc<Self>, tcp: TcpStream) {
        let number = self.connections.fetch_add(1, Ordering::SeqCst) + 1;
        let baseline = if number == 1 {
            self.options.first_baseline
        } else {
            *self.served.borrow()
        };
        if self.options.reject_first && number == 1 {
            self.wait_served_more_than(0).await;
            self.post_once("n3");
            return;
        }
        let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
            return;
        };
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        loop {
            tokio::select! {
                out = rx.recv() => {
                    let Some(text) = out else { break };
                    if ws.send(Message::Text(text.into())).await.is_err() { break; }
                }
                msg = ws.next() => {
                    let text = match msg {
                        Some(Ok(Message::Text(t))) => t,
                        Some(Ok(_)) => continue,
                        _ => break,
                    };
                    let v: Value = serde_json::from_str(&text).unwrap();
                    if v["type"] != "connect" {
                        continue;
                    }
                    let sub_id = v["body"]["id"].as_str().unwrap().to_string();
                    let channel = v["body"]["channel"].as_str().unwrap().to_string();
                    self.wait_served_more_than(baseline).await;
                    self.post_once(if number == 1 { "n3" } else { "n6" });
                    self.timeline
                        .lock()
                        .unwrap()
                        .subscribers
                        .push((sub_id.clone(), tx.clone()));
                    if number > 1 && self.options.live_before_ack_on_reconnect {
                        self.post_once("n7");
                    }
                    self.subscribed.send_modify(|n| *n += 1);
                    let served_at_ack = *self.served.borrow();
                    let muted = self.options.mute_channel == Some(channel.as_str());
                    if v["body"]["pong"] == true && !self.options.no_ack && !muted {
                        let ack = json!({ "type": "connected", "body": { "id": sub_id } });
                        let _ = tx.send(ack.to_string());
                    }
                    if self.options.drop_first && number == 1 {
                        while let Ok(text) = rx.try_recv() {
                            let _ = ws.send(Message::Text(text.into())).await;
                        }
                        // 追いかけ取得の応答が作られてから切る。
                        self.wait_served_more_than(served_at_ack).await;
                        self.timeline.lock().unwrap().subscribers.clear();
                        self.post_once("n5");
                        return;
                    }
                }
            }
        }
    }
}

struct TimelineResponder(Arc<Fake>);

impl Respond for TimelineResponder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let until = body["untilId"].as_str();
        let limit = body["limit"].as_u64().unwrap_or(10) as usize;
        let page: Vec<Value> = self
            .0
            .timeline
            .lock()
            .unwrap()
            .notes
            .iter()
            .rev()
            .filter(|id| until.is_none_or(|u| id.as_str() < u))
            .take(limit)
            .map(|id| self.0.item(id))
            .collect();
        // ページを作ったあとで知らせる(この応答に隙間の投稿が入らないようにするため)。
        let mut number = 0;
        self.0.served.send_modify(|n| {
            *n += 1;
            number = *n;
        });
        let response = ResponseTemplate::new(200).set_body_json(page);
        if self.0.options.delay_request == Some(number) {
            response.set_delay(Duration::from_millis(2500))
        } else {
            response
        }
    }
}

struct Harness {
    app: tauri::App<MockRuntime>,
    fake: Arc<Fake>,
    /// 画面へイベントで届いた id。
    events: mpsc::UnboundedReceiver<String>,
    // 落とすと REST のモックが止まる。
    _rest: MockServer,
}

impl Harness {
    /// ローカルタイムラインのカラム `c1` を持つアプリを作る。
    async fn start(existing: &[&str], options: Options) -> Self {
        let kind = if options.notifications {
            ColumnKind::Notifications
        } else {
            ColumnKind::Local
        };
        Self::start_column(existing, options, kind, FilterQuery::Keywords(vec![])).await
    }

    async fn start_column(
        existing: &[&str],
        options: Options,
        kind: ColumnKind,
        filter: FilterQuery,
    ) -> Self {
        let fake = Fake::new(existing, options);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let accepting = fake.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(accepting.clone().serve_connection(tcp));
            }
        });

        let rest = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(TimelineResponder(fake.clone()))
            .mount(&rest)
            .await;

        let mut state = AppState::new_for_test(crate::store::SettingsStore::new_in_memory());
        state.connections = ConnectionManager::new_for_test_plain_ws();
        // `register_test_account` は host が固定なので、偽サーバーの host で登録する。
        state.accounts.lock().unwrap().upsert(Account {
            id: "acc1".into(),
            host: ws_host,
            username: "me".into(),
            user_id: "u1".into(),
            display_name: "Me".into(),
            avatar_url: None,
            instance: None,
            is_cat: false,
            avatar_blurhash: None,
        });
        state.secrets.set("acc1", "token").unwrap();
        state.set_test_api_base(rest.uri());
        state
            .settings
            .upsert_group(&ColumnGroup {
                id: "g1".into(),
                order: 0,
                width: 400,
                auto: false,
            })
            .unwrap();
        state
            .settings
            .upsert_column(&Column {
                id: "c1".into(),
                account_id: "acc1".into(),
                kind,
                order: 0,
                filter,
                notify_sound: false,
                notify_desktop: false,
                notify_sound_choice: String::new(),
                speech: Default::default(),
                group_id: "g1".into(),
                title: None,
            })
            .unwrap();

        let app = mock_app();
        Builder::<MockRuntime>::new()
            .events(collect_events![
                ColumnNote,
                ColumnGapFill,
                ColumnNotification,
                ColumnNotificationGapFill,
                ColumnConnectionState,
            ])
            .mount_events(&app);
        app.manage(state);

        let (tx, events) = mpsc::unbounded_channel();
        let live = tx.clone();
        ColumnNote::listen_any(app.handle(), move |e| {
            let _ = live.send(e.payload.note.id);
        });
        let gap = tx.clone();
        ColumnGapFill::listen_any(app.handle(), move |e| {
            for n in e.payload.notes {
                let _ = gap.send(n.id);
            }
        });
        let notification = tx.clone();
        ColumnNotification::listen_any(app.handle(), move |e| {
            let _ = notification.send(e.payload.notification.id);
        });
        ColumnNotificationGapFill::listen_any(app.handle(), move |e| {
            for n in e.payload.notifications {
                let _ = tx.send(n.id);
            }
        });

        Self {
            app,
            fake,
            events,
            _rest: rest,
        }
    }

    /// キャッシュに `ids` を入れ、`sources` 個のソースの境界を `n1` にする(復元の経路にする)。
    async fn seed_cache(&self, ids: &[&str], sources: u32) {
        let state = self.app.state::<AppState>();
        let notes: Vec<Note> = ids
            .iter()
            .map(|id| {
                serde_json::from_value::<crate::api::normalize::RawNote>(note_json(id))
                    .unwrap()
                    .into()
            })
            .collect();
        state.cache.cache_notes("c1", &notes).await.unwrap();
        let boundaries: Vec<(u32, String)> = (0..sources).map(|i| (i, "n1".to_string())).collect();
        state
            .cache
            .replace_fetch_boundaries("c1", &boundaries)
            .await
            .unwrap();
    }

    fn set_gap_limit(&self, limit: i32) {
        let state = self.app.state::<AppState>();
        let mut ui = state.settings.load_ui().unwrap();
        ui.gap_fill_limit = limit;
        state.settings.save_ui(&ui).unwrap();
    }

    /// `c1` を起動時と同じ経路で開き、戻り値の id を返す。
    async fn open(&self) -> BTreeSet<String> {
        let state = self.app.state::<AppState>();
        let opened = resume_column_core(self.app.handle(), &state, "c1")
            .await
            .unwrap();
        opened
            .notes
            .into_iter()
            .map(|n| n.id)
            .chain(opened.notifications.into_iter().map(|n| n.id))
            .collect()
    }

    /// `wanted` がそろうまで、長くて `wait` の間、イベントで届いた id を足す。
    async fn collect(&mut self, delivered: &mut BTreeSet<String>, wanted: &[&str], wait: Duration) {
        let deadline = tokio::time::Instant::now() + wait;
        while wanted.is_empty() || !wanted.iter().all(|id| delivered.contains(*id)) {
            match tokio::time::timeout_at(deadline, self.events.recv()).await {
                Ok(Some(id)) => {
                    delivered.insert(id);
                }
                _ => break,
            }
        }
    }

    async fn wait_subscribed(&self) {
        let mut subscribed = self.fake.subscribed.subscribe();
        tokio::time::timeout(WAIT, subscribed.wait_for(|n| *n > 0))
            .await
            .expect("購読が有効にならない")
            .unwrap();
    }

    async fn cached(&self) -> BTreeSet<String> {
        self.app
            .state::<AppState>()
            .cache
            .load_cached("c1", 20)
            .await
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect()
    }

    fn requests(&self) -> usize {
        *self.fake.served.borrow()
    }
}

fn assert_has(set: &BTreeSet<String>, ids: &[&str]) {
    for id in ids {
        assert!(set.contains(*id), "{id} が無い: {set:?}");
    }
}

/// 開いて、購読の後に `n4` を投稿し、`n2`〜`n4` が画面とキャッシュに届くことを確かめる。
async fn assert_nothing_missed_on_resume(mut harness: Harness) {
    let mut delivered = harness.open().await;
    harness.wait_subscribed().await;
    harness.fake.post("n4");
    harness
        .collect(&mut delivered, &["n2", "n3", "n4"], WAIT)
        .await;
    assert_has(&delivered, &["n2", "n3", "n4"]);
    // 画面に出ても、キャッシュに無ければ、次の起動でも遡っても出てこない。
    assert_has(&harness.cached().await, &["n3"]);
}

/// 経路1: キャッシュがある起動。購読の依頼とギャップ埋めが並行して走る。
#[tokio::test(flavor = "multi_thread")]
async fn resume_with_cache_does_not_miss_a_note_posted_before_the_subscription_is_live() {
    // n1 は前回までに受信済み。n2 はアプリを閉じていた間の投稿。
    let harness = Harness::start(&["n1", "n2"], Options::default()).await;
    harness.seed_cache(&["n1"], 1).await;
    assert_nothing_missed_on_resume(harness).await;
}

/// 経路2: キャッシュが空の起動。REST で取得し終えてから、購読を開く。
#[tokio::test(flavor = "multi_thread")]
async fn resume_without_cache_does_not_miss_a_note_posted_before_the_subscription_is_live() {
    let harness = Harness::start(&["n1", "n2"], Options::default()).await;
    assert_nothing_missed_on_resume(harness).await;
}

/// 経路3: 最初の接続に失敗する。
#[tokio::test(flavor = "multi_thread")]
async fn notes_posted_before_the_first_successful_connection_are_recovered() {
    let options = Options {
        reject_first: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;

    assert_has(&delivered, &["n2", "n3"]);
}

/// 起点は `connect` を送る前に決める。応答の前に届くライブ(`n7`)で動かさない。
#[tokio::test(flavor = "multi_thread")]
async fn a_live_note_before_the_ack_does_not_move_the_anchor_on_reconnect() {
    let options = Options {
        drop_first: true,
        live_before_ack_on_reconnect: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness
        .collect(&mut delivered, &["n3", "n5", "n6", "n7"], WAIT)
        .await;

    assert_has(&delivered, &["n3", "n5", "n6", "n7"]);
}

/// 追いかけ取得の実行中に切断して繋ぎ直しても、切断中の投稿が落ちない。
#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_while_catching_up_is_queued_not_dropped() {
    let options = Options {
        drop_first: true,
        // 1 件目は起動時のギャップ埋め、2 件目が最初の追いかけ取得。
        delay_request: Some(2),
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness
        .collect(&mut delivered, &["n3", "n5", "n6"], WAIT)
        .await;

    assert_has(&delivered, &["n3", "n5", "n6"]);
}

/// `connected` を返さないサーバーでは、呼び出しが増えず、今と同じ動きになる。
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_never_acks_gets_no_extra_requests() {
    let options = Options {
        no_ack: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness.wait_subscribed().await;
    harness.collect(&mut delivered, &[], SETTLE).await;

    assert_has(&delivered, &["n2"]);
    assert_eq!(harness.requests(), 1, "起動時のギャップ埋めだけ");
}

/// 通知カラム: 初回取得と購読の間の通知。
#[tokio::test(flavor = "multi_thread")]
async fn a_notification_posted_before_the_subscription_is_live_is_recovered() {
    let options = Options {
        notifications: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;

    assert_has(&delivered, &["n1", "n2", "n3"]);
}

/// ギャップ埋めが無効なら、キャッシュからの復元は追いかけない。
#[tokio::test(flavor = "multi_thread")]
async fn with_gap_fill_disabled_a_restored_column_is_not_caught_up() {
    let mut harness = Harness::start(&["n1", "n2"], Options::default()).await;
    harness.seed_cache(&["n1"], 1).await;
    harness.set_gap_limit(0);

    let mut delivered = harness.open().await;
    harness.wait_subscribed().await;
    harness.collect(&mut delivered, &[], SETTLE).await;

    assert_eq!(harness.requests(), 0);
}

/// ギャップ埋めが無効でも、今取得したカラムの隙間は 1 ページ取る。
#[tokio::test(flavor = "multi_thread")]
async fn with_gap_fill_disabled_a_freshly_fetched_column_is_still_caught_up() {
    let mut harness = Harness::start(&["n1", "n2"], Options::default()).await;
    harness.set_gap_limit(0);

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n3"], WAIT).await;

    assert_has(&delivered, &["n3"]);
    // 初回取得は 2 回(20 件に満たないので、2 ページ目も読みに行って空)+ 追いかけの 1 ページ。
    assert_eq!(harness.requests(), 3);
}

/// 複数ソースで片方が応答しなくても、もう片方は追いかける。応答しないソースは取らない。
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_never_acks_does_not_block_the_others() {
    let options = Options {
        mute_channel: Some("homeTimeline"),
        // 起動時のギャップ埋め(2 ソース)が `n3` を含まないようにする。
        first_baseline: 1,
        ..Default::default()
    };
    let mut harness = Harness::start_column(
        &["n1", "n2"],
        options,
        ColumnKind::Tql,
        FilterQuery::Tql("from home, local".into()),
    )
    .await;
    harness.seed_cache(&["n1"], 2).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;

    assert_has(&delivered, &["n2", "n3"]);
    assert_eq!(harness.requests(), 3, "起動時に 2 ソース、追いかけは応答した 1 ソース");
}

/// 1 つ目のソースの追いかけ中に、2 つ目のソースの応答が来ても、捨てない。
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_acks_while_another_is_catching_up_is_queued() {
    let options = Options {
        first_baseline: 1,
        // 1・2 件目が起動時のギャップ埋め、3 件目が最初の追いかけ取得。
        delay_request: Some(3),
        ..Default::default()
    };
    let mut harness = Harness::start_column(
        &["n1", "n2"],
        options,
        ColumnKind::Tql,
        FilterQuery::Tql("from home, local".into()),
    )
    .await;
    harness.seed_cache(&["n1"], 2).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;
    let mut served = harness.fake.served.subscribe();
    let _ = tokio::time::timeout(WAIT, served.wait_for(|n| *n >= 4)).await;

    assert_has(&delivered, &["n2", "n3"]);
    assert_eq!(harness.requests(), 4, "2 ソースとも追いかける");
}
```

`connection.rs` の `new_for_test_plain_ws` は、再接続を速くする。

```rust
    pub(crate) fn new_for_test_plain_ws() -> Self {
        Self::with_config(StreamConfig {
            scheme: "ws",
            backoff_start: Duration::from_millis(50),
            backoff_max: Duration::from_millis(200),
            ..Default::default()
        })
    }
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib startup_race_tests`
Expected: FAIL。`a_server_that_never_acks_...` と `with_gap_fill_disabled_a_restored_column_...` は通り、
残りは「〜が無い」で失敗する。「購読が有効にならない」や呼び出し回数の不一致で失敗する場合は、
テストの仕掛けを先に直す。

- [ ] **Step 3: `connection.rs` を配線する**

`use crate::stream::catch_up::{CatchUpRequest, CatchUpSeed};` を足す。

- `AccountCommand::AddChannel` と `struct ChannelSub` に `catch_up: Option<CatchUpSeed>,` を足す。
- `open_channel` の末尾の引数、`open_notifications` の末尾の引数、`add_channel` の末尾の引数に
  `catch_up: Option<CatchUpSeed>` を足し、`AccountCommand::AddChannel` まで渡す。
  `open_notifications` に `#[allow(clippy::too_many_arguments)]` を足す。
- `connect_and_run` の `AddChannel` の腕で分解して `ChannelSub` に入れる。
- `connect_and_run` の「全チャンネルを（新しい sub_id で）再購読する。」の直前に
  `rearm_catch_up(app, subs).await;` を足し、関数を追加する。

```rust
/// 再購読の前に、追いかけ取得の起点を決め直す(Issue #648)。どの `connect` も送る前にまとめて
/// 決める(送ったあとに届くライブのノートが、起点にならないように)。
async fn rearm_catch_up<R: Runtime>(app: &AppHandle<R>, subs: &mut HashMap<String, ChannelSub>) {
    let mut cached: HashMap<String, Option<String>> = HashMap::new();
    if let Some(state) = app.try_state::<AppState>() {
        for sub in subs.values() {
            if !matches!(sub.mode, StreamMode::Notes { .. }) || cached.contains_key(&sub.column_id)
            {
                continue;
            }
            let newest = state
                .cache
                .load_cached(&sub.column_id, 1)
                .await
                .ok()
                .and_then(|notes| notes.into_iter().next())
                .map(|n| n.id);
            cached.insert(sub.column_id.clone(), newest);
        }
    }
    for sub in subs.values_mut() {
        let current = match sub.mode {
            StreamMode::Notes { .. } => cached.get(&sub.column_id).cloned().flatten(),
            StreamMode::Notifications { .. } => sub.last_seen_notification_id.clone(),
        };
        if let Some(seed) = sub.catch_up.as_mut() {
            seed.rearm(current);
        }
    }
}
```

- `handle_text` の `Incoming::Connected { .. } => HandleResult::None,` を置き換える。

```rust
        Incoming::Connected { channel_id } => {
            // 知らない sub_id(張り替えで置き換わった購読など)は無視する。
            let Some(sub) = sub_index.get(&channel_id).and_then(|key| subs.get_mut(key)) else {
                return HandleResult::None;
            };
            let column_id = sub.column_id.clone();
            let Some(seed) = sub.catch_up.as_mut() else {
                return HandleResult::None;
            };
            if let Some(anchor) = seed.take() {
                let request =
                    CatchUpRequest::single(seed.epoch.clone(), seed.source_index, anchor);
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    crate::commands::column::catch_up(&app, &column_id, request).await;
                });
            }
            HandleResult::None
        }
```

`reconnect_tests.rs`: 2 つの `AccountCommand::AddChannel` と `ChannelSub` のリテラルに `catch_up: None,` を、
すべての `open_notifications(` の呼び出しに末尾の引数 `None` を足す。`commands/account.rs:474` の
`open_notifications(` にも `None` を足す。

- [ ] **Step 4: `column.rs` で起点を作って渡す**

`use` に `Anchor`(`crate::stream::catch_up::Anchor`)と `CatchUpSeed` を足す。

`open_streams_only`:

```rust
#[allow(clippy::too_many_arguments)]
fn open_streams_only<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    column: &Column,
    resolved: &ResolvedSources,
    host: String,
    token: String,
    epoch: &Epoch,
    anchors: &[Option<Anchor>],
) {
    for (i, k) in resolved.kinds.iter().enumerate() {
        if let Some((channel, params)) = k.stream_request() {
            state.connections.open_channel(
                app.clone(),
                format!("{}#{}", column.id, i),
                column.id.clone(),
                column.account_id.clone(),
                host.clone(),
                token.clone(),
                channel,
                params,
                resolved.filter.clone(),
                state.eval_context(),
                Some(CatchUpSeed::new(
                    i,
                    epoch.clone(),
                    anchors.get(i).cloned().flatten(),
                )),
            );
        }
    }
}
```

`commit_initial_fetch`(`commit_initial_writes` の呼び出しの前):

```rust
    // 起点は、今取得した生ページの一番大きい id(Issue #648)。失敗・空のソースは起点なし。
    let anchors: Vec<Option<Anchor>> = (0..resolved.kinds.len())
        .map(|i| {
            let newest = fetch.source_newest.get(i).cloned().flatten();
            Some(Anchor::fresh(newest.unwrap_or_default()))
        })
        .collect();
```

クロージャは `|| open_streams_only(app, state, column, resolved, host, token, epoch, &anchors),`。

`resume_column_core` のキャッシュがある経路:

```rust
        let anchors = vec![Some(Anchor::restored(newest_known_id.clone())); resolved.kinds.len()];
        open_streams_only(app, state, &column, &resolved, host, token, &epoch, &anchors);
```

`reconnect_column_with`(`stalled_mark` を作った後):

```rust
    let cached_newest = if is_notif {
        None
    } else {
        state
            .cache
            .load_cached(&column.id, 1)
            .await
            .ok()
            .and_then(|notes| notes.into_iter().next())
            .map(|n| n.id)
    };
    let anchors = vec![
        cached_newest.map(Anchor::restored);
        resolved_ref.map_or(0, |r| r.kinds.len())
    ];
```

クロージャの中は、通知が次の形、ノートが
`Some(r) => open_streams_only(app, state, column, r, host, token, epoch, &anchors),`。

```rust
                None => state.connections.open_notifications(
                    app.clone(),
                    column.id.clone(),
                    column.account_id.clone(),
                    host,
                    token,
                    stalled_mark.clone(),
                    Some(CatchUpSeed::new(
                        0,
                        epoch.clone(),
                        stalled_mark.clone().map(Anchor::restored),
                    )),
                ),
```

`open_stream_and_fetch` の通知の経路:

```rust
        let anchor = Anchor::fresh(initial_last_seen_id.clone().unwrap_or_default());
        state.connections.open_notifications(
            app.clone(),
            column.id.clone(),
            column.account_id.clone(),
            host,
            token,
            initial_last_seen_id,
            Some(CatchUpSeed::new(0, epoch.clone(), Some(anchor))),
        );
```

- [ ] **Step 5: 通ることを確認する**

Run: `cd src-tauri && cargo test --lib startup_race_tests && cargo test --lib`
Expected: 全部 PASS

`startup_race_tests` は時間に依存するので、10 回繰り返して同じ結果になることも確認する。

```bash
cd src-tauri && for i in $(seq 10); do cargo test --lib startup_race_tests 2>&1 | grep 'test result' | sed 's/finished in.*//'; done | sort | uniq -c
```

- [ ] **Step 6: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/stream/connection.rs src-tauri/src/stream/connection/reconnect_tests.rs \
  src-tauri/src/commands/column.rs src-tauri/src/commands/column/startup_race_tests.rs \
  src-tauri/src/commands/account.rs
git commit -m "fix(stream): 購読が有効になる前の投稿を追いかけ取得で拾う (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 6: 画面側の一時保管

**Files:**
- Create: `frontend/src/lib/pendingColumnEvents.ts`、`frontend/src/lib/pendingColumnEvents.test.ts`、`frontend/src/lib/store.pendingEvents.test.ts`
- Modify: `frontend/src/lib/store.svelte.ts`

**Interfaces:**
- Produces: `mergeById(current, incoming)`、`class PendingColumnEvents { constructor(cap); addNotes(columnId, notes, gapMarker?); addNotifications(columnId, items); take(columnId); discard(columnId) }`、`interface GapMarker { boundaryId: string; targetId: string }`

- [ ] **Step 1: テストを書く**

`pendingColumnEvents.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { PendingColumnEvents, mergeById } from "./pendingColumnEvents";

const note = (id: string) => ({ id }) as never;

describe("mergeById", () => {
  it("重複を除き、id の降順に並べる", () => {
    expect(mergeById([{ id: "n2" }], [{ id: "n3" }, { id: "n2" }, { id: "n1" }]).map((x) => x.id)).toEqual([
      "n3",
      "n2",
      "n1",
    ]);
  });
});

describe("PendingColumnEvents", () => {
  it("カラムごとにためて、take で 1 回だけ返す", () => {
    const p = new PendingColumnEvents(10);
    p.addNotes("c1", [note("n1")]);
    p.addNotes("c1", [note("n2")], { boundaryId: "n2", targetId: "n0" });
    p.addNotifications("c1", [note("x1")]);
    const taken = p.take("c1")!;
    expect(taken.notes.map((n) => n.id)).toEqual(["n2", "n1"]);
    expect(taken.notifications.map((n) => n.id)).toEqual(["x1"]);
    expect(taken.gapMarker).toEqual({ boundaryId: "n2", targetId: "n0" });
    expect(p.take("c1")).toBeNull();
  });

  it("件数の上限で、古い方を捨てる", () => {
    const p = new PendingColumnEvents(2);
    p.addNotes("c1", [note("n1"), note("n2"), note("n3")]);
    expect(p.take("c1")!.notes.map((n) => n.id)).toEqual(["n3", "n2"]);
  });

  it("discard で捨てる", () => {
    const p = new PendingColumnEvents(2);
    p.addNotes("c1", [note("n1")]);
    p.discard("c1");
    expect(p.take("c1")).toBeNull();
  });
});
```

`store.pendingEvents.test.ts`:

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Column, Note, OpenedColumn } from "../bindings/tauri.gen";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
const handlers = vi.hoisted(() => new Map<string, (e: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: (e: { payload: unknown }) => void) => {
    handlers.set(name, cb);
    return () => {};
  }),
}));
vi.mock("./uiScale", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./uiScale")>()),
  applyUiScale: vi.fn().mockResolvedValue(undefined),
}));

const { app } = await import("./store.svelte");

const fire = (name: string, payload: unknown) => handlers.get(name)!({ payload });

const account: Account = {
  id: "acc1",
  host: "misskey.test",
  username: "me",
  userId: "u1",
  displayName: "Me",
  avatarUrl: null,
  instance: null,
  isCat: false,
  avatarBlurhash: null,
};

const column: Column = {
  id: "c1",
  accountId: "acc1",
  kind: { type: "home" },
  order: 0,
  filter: { kind: "keywords", value: [] },
  notifySound: true,
  notifyDesktop: true,
  notifySoundChoice: "",
  groupId: "g1",
  title: null,
};

const note = (id: string) =>
  ({ id, createdAt: 0, text: "x", user: { id: "u2", username: "alice", host: null, name: null } }) as unknown as Note;

const opened = (notes: Note[] = []): OpenedColumn => ({
  column,
  group: { id: "g1", order: 0, width: 300, auto: false },
  notes,
  notifications: [],
});

const tab = () => app.groups.flatMap((g) => g.tabs).find((t) => t.id === "c1")!;
const called = (cmd: string) => invokeMock.mock.calls.some(([c]) => c === cmd);

/// `resume_column` の挙動。テストごとに差し替える。
let onResume: () => OpenedColumn;
let onUpdate: () => OpenedColumn;

beforeEach(() => {
  onResume = () => opened();
  onUpdate = () => opened();
  handlers.clear();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (cmd: string) => {
    switch (cmd) {
      case "list_accounts":
        return [account];
      case "accounts_without_token":
        return [];
      case "get_ui_prefs":
        return { ...app.ui };
      case "get_notify":
        return { desktop: true, sound: true };
      case "sync_server_mutes":
        return { blockedUsers: 0, wordRules: 0 };
      case "refresh_instance_meta":
      case "complete_miauth":
        return account;
      case "list_groups":
        return [{ id: "g1", order: 0, width: 300, auto: false }];
      case "load_pane_layout":
        return null;
      case "list_columns":
        return [column];
      case "resume_column":
        return onResume();
      case "update_column":
        return onUpdate();
      default:
        return null;
    }
  });
  app.logs = [];
  app.ui = { ...app.ui, theme: "auto" };
  app.needsLogin = new Set();
});

afterEach(() => {
  app.teardown();
  vi.useRealTimers();
  app.accounts = [];
  app.groups = [];
});

async function boot() {
  vi.useFakeTimers();
  const p = app.boot();
  await vi.advanceTimersByTimeAsync(0);
  await p.catch(() => {});
}

describe("タブが追加される前に届いたイベント(Issue #648)", () => {
  it("ノートとギャップ埋めを、通知せずに反映し、キャプチャする", async () => {
    onResume = () => {
      fire("column-note", { columnId: "c1", note: note("n3") });
      fire("column-gap-fill", {
        columnId: "c1",
        notes: [note("n2")],
        truncated: true,
        boundaryId: "n2",
        targetId: "n1",
      });
      return opened([note("n1")]);
    };

    await boot();

    expect(tab().notes.map((n) => n.id)).toEqual(["n3", "n2", "n1"]);
    expect(tab().gapMarker).toEqual({ boundaryId: "n2", targetId: "n1" });
    expect(invokeMock).toHaveBeenCalledWith("capture_notes", { columnId: "c1", noteIds: ["n3", "n2"] });
    expect(called("play_notify_sound")).toBe(false);
    expect(called("speak_note")).toBe(false);
  });

  it("通知と通知のギャップ埋めも反映する", async () => {
    onResume = () => {
      fire("column-notification", { columnId: "c1", notification: { id: "x2", type: "follow" } });
      fire("column-notification-gap-fill", { columnId: "c1", notifications: [{ id: "x1", type: "follow" }] });
      return opened();
    };

    await boot();

    expect(tab().notifications.map((n) => n.id)).toEqual(["x2", "x1"]);
    expect(called("play_notify_sound")).toBe(false);
  });

  it("resumeColumn が失敗したカラムの保管は、後で開き直しても混ざらない", async () => {
    let calls = 0;
    onResume = () => {
      calls += 1;
      if (calls === 1) {
        fire("column-note", { columnId: "c1", note: note("n9") });
        throw { kind: "unauthorized", message: "no token" };
      }
      return opened([note("n1")]);
    };
    await boot();

    await app.completeAccount("session1");

    expect(tab().notes.map((n) => n.id)).toEqual(["n1"]);
  });
});

describe("updateColumn の実行中に届いたギャップ埋め(Issue #648)", () => {
  it("一覧を差し替えたあとに反映する", async () => {
    await boot();
    onUpdate = () => {
      fire("column-gap-fill", {
        columnId: "c1",
        notes: [note("n5")],
        truncated: false,
        boundaryId: null,
        targetId: null,
      });
      return opened([note("n4")]);
    };

    await app.updateColumn("c1", { type: "local" }, { kind: "keywords", value: [] });

    expect(tab().notes.map((n) => n.id)).toEqual(["n5", "n4"]);
  });
});
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd frontend && npx vitest run src/lib/pendingColumnEvents.test.ts src/lib/store.pendingEvents.test.ts`
Expected: FAIL(モジュールが無い。store の 4 件は一覧にノートが無い)

- [ ] **Step 3: 実装する**

`pendingColumnEvents.ts`:

```ts
// タブがまだ無いカラム(や、一覧を差し替えている最中のカラム)宛てに届いたイベントの一時保管
// (Issue #648)。
import type { Note, Notification } from "../bindings/tauri.gen";

export interface GapMarker {
  boundaryId: string;
  targetId: string;
}

export interface PendingColumn {
  notes: Note[];
  notifications: Notification[];
  gapMarker: GapMarker | null;
}

/// `current` に無いものを足して、id の降順に並べる。
export function mergeById<T extends { id: string }>(current: T[], incoming: T[]): T[] {
  const known = new Set(current.map((x) => x.id));
  const merged = [...current];
  for (const x of incoming) {
    if (known.has(x.id)) continue;
    known.add(x.id);
    merged.push(x);
  }
  return merged.sort((a, b) => (a.id < b.id ? 1 : a.id > b.id ? -1 : 0));
}

export class PendingColumnEvents {
  #columns = new Map<string, PendingColumn>();

  constructor(readonly cap: number) {}

  #entry(columnId: string): PendingColumn {
    let entry = this.#columns.get(columnId);
    if (!entry) {
      entry = { notes: [], notifications: [], gapMarker: null };
      this.#columns.set(columnId, entry);
    }
    return entry;
  }

  addNotes(columnId: string, notes: Note[], gapMarker: GapMarker | null = null) {
    const entry = this.#entry(columnId);
    entry.notes = mergeById(entry.notes, notes).slice(0, this.cap);
    if (gapMarker) entry.gapMarker = gapMarker;
  }

  addNotifications(columnId: string, items: Notification[]) {
    const entry = this.#entry(columnId);
    entry.notifications = mergeById(entry.notifications, items).slice(0, this.cap);
  }

  take(columnId: string): PendingColumn | null {
    const entry = this.#columns.get(columnId) ?? null;
    this.#columns.delete(columnId);
    return entry;
  }

  discard(columnId: string) {
    this.#columns.delete(columnId);
  }
}
```

`store.svelte.ts`:

`import { PendingColumnEvents, mergeById, type GapMarker } from "./pendingColumnEvents";` を足し、
`#connState` の近くにフィールドを足す。

```ts
  // タブがまだ無いカラム宛てに届いたイベントの一時保管(Issue #648)。
  #pending = new PendingColumnEvents(MAX_NOTES);
  // 一覧を差し替えている最中のカラム。ギャップ埋めのイベントは保管して、差し替えの後に反映する。
  #holding = new Set<string>();
```

メソッドを足す(`#insertTab` の近く)。

```ts
  /// ギャップ埋めと一時保管の内容を、通知音・デスクトップ通知・読み上げなしで一覧へ入れる。
  #mergeSilently(tab: TabView, notes: Note[], notifications: Notification[], gapMarker: GapMarker | null) {
    if (notes.length > 0) {
      const known = new Set(tab.notes.map((n) => n.id));
      const fresh = notes.filter((n) => !known.has(n.id));
      tab.notes = mergeById(tab.notes, fresh).slice(0, MAX_NOTES);
      this.#captureInitial(tab.id, fresh);
    }
    if (notifications.length > 0) {
      tab.notifications = mergeById(tab.notifications, notifications).slice(0, MAX_NOTES);
    }
    if (gapMarker) tab.gapMarker = gapMarker;
  }

  #flushPending(columnId: string) {
    const tab = this.#findTab(columnId);
    if (!tab) return;
    const pending = this.#pending.take(columnId);
    if (pending) this.#mergeSilently(tab, pending.notes, pending.notifications, pending.gapMarker);
  }
```

リスナーを変える。

```ts
    // columnNote の先頭
        const tab = this.#findTab(e.payload.columnId);
        if (!tab) {
          this.#pending.addNotes(e.payload.columnId, [e.payload.note]);
          return;
        }
```

```ts
    // columnGapFill の全体
      await events.columnGapFill.listen((e) => {
        const { columnId, notes, truncated, boundaryId, targetId } = e.payload;
        // 打ち切られた(=起点に追いつけなかった)場合のみマーカーをセットする。
        // truncated=false のイベントで既存マーカーを消すことはしない(Issue #148)。
        const marker = truncated && boundaryId && targetId ? { boundaryId, targetId } : null;
        const tab = this.#findTab(columnId);
        if (!tab || this.#holding.has(columnId)) {
          this.#pending.addNotes(columnId, notes, marker);
          return;
        }
        // 1件ずつの新着とは違い、新着通知/通知音は鳴らさない(不在中に溜まったノートで誤爆しないため)。
        this.#mergeSilently(tab, notes, [], marker);
      }),
```

```ts
    // columnNotificationGapFill の全体
      await events.columnNotificationGapFill.listen((e) => {
        const { columnId, notifications } = e.payload;
        const tab = this.#findTab(columnId);
        if (!tab || this.#holding.has(columnId)) {
          this.#pending.addNotifications(columnId, notifications);
          return;
        }
        // ノートのギャップ埋めと同じ理由で、通知音/デスクトップ通知は鳴らさない(Issue #147)。
        this.#mergeSilently(tab, [], notifications, null);
      }),
```

```ts
    // columnNotification の先頭
        const tab = this.#findTab(e.payload.columnId);
        if (!tab) {
          this.#pending.addNotifications(e.payload.columnId, [e.payload.notification]);
          return;
        }
```

- `#insertTab`: `g.tabs = [...g.tabs, tab];` 以降、`return tab;` の前に `this.#flushPending(tab.id);`。
- `boot()` の復元ループの `catch`: `this.#pending.discard(tab.id);`。`#resumeAccountColumns` の内側の
  `catch`: `this.#pending.discard(def.id);`。
- `closeTab`: `this.#connState.delete(tabId);` の近くに `this.#pending.discard(tabId);`。
- `updateColumn`: `commands.updateColumn` を呼ぶ行から関数の末尾までを `try { ... } finally { ... }` で囲む。
  直前に `this.#pending.discard(tabId); this.#holding.add(tabId);`、`finally` で
  `this.#holding.delete(tabId); this.#flushPending(tabId);`。

- [ ] **Step 4: 通ることを確認する**

Run: `cd frontend && pnpm test && pnpm check && pnpm lint`
Expected: 全部成功(終了コード 0 を確認する)

- [ ] **Step 5: コミット**

```bash
git add frontend/src/lib/pendingColumnEvents.ts frontend/src/lib/pendingColumnEvents.test.ts \
  frontend/src/lib/store.pendingEvents.test.ts frontend/src/lib/store.svelte.ts
git commit -m "fix(frontend): タブの追加前に届いたイベントを保管して反映する (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 7: ドキュメントと全体の確認

**Files:**
- Modify: `CLAUDE.md`(`stream/` の項)、`docs/guide/user-guide.md`(「起動時のギャップ埋め」)

- [ ] **Step 1: ドキュメントを直す**

`CLAUDE.md` の `- \`stream/\` — Streaming` の項の末尾に足す。

```markdown
 Misskey does not replay: notes posted before a channel subscription is live are delivered by neither REST nor the stream. `connect` carries `pong: true`, and on the `connected` ack the column is caught up by REST from an anchor fixed **before** the `connect` was sent (`stream/catch_up.rs`, `commands/column.rs` `catch_up`, Issue #648). Keep it additive: nothing may wait for the ack (forks, rejected channels and a second `main` never send one), and a run that arrives while another is running is queued, not dropped. Never re-subscribe a channel after fetching: the `disconnect` + `connect` opens a new gap.
```

`docs/guide/user-guide.md` の設定「データ」の説明で、「起動時のギャップ埋め件数」の直後に足す。

```markdown
（0で無効。無効でも、取得したばかりのカラムについては、取得してから受信を始めるまでの間の投稿を1ページ分まで取り直します）
```

- [ ] **Step 2: 全体を確認する**

```bash
cd src-tauri && cargo test --lib && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings
cd ../frontend && pnpm check && pnpm lint && pnpm test
```

Expected: すべて終了コード 0。

- [ ] **Step 3: コミット**

```bash
git add CLAUDE.md docs/guide/user-guide.md
git commit -m "docs: 購読の応答を受けた追いかけ取得を追記する (#648)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

- [ ] **Step 4: 実機の確認(利用者に依頼するか、相談する)**

自動テストは偽サーバーなので、次は確認できていない。

- 実際の Misskey で `connected` が返り、追いかけ取得が走ること(`cargo tauri dev` で起動し、
  起動中に投稿して欠けないこと)。
- Android で、復帰して再接続したときの挙動。
