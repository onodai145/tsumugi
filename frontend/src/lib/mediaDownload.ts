import { commands, unwrap } from "./ipc";

/// メディアURLを、Rust側の保存ダイアログで選んだ保存先に書き出す(Issue #612)。画面は保存先のパスを持たない。
/// MediaGrid（グリッド内の💾ボタン）とMediaViewer（拡大ビューワーのダウンロードボタン）の両方から使う。
/// 保存先を選ばずに閉じたときは何もしない。
export async function saveMediaToDisk(
  url: string,
  suggestedName: string,
  onError: (e: unknown) => void,
): Promise<void> {
  try {
    await unwrap(commands.saveUrlToFile(url, suggestedName));
  } catch (e) {
    onError(e);
  }
}
