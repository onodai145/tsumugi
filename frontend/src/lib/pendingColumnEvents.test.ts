import { describe, expect, it } from "vitest";
import { PendingColumnEvents, mergeById } from "./pendingColumnEvents";

const note = (id: string) => ({ id }) as never;

describe("mergeById", () => {
  it("重複を除き、id の降順に並べる", () => {
    expect(mergeById([{ id: "n2" }], [{ id: "n3" }, { id: "n2" }, { id: "n1" }]).map((x) => x.id)).toEqual([
      "n3",
      "n2",
      "n1",
    ]);
  });
});

describe("PendingColumnEvents", () => {
  it("カラムごとにためて、take で 1 回だけ返す", () => {
    const p = new PendingColumnEvents(10);
    p.addNotes("c1", [note("n1")]);
    p.addNotes("c1", [note("n2")], { boundaryId: "n2", targetId: "n0" });
    p.addNotifications("c1", [note("x1")]);
    const taken = p.take("c1")!;
    expect(taken.notes.map((n) => n.id)).toEqual(["n2", "n1"]);
    expect(taken.notifications.map((n) => n.id)).toEqual(["x1"]);
    expect(taken.gapMarker).toEqual({ boundaryId: "n2", targetId: "n0" });
    expect(p.take("c1")).toBeNull();
  });

  it("件数の上限で、古い方を捨てる", () => {
    const p = new PendingColumnEvents(2);
    p.addNotes("c1", [note("n1"), note("n2"), note("n3")]);
    expect(p.take("c1")!.notes.map((n) => n.id)).toEqual(["n3", "n2"]);
  });

  it("close したカラムは、後から届いても保管しない", () => {
    const p = new PendingColumnEvents(2);
    p.addNotes("c1", [note("n1")]);
    p.close("c1");
    p.addNotes("c1", [note("n2")]);
    p.addNotifications("c1", [note("x1")]);
    expect(p.take("c1")).toBeNull();
  });

  it("discard で捨てる", () => {
    const p = new PendingColumnEvents(2);
    p.addNotes("c1", [note("n1")]);
    p.discard("c1");
    expect(p.take("c1")).toBeNull();
  });
});
