import { describe, expect, it } from "vitest";
import {
  ACTIONS,
  buildKeymap,
  chordProblem,
  defaultKeymap,
  effectiveChord,
  eventToChord,
  hasModifier,
  isModifierOnly,
  isPluginAction,
  isReservedEditChord,
  isTyping,
  parsePluginAction,
  pluginAction,
  prettyChord,
} from "./keymap";

function key(
  k: string,
  mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }> = {},
): KeyboardEvent {
  return new KeyboardEvent("keydown", { key: k, ...mods });
}

describe("eventToChord", () => {
  it("returns a lowercase single key with no modifiers", () => {
    expect(eventToChord(key("J"))).toBe("j");
  });

  it("prefixes modifiers in ctrl/meta/alt/shift order", () => {
    expect(eventToChord(key("Enter", { ctrlKey: true, shiftKey: true }))).toBe("ctrl+shift+Enter");
  });

  it("normalizes space to 'space'", () => {
    expect(eventToChord(key(" "))).toBe("space");
  });

  it("keeps multi-character key names as-is", () => {
    expect(eventToChord(key("ArrowUp"))).toBe("ArrowUp");
  });
});

describe("defaultKeymap", () => {
  it("maps every default chord to its action", () => {
    const m = defaultKeymap();
    expect(m.get("j")).toBe("note.next");
    expect(m.get("n")).toBe("compose.new");
    expect(m.size).toBe(ACTIONS.length);
  });
});

describe("effectiveChord", () => {
  it("returns the default chord when there is no override", () => {
    expect(effectiveChord("note.next", {})).toBe("j");
  });

  it("returns the overridden chord when present", () => {
    expect(effectiveChord("note.next", { "note.next": "shift+j" })).toBe("shift+j");
  });
});

describe("buildKeymap", () => {
  it("applies overrides to the resulting chord map", () => {
    const m = buildKeymap({ "note.next": "shift+j" });
    expect(m.get("shift+j")).toBe("note.next");
    expect(m.get("j")).toBeUndefined();
  });

  it("falls back to defaults for actions without overrides", () => {
    const m = buildKeymap({ "note.next": "shift+j" });
    expect(m.get("k")).toBe("note.prev");
  });
});

describe("prettyChord", () => {
  it("formats a single letter chord", () => {
    expect(prettyChord("j")).toBe("J");
  });

  it("formats modifiers with their display labels", () => {
    expect(prettyChord("ctrl+shift+Enter")).toBe("Ctrl + Shift + Enter");
  });

  it("formats meta as the command symbol", () => {
    expect(prettyChord("meta+k")).toBe("⌘ + K");
  });

  it("formats space as the word 'Space'", () => {
    expect(prettyChord("space")).toBe("Space");
  });
});

describe("isModifierOnly", () => {
  it("returns true when only Shift is pressed", () => {
    expect(isModifierOnly(key("Shift"))).toBe(true);
  });

  it("returns true when only Control is pressed", () => {
    expect(isModifierOnly(key("Control"))).toBe(true);
  });

  it("returns false for a regular key", () => {
    expect(isModifierOnly(key("j"))).toBe(false);
  });
});

describe("プラグインの操作名", () => {
  it("組み立てと分解が往復する", () => {
    const a = pluginAction("read-later", "save");
    expect(a).toBe("plugin:read-later/save");
    expect(parsePluginAction(a)).toEqual({ pluginId: "read-later", actionId: "save" });
    expect(isPluginAction(a)).toBe(true);
  });

  it("プラグインの操作名でないものは null / false", () => {
    expect(parsePluginAction("note.next")).toBeNull();
    expect(parsePluginAction("plugin:a")).toBeNull();
    expect(parsePluginAction("plugin:a/b/c")).toBeNull();
    expect(parsePluginAction("plugin:/b")).toBeNull();
    expect(isPluginAction("note.next")).toBe(false);
  });
});

