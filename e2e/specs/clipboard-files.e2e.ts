// 画面の JavaScript が書いたファイル参照を、貼り付けとして読まないことを確かめる(Issue #612)。
// 画面が `file:` の参照をクリップボードに書き、`read_clipboard_files` に読ませる抜け道を、持ち主の確認で塞いでいる。
// Linux(X11)だけ: 他の OS は、持ち主の確認の仕組みが違う(受け入れ確認で見る)。
type ClipProbeWindow = { __clipWrite?: string };

describe("クリップボードのファイル参照", () => {
  before(function (this: Mocha.Context) {
    if (process.platform !== "linux") this.skip();
  });

  it("画面が書いたファイル参照は、貼り付けとして読まれない", async () => {
    await browser.execute(() => {
      const b = document.createElement("button");
      b.id = "clip-probe";
      b.textContent = "probe";
      b.style.cssText = "position:fixed;left:0;top:0;width:200px;height:60px;z-index:99999";
      b.addEventListener("click", () => {
        navigator.clipboard
          .write([new ClipboardItem({ "text/uri-list": new Blob(["file:///etc/hostname"], { type: "text/uri-list" }) })])
          .then(
            () => ((window as unknown as ClipProbeWindow).__clipWrite = "ok"),
            (e: unknown) => ((window as unknown as ClipProbeWindow).__clipWrite = `failed: ${String(e)}`),
          );
      });
      document.body.appendChild(b);
    });
    // WebDriver のクリックは、利用者の操作として扱われる(クリップボードへの書き込みに必要)。
    await (await $("#clip-probe")).click();
    await browser.waitUntil(async () => browser.execute(() => !!(window as unknown as ClipProbeWindow).__clipWrite), {
      timeout: 5000,
      timeoutMsg: "クリップボードへの書き込みが終わらない",
    });
    const written = await browser.execute(() => (window as unknown as ClipProbeWindow).__clipWrite);
    // 書き込みに成功していないと、このテストは何も確かめていないことになる。
    if (written !== "ok") throw new Error(`クリップボードへ書けていない: ${String(written)}`);

    const files = await browser.executeAsync((done: (v: unknown) => void) => {
      (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string) => Promise<unknown> } }).__TAURI_INTERNALS__
        .invoke("read_clipboard_files")
        .then(done, (e: unknown) => done({ error: String(e) }));
    });
    if (JSON.stringify(files) !== "[]") {
      throw new Error(`画面が書いたファイル参照が読まれた: ${JSON.stringify(files)}`);
    }
    await browser.execute(() => document.getElementById("clip-probe")?.remove());
  });
});
