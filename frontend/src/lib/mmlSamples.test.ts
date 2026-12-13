import { describe, expect, it } from "vitest";
import { MML_SAMPLES } from "./mmlSamples";

describe("MML_SAMPLES", () => {
  it("サンプルの名前を、呼んだときの言語の文言で返す", () => {
    expect(MML_SAMPLES.map((s) => s.label())).toEqual(["ジングル", "2 トラック", "アルペジオ"]);
  });
});