describe("hasModifier", () => {
  it("ctrl・alt・meta だけを修飾キーとして数える", () => {
    expect(hasModifier("ctrl+k")).toBe(true);
    expect(hasModifier("alt+k")).toBe(true);
    expect(hasModifier("meta+k")).toBe(true);
    expect(hasModifier("ctrl+shift+k")).toBe(true);
    expect(hasModifier("ctrl++")).toBe(true);
  });

  it("shift だけ、または修飾なしは false", () => {
    expect(hasModifier("shift+k")).toBe(false);
    expect(hasModifier("k")).toBe(false);
    expect(hasModifier("+")).toBe(false);
  });
});

describe("isReservedEditChord", () => {
  it("文字編集と投稿のキーは予約済み(shift が付いても同じ)", () => {
    for (const c of ["ctrl+a", "ctrl+c", "ctrl+v", "ctrl+x", "ctrl+z", "ctrl+y", "meta+c", "meta+v", "ctrl+shift+z"]) {
      expect(isReservedEditChord(c), c).toBe(true);
    }
    expect(isReservedEditChord("ctrl+Enter")).toBe(true);
    expect(isReservedEditChord("meta+Enter")).toBe(true);
    expect(isReservedEditChord("ctrl+shift+Enter")).toBe(true);
  });

  it("それ以外は予約されない", () => {
    expect(isReservedEditChord("ctrl+k")).toBe(false);
    expect(isReservedEditChord("alt+c")).toBe(false);
    expect(isReservedEditChord("c")).toBe(false);
    expect(isReservedEditChord("Enter")).toBe(false);
  });
});

describe("chordProblem", () => {
  it("投稿欄の操作は修飾キーなしを拒否する", () => {
    expect(chordProblem("g", "compose")).toBe("needs-modifier");
    expect(chordProblem("shift+g", "compose")).toBe("needs-modifier");
    expect(chordProblem("ctrl+g", "compose")).toBeNull();
  });

  it("ノートとユーザーの操作は、修飾キーなしでもよい", () => {
    expect(chordProblem("g", "note")).toBeNull();
    expect(chordProblem("g", "user")).toBeNull();
  });

  it("予約済みのキーは、どの種類でも拒否する", () => {
    expect(chordProblem("ctrl+c", "note")).toBe("edit-reserved");
    expect(chordProblem("ctrl+c", "compose")).toBe("edit-reserved");
    expect(chordProblem("ctrl+Enter", "user")).toBe("edit-reserved");
  });
});

describe("isTyping", () => {
  it("入力要素は true、それ以外と null は false", () => {
    expect(isTyping(document.createElement("input"))).toBe(true);
    expect(isTyping(document.createElement("textarea"))).toBe(true);
    expect(isTyping(document.createElement("select"))).toBe(true);
    expect(isTyping(document.createElement("div"))).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
});

describe("buildKeymap のプラグインの操作", () => {
  const overrides = { "plugin:p/a": "ctrl+k", "plugin:q/b": "ctrl+l" };

  it("生きているプラグインの操作だけを含める", () => {
    const m = buildKeymap(overrides, new Set(["plugin:p/a"]));
    expect(m.get("ctrl+k")).toBe("plugin:p/a");
    expect(m.has("ctrl+l")).toBe(false);
  });

  it("生きている集合を渡さなければ、プラグインの操作は含まれない", () => {
    expect(buildKeymap(overrides).has("ctrl+k")).toBe(false);
  });

  it("組み込みの操作はそのまま残る", () => {
    expect(buildKeymap(overrides, new Set(["plugin:p/a"])).get("j")).toBe("note.next");
  });

  it("文字編集・投稿の予約済みのキーは、保存されていても含めない", () => {
    const m = buildKeymap(
      { "plugin:p/a": "ctrl+c", "plugin:q/b": "meta+Enter", "plugin:r/c": "ctrl+k" },
      ["plugin:p/a", "plugin:q/b", "plugin:r/c"],
    );
    expect(m.has("ctrl+c")).toBe(false);
    expect(m.has("meta+Enter")).toBe(false);
    expect(m.get("ctrl+k")).toBe("plugin:r/c");
  });

  it("同じキーが衝突したら、プラグインの操作が後勝ち", () => {
    const m = buildKeymap({ "plugin:p/a": "j" }, new Set(["plugin:p/a"]));
    expect(m.get("j")).toBe("plugin:p/a");
  });
});
