import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import UrlPreviewCard from "./UrlPreviewCard.svelte";

// UrlPreviewCard は低帯域幅モードの判定で store.svelte.ts を読むため、Tauri ランタイム外でも import できるようスタブする。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const cachedUrlPreviewMock = vi.fn();
const fetchUrlPreviewMock = vi.fn();
vi.mock("../lib/urlPreview", () => ({
  cachedUrlPreview: (url: string) => cachedUrlPreviewMock(url),
  fetchUrlPreview: (url: string) => fetchUrlPreviewMock(url),
  resolvedThumbnailUrl: (thumbnail: string, instanceHost: string | undefined) => {
    if (!instanceHost) return thumbnail;
    try {
      if (new URL(thumbnail).host === instanceHost) return thumbnail;
    } catch {
      // 相対URL等パース不能な場合はそのまま素通しし、下のproxiedImageUrlに委ねる
    }
    return `https://${instanceHost}/proxy/image.webp?${new URLSearchParams({ url: thumbnail, fallback: "1" })}`;
  },
}));

const { app } = await import("../lib/store.svelte");

afterEach(() => {
  cleanup();
  cachedUrlPreviewMock.mockReset();
  fetchUrlPreviewMock.mockReset();
  app.ui = { ...app.ui, lowBandwidth: false };
});

const PREVIEW = {
  url: "https://example.com/a",
  title: "記事タイトル",
  description: "説明文",
  thumbnail: null,
  icon: null,
  sitename: "Example",
  sensitive: false,
  player: null,
};

