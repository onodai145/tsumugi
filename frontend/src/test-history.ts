/// 戻る操作(jsdom の履歴の移動)が終わるまで待つ。テスト専用。
///
/// jsdom の移動は setTimeout(0) を 2 段重ねる。実時間で待つと、CI でテストのプロセスが止まったときに、
/// popstate より先に待ちが解ける。0ms のタイマーは予約した順に動くので、順に重ねて待てば、
/// 止まっても順序は変わらない。30 段で、移動の中から次の移動を出す形も 15 回まで待てる。
export async function settleHistory(): Promise<void> {
  for (let i = 0; i < 30; i++) await new Promise<void>((r) => setTimeout(r, 0));
}
