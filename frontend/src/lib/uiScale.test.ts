import { beforeEach, describe, expect, it, vi } from "vitest";

// platform.ts は import 時に @tauri-apps/plugin-os の platform() を呼ぶため、
// Tauri ランタイム外で import が失敗しないよう、isMobilePlatform を差し替え可能にしてスタブする。
const platformMock = vi.hoisted(() => ({ isMobilePlatform: false, isAndroidPlatform: false }));
vi.mock("./platform", () => platformMock);

const setZoomMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ setZoom: setZoomMock }),
}));

const { normalizeUiScale, snapUiScaleToStep, applyUiScale, viewportContentFor, UI_SCALE_MIN, UI_SCALE_MAX, UI_SCALE_DEFAULT } =
  await import("./uiScale");

beforeEach(() => {
  setZoomMock.mockReset();
  setZoomMock.mockResolvedValue(undefined);
  platformMock.isMobilePlatform = false;
  platformMock.isAndroidPlatform = false;
});

describe("normalizeUiScale", () => {
  it("範囲内の整数はそのまま返す", () => {
    expect(normalizeUiScale(100)).toBe(100);
    expect(normalizeUiScale(130)).toBe(130);
    expect(normalizeUiScale(UI_SCALE_MIN)).toBe(50);
    expect(normalizeUiScale(UI_SCALE_MAX)).toBe(200);
  });

  it("範囲外はクランプする", () => {
    expect(normalizeUiScale(0)).toBe(50);
    expect(normalizeUiScale(-30)).toBe(50);
    expect(normalizeUiScale(49)).toBe(50);
    expect(normalizeUiScale(201)).toBe(200);
    expect(normalizeUiScale(1000)).toBe(200);
  });

  it("小数は四捨五入して整数%にする", () => {
    expect(normalizeUiScale(125.4)).toBe(125);
    expect(normalizeUiScale(125.5)).toBe(126);
  });

  it("null/undefined/NaN/Infinity は既定の100にする", () => {
    expect(normalizeUiScale(undefined)).toBe(UI_SCALE_DEFAULT);
    expect(normalizeUiScale(null)).toBe(UI_SCALE_DEFAULT);
    expect(normalizeUiScale(Number.NaN)).toBe(UI_SCALE_DEFAULT);
    expect(normalizeUiScale(Number.POSITIVE_INFINITY)).toBe(UI_SCALE_DEFAULT);
    expect(normalizeUiScale(Number.NEGATIVE_INFINITY)).toBe(UI_SCALE_DEFAULT);
  });
});

describe("snapUiScaleToStep", () => {
  it("スライダーの刻み(5)に乗っている値はそのまま返す", () => {
    expect(snapUiScaleToStep(100)).toBe(100);
    expect(snapUiScaleToStep(50)).toBe(50);
    expect(snapUiScaleToStep(200)).toBe(200);
    expect(snapUiScaleToStep(125)).toBe(125);
    expect(snapUiScaleToStep(55)).toBe(55);
  });

  it("刻みに乗らない値(手編集など)は最寄りの刻みに丸める", () => {
    expect(snapUiScaleToStep(122)).toBe(120);
    expect(snapUiScaleToStep(123)).toBe(125);
    expect(snapUiScaleToStep(127)).toBe(125);
    expect(snapUiScaleToStep(128)).toBe(130);
  });

  it("範囲外・壊れた値は範囲内の刻みか既定100に倒す", () => {
    expect(snapUiScaleToStep(1000)).toBe(200);
    expect(snapUiScaleToStep(0)).toBe(50);
    expect(snapUiScaleToStep(undefined)).toBe(100);
    expect(snapUiScaleToStep(Number.NaN)).toBe(100);
  });
});

describe("applyUiScale", () => {
  it("正規化した倍率(%÷100)で setZoom を呼ぶ", async () => {
    await applyUiScale(150);
    expect(setZoomMock).toHaveBeenCalledTimes(1);
    expect(setZoomMock).toHaveBeenCalledWith(1.5);
  });

  it("範囲外の値でも正規化後の倍率で呼ぶ", async () => {
    await applyUiScale(1000);
    expect(setZoomMock).toHaveBeenCalledWith(2);
    await applyUiScale(undefined);
    expect(setZoomMock).toHaveBeenLastCalledWith(1);
  });

  it("モバイルでは setZoom を呼ばない", async () => {
    platformMock.isMobilePlatform = true;
    await applyUiScale(150);
    expect(setZoomMock).not.toHaveBeenCalled();
  });

  it("setZoom が失敗したら例外をそのまま投げる", async () => {
    setZoomMock.mockRejectedValue(new Error("unsupported"));
    await expect(applyUiScale(150)).rejects.toThrow("unsupported");
  });
});

describe("viewportContentFor", () => {
  it("幅は 基準幅÷倍率 を四捨五入し、倍率を固定する", () => {
    expect(viewportContentFor(150, 412)).toBe(
      "width=275, initial-scale=1.5, minimum-scale=1.5, maximum-scale=1.5, viewport-fit=cover",
    );
    expect(viewportContentFor(80, 412)).toBe(
      "width=515, initial-scale=0.8, minimum-scale=0.8, maximum-scale=0.8, viewport-fit=cover",
    );
    expect(viewportContentFor(60, 412)).toBe(
      "width=687, initial-scale=0.6, minimum-scale=0.6, maximum-scale=0.6, viewport-fit=cover",
    );
    expect(viewportContentFor(200, 412)).toBe(
      "width=206, initial-scale=2, minimum-scale=2, maximum-scale=2, viewport-fit=cover",
    );
  });

  it("範囲外・壊れた値は正規化してから使う(width が NaN や Infinity にならない)", () => {
    expect(viewportContentFor(1000, 412)).toBe(viewportContentFor(200, 412));
    expect(viewportContentFor(0, 412)).toBe(viewportContentFor(50, 412));
    expect(viewportContentFor(undefined, 412)).toBe(
      "width=412, initial-scale=1, minimum-scale=1, maximum-scale=1, viewport-fit=cover",
    );
    expect(viewportContentFor(Number.NaN, 412)).toBe(viewportContentFor(100, 412));
  });
});