describe("UrlPreviewCard", () => {
  // Issue #613: Windows / Android ではアプリ本体が http://tauri.localhost で配信される。
  it("offers no playback for a player URL pointing at the app itself", () => {
    cachedUrlPreviewMock.mockReturnValue({
      ...PREVIEW,
      player: { url: "http://tauri.localhost/", width: null, height: null },
    });
    render(UrlPreviewCard, { url: PREVIEW.url, instanceHost: undefined });
    expect(screen.queryByRole("button", { name: "再生" })).toBeNull();
  });

  it("renders nothing while the preview has not been fetched yet", () => {
    cachedUrlPreviewMock.mockReturnValue(undefined);
    fetchUrlPreviewMock.mockReturnValue(new Promise(() => {}));
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(screen.queryByText("記事タイトル")).toBeNull();
  });

  it("renders nothing when the fetch resolves to null", async () => {
    cachedUrlPreviewMock.mockReturnValue(undefined);
    fetchUrlPreviewMock.mockResolvedValue(null);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    await waitFor(() => expect(fetchUrlPreviewMock).toHaveBeenCalled());
    expect(screen.queryByText("記事タイトル")).toBeNull();
  });

  it("renders the cached preview synchronously", () => {
    cachedUrlPreviewMock.mockReturnValue(PREVIEW);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(screen.getByText("記事タイトル")).toBeTruthy();
    expect(screen.getByText("説明文")).toBeTruthy();
    expect(screen.getByText("Example")).toBeTruthy();
  });

  it("blurs a sensitive preview until clicked", async () => {
    const sensitive = { ...PREVIEW, thumbnail: "https://example.com/t.png", sensitive: true };
    cachedUrlPreviewMock.mockReturnValue(sensitive);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    const cover = screen.getByText("閲覧注意");
    expect(document.querySelector("img")).toBeNull();
    cover.click();
    await waitFor(() => expect(document.querySelector("img")).not.toBeNull());
  });

  it("does not embed the iframe until the play button is clicked, and expands from the compact thumbnail into the full-width player layout", async () => {
    const withPlayer = {
      ...PREVIEW,
      thumbnail: "https://example.com/t.png",
      player: { url: "https://example.com/embed", width: 640, height: 360 },
    };
    cachedUrlPreviewMock.mockReturnValue(withPlayer);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(document.querySelector("iframe")).toBeNull();
    // 通常時は横長レイアウト: 小さい固定サイズのサムネイル欄に再生ボタンが乗る
    expect(document.querySelector(".preview-thumb")).not.toBeNull();
    expect(document.querySelector(".preview-media")).toBeNull();
    const playButton = screen.getByRole("button", { name: "再生" });
    playButton.click();
    // 再生後は縦長レイアウトに展開し、小サムネイル欄は無くなる
    await waitFor(() => expect(document.querySelector("iframe")).not.toBeNull());
    const media = document.querySelector(".preview-media") as HTMLElement | null;
    expect(media).not.toBeNull();
    expect(document.querySelector(".preview-thumb")).toBeNull();
    // player.width/height(640x360)を実際のアスペクト比として反映する（固定比率で引き伸ばさない）
    expect(media?.style.aspectRatio).toBe("640 / 360");
  });

  it("keeps sending the origin as Referer to the player iframe even though the app defaults to no-referrer (Issue #411)", async () => {
    cachedUrlPreviewMock.mockReturnValue({
      ...PREVIEW,
      thumbnail: "https://example.com/t.png",
      player: { url: "https://example.com/embed", width: 640, height: 360 },
    });
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    screen.getByRole("button", { name: "再生" }).click();
    await waitFor(() => expect(document.querySelector("iframe")).not.toBeNull());
    // index.html の <meta name="referrer" content="no-referrer"> は全リクエストの既定になるが、
    // 埋め込みプレイヤー(YouTube等はRefererを要求し得る)は従来どおりOriginを送る
    expect(document.querySelector("iframe")?.getAttribute("referrerpolicy")).toBe(
      "strict-origin-when-cross-origin",
    );
  });

  it("falls back to a 16:9 aspect ratio for the expanded player when width/height are missing", async () => {
    const withPlayer = {
      ...PREVIEW,
      thumbnail: "https://example.com/t.png",
      player: { url: "https://example.com/embed", width: null, height: null },
    };
    cachedUrlPreviewMock.mockReturnValue(withPlayer);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    screen.getByRole("button", { name: "再生" }).click();
    await waitFor(() => expect(document.querySelector("iframe")).not.toBeNull());
    const media = document.querySelector(".preview-media") as HTMLElement | null;
    expect(media?.style.aspectRatio).toBe("16 / 9");
  });

  it("uses the fixed height directly (not an aspect ratio) when the player only reports height (e.g. Spotify's width:null oEmbed)", async () => {
    const withPlayer = {
      ...PREVIEW,
      thumbnail: "https://example.com/t.png",
      player: { url: "https://example.com/embed", width: null, height: 152 },
    };
    cachedUrlPreviewMock.mockReturnValue(withPlayer);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    screen.getByRole("button", { name: "再生" }).click();
    await waitFor(() => expect(document.querySelector("iframe")).not.toBeNull());
    const media = document.querySelector(".preview-media") as HTMLElement | null;
    expect(media?.style.height).toBe("152px");
    expect(media?.style.aspectRatio).toBe("");
  });

  // Issue #246: 高さ固定の埋め込み(Spotify等)は、中身も同じ高さ固定。枠がそれより低いと縮小レイアウトに
  // 切り替わり、高いと透明な余白に枠の背景が見える。サムネイル高さの上限や下限で歪めない。
  it.each([152, 352])("renders a fixed-height player (%ipx) at exactly that height, ignoring the thumbnail height cap (Issue #246)", async (height) => {
    const withPlayer = {
      ...PREVIEW,
      thumbnail: "https://example.com/t.png",
      player: { url: "https://example.com/embed", width: null, height },
    };
    cachedUrlPreviewMock.mockReturnValue(withPlayer);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    screen.getByRole("button", { name: "再生" }).click();
    await waitFor(() => expect(document.querySelector("iframe")).not.toBeNull());
    const media = document.querySelector(".preview-media") as HTMLElement;
    expect(media.style.height).toBe(`${height}px`);
    expect(media.style.maxHeight).toBe("none");
  });

  it("does not linkify the card when preview.url has an unsafe scheme", () => {
    const unsafe = { ...PREVIEW, url: "javascript:alert(1)" };
    cachedUrlPreviewMock.mockReturnValue(unsafe);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(screen.getByText("記事タイトル")).toBeTruthy();
    expect(document.querySelector("a")).toBeNull();
  });

  it("proxies the thumbnail through the media proxy when instanceHost is known", () => {
    const withThumb = { ...PREVIEW, thumbnail: "https://remote.example/t.png" };
    cachedUrlPreviewMock.mockReturnValue(withThumb);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: "misskey.example" } });
    const img = document.querySelector("img");
    expect(img?.getAttribute("src")).toBe(
      `https://misskey.example/proxy/image.webp?${new URLSearchParams({ url: "https://remote.example/t.png", fallback: "1" })}`,
    );
  });

  it("leaves the thumbnail as the raw URL when instanceHost is undefined", () => {
    const withThumb = { ...PREVIEW, thumbnail: "https://remote.example/t.png" };
    cachedUrlPreviewMock.mockReturnValue(withThumb);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    const img = document.querySelector("img");
    expect(img?.getAttribute("src")).toBe("https://remote.example/t.png");
  });

  it("does not double-proxy a thumbnail summaly already served through the instance's own proxy (Issue #265)", () => {
    const withThumb = {
      ...PREVIEW,
      thumbnail: "https://misskey.example/proxy/preview.webp?url=https%3A%2F%2Fremote.example%2Ft.png&preview=1",
    };
    cachedUrlPreviewMock.mockReturnValue(withThumb);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: "misskey.example" } });
    const img = document.querySelector("img");
    expect(img?.getAttribute("src")).toBe(withThumb.thumbnail);
  });

  it("does not offer the play button or embed the iframe when preview.player.url has an unsafe scheme", async () => {
    const unsafePlayer = {
      ...PREVIEW,
      thumbnail: "https://example.com/t.png",
      player: { url: "javascript:alert(1)", width: 640, height: 360 },
    };
    cachedUrlPreviewMock.mockReturnValue(unsafePlayer);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(screen.queryByRole("button", { name: "再生" })).toBeNull();
    expect(document.querySelector("iframe")).toBeNull();
  });
});

