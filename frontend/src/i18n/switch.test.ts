import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { i18n } from "../lib/i18n";
import { setCurrentLocale } from "../lib/locale.svelte";
import LocaleProbe from "./LocaleProbe.svelte";

// 2 つ目の言語はテストの中だけで足す(出荷しない)。
i18n.addResourceBundle("en", "translation", { app_name: "tsumugi (en)" }, true, true);

describe("言語の切替", () => {
  afterEach(() => {
    cleanup();
    setCurrentLocale("ja");
  });

  it("再読み込みせずに、表示中の文言が切り替わる", async () => {
    const { container } = render(LocaleProbe);
    expect(container.textContent).toBe("tsumugi");
    setCurrentLocale("en");
    await tick();
    expect(container.textContent).toBe("tsumugi (en)");
    expect(document.documentElement.lang).toBe("en");
  });
});
