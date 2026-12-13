/// 日本語を直書きしてよいファイル(理由を書く)。`src/` からの相対パス。
export const PERMANENT: Record<string, string> = {
  "lib/speechText.ts": "読み上げる文(読み上げエンジンは日本語専用)",
  "lib/nyaize.ts": "猫化(日本語の加工)",
  "lib/translateLang.ts": "翻訳先の言語の名前は、その言語自身の表記で出す(翻訳しない)",
};

/// まだ文言を移していないファイル。移したら消す。空になったら移行完了。
export const PENDING: string[] = [];
