import { describe, expect, it } from "vitest";
import type { UiMessage } from "../bindings/tauri.gen";
import { formatError } from "./ipc";

describe("formatError", () => {
  // 移行前に Rust が返していた文面のまま(Issue #782)。
  it.each<[UiMessage, string]>([
    [{ code: "columnSourceUnsupported" }, "このソースはまだ未対応です"],
    [{ code: "columnTqlNeedsFrom" }, "TQLカラムには from 節を含むクエリが必要です"],
    [{ code: "columnNeedsSource" }, "from 節に1つ以上ソースが必要です"],
    [{ code: "columnMentionsUnsupported" }, "mentions ソースは現在未対応です"],
    [{ code: "columnNoValidSource" }, "有効なソースがありません"],
    [{ code: "reportEmpty" }, "通報の内容を入力してください"],
    [{ code: "reportTooLong", max: 2048 }, "通報の内容は2048文字以内にしてください"],
  ])("コードと引数を文言にする: %o", (message, text) => {
    expect(formatError({ kind: "localized", message })).toBe(text);
  });

  it("ほかの種類は今までどおり", () => {
    expect(formatError({ kind: "api", message: "boom" })).toBe("boom");
  });
});
