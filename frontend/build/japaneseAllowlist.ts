/// 日本語を直書きしてよいファイル(理由を書く)。`src/` からの相対パス。
export const PERMANENT: Record<string, string> = {
  "lib/speechText.ts": "読み上げる文(読み上げエンジンは日本語専用)",
  "lib/nyaize.ts": "猫化(日本語の加工)",
};

/// まだ文言を移していないファイル。移したら消す。空になったら移行完了。
export const PENDING: string[] = [
  "lib/backgroundFitMode.ts",
  "lib/dbTls.ts",
  "lib/externalUrl.ts",
  "lib/ipc.ts",
  "lib/keymap.ts",
  "lib/licenses.ts",
  "lib/localModel.ts",
  "lib/mediaViewer.svelte.ts",
  "lib/mmlKeys.ts",
  "lib/mmlRender.ts",
  "lib/mmlSampleData.json",
  "lib/mmlUsage.ts",
  "lib/reauthMessage.ts",
  "lib/replyPreview.ts",
  "lib/schedule.ts",
  "lib/scheduledList.ts",
  "lib/soundChoice.ts",
  "lib/speechCore.ts",
  "lib/store.svelte.ts",
  "lib/translateLang.ts",
  "lib/uiScale.ts",
];