describe("UrlPreviewCard 低帯域幅モード(Issue #591)", () => {
  it("取得せずボタンだけを出し、押すと取得して表示する", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    cachedUrlPreviewMock.mockReturnValue(undefined);
    fetchUrlPreviewMock.mockResolvedValue(PREVIEW);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });

    expect(fetchUrlPreviewMock).not.toHaveBeenCalled();
    expect(screen.queryByText("記事タイトル")).toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: "プレビューを読み込む" }));
    await waitFor(() => expect(screen.getByText("記事タイトル")).toBeTruthy());
    expect(fetchUrlPreviewMock).toHaveBeenCalledTimes(1);
  });

  it("キャッシュ済みでも、押すまでカードを描画しない", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    cachedUrlPreviewMock.mockReturnValue(PREVIEW);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });

    expect(screen.queryByText("記事タイトル")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "プレビューを読み込む" }));
    expect(screen.getByText("記事タイトル")).toBeTruthy();
    expect(fetchUrlPreviewMock).not.toHaveBeenCalled();
  });

  it("オフなら従来どおり、ボタンなしで取得する", async () => {
    app.ui = { ...app.ui, lowBandwidth: false };
    cachedUrlPreviewMock.mockReturnValue(undefined);
    fetchUrlPreviewMock.mockResolvedValue(PREVIEW);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });

    await waitFor(() => expect(screen.getByText("記事タイトル")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "プレビューを読み込む" })).toBeNull();
  });

  it("ボタンに URL を title として添え、複数あっても見分けられる", () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    cachedUrlPreviewMock.mockReturnValue(undefined);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(screen.getByRole("button", { name: "プレビューを読み込む" }).getAttribute("title")).toBe(
      "https://example.com/a",
    );
  });

  it("押したあと、取得中は「読み込み中…」を出す", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    cachedUrlPreviewMock.mockReturnValue(undefined);
    fetchUrlPreviewMock.mockReturnValue(new Promise(() => {}));
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });

    await fireEvent.click(screen.getByRole("button", { name: "プレビューを読み込む" }));
    await waitFor(() => expect(screen.getByText("読み込み中…")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "プレビューを読み込む" })).toBeNull();
  });

  it("押した結果プレビューが無ければ、黙って消えず「プレビューはありません」を出す", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    cachedUrlPreviewMock.mockReturnValue(undefined);
    fetchUrlPreviewMock.mockResolvedValue(null);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });

    await fireEvent.click(screen.getByRole("button", { name: "プレビューを読み込む" }));
    await waitFor(() => expect(screen.getByText("プレビューはありません")).toBeTruthy());
  });

  it("オフでは、プレビューが無いときに何も出さない(従来どおり)", async () => {
    app.ui = { ...app.ui, lowBandwidth: false };
    cachedUrlPreviewMock.mockReturnValue(null);
    render(UrlPreviewCard, { props: { url: "https://example.com/a", instanceHost: undefined } });
    expect(screen.queryByText("プレビューはありません")).toBeNull();
    expect(screen.queryByText("読み込み中…")).toBeNull();
  });
});
