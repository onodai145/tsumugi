import { describe, expect, it } from "vitest";
import { formatDate, formatDateTime, formatNumber } from "./format";

describe("format", () => {
  const d = new Date(2026, 0, 2, 3, 4, 5);
  it("UI の言語で整形する", () => {
    expect(formatDate(d)).toBe(d.toLocaleDateString("ja"));
    expect(formatDateTime(d)).toBe(d.toLocaleString("ja"));
    expect(formatNumber(1234567)).toBe("1,234,567");
  });
});
