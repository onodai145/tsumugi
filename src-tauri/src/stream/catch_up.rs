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
        Anchor {
            newest_id: self.newest_id.min(other.newest_id),
            fresh: self.fresh || other.fresh,
        }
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
        let anchor = self.pending.take()?;
        self.last = Some(anchor.clone());
        Some(anchor)
    }

    /// 再接続で `connect` を送る前: 今の最新(無ければ前回の起点)から決め直し、未消費の起点とまとめる。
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

    /// 待っている依頼に、後から来た依頼をまとめる。カラムの世代が違えば、新しい世代の方を残す
    /// (依頼はタスクごとに届くので、古い世代の依頼が後から来ることがある)。
    fn merge(&mut self, later: CatchUpRequest) {
        if !self.epoch.same_column_generation(&later.epoch) {
            if self.epoch.is_older_column_generation(&later.epoch) {
                *self = later;
            }
            return;
        }
        for (source, anchor) in later.anchors {
            self.anchors
                .entry(source)
                .and_modify(|current| *current = current.clone().merge(anchor.clone()))
                .or_insert(anchor);
        }
        self.epoch = later.epoch;
    }
}

/// カラムごとの「補完が実行中か」と、実行中に届いて待っている依頼。
#[derive(Default)]
pub struct InFlight(HashMap<String, Option<CatchUpRequest>>);

impl InFlight {
    /// 今ある再接続時の補完用: 実行中なら `false`(依頼は捨てる)。
    pub fn try_start(&mut self, column_id: &str) -> bool {
        if self.0.contains_key(column_id) {
            return false;
        }
        self.0.insert(column_id.to_string(), None);
        true
    }

    /// 追いかけ取得用: すぐ走れるなら依頼を返す。実行中なら待たせて `None`。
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

    /// 1 回分が終わった: 待っている依頼があれば返す(実行中のまま)。無ければ実行中を解く。
    pub fn next_or_finish(&mut self, column_id: &str) -> Option<CatchUpRequest> {
        let next = self.0.get_mut(column_id).and_then(Option::take);
        if next.is_none() {
            self.0.remove(column_id);
        }
        next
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

    /// 古い世代の依頼が後から届いても、待っている新しい世代の依頼を置き換えない。
    #[tokio::test]
    async fn an_older_generation_request_does_not_replace_a_newer_queued_one() {
        let fence = ColumnFence::default();
        let old = fence.begin("c1");
        fence.invalidate("c1", || async {}).await;
        let new = fence.begin("c1");
        let mut inflight = InFlight::default();
        assert!(inflight.try_start("c1"));
        inflight.start_or_queue("c1", request(&new, 1, Anchor::fresh("n9")));
        inflight.start_or_queue("c1", request(&old, 0, Anchor::restored("n1")));

        let next = inflight.next_or_finish("c1").unwrap();
        assert_eq!(next.anchors, BTreeMap::from([(1, Anchor::fresh("n9"))]));
    }
}
