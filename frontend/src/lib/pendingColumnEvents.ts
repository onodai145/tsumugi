// タブがまだ無いカラム(や、一覧を差し替えている最中のカラム)宛てに届いたイベントの一時保管
// (Issue #648)。
import type { Note, Notification } from "../bindings/tauri.gen";

export interface GapMarker {
  boundaryId: string;
  targetId: string;
}

export interface PendingColumn {
  notes: Note[];
  notifications: Notification[];
  gapMarker: GapMarker | null;
}

/// `current` に無いものを足して、id の降順に並べる。
export function mergeById<T extends { id: string }>(current: T[], incoming: T[]): T[] {
  const known = new Set(current.map((x) => x.id));
  const merged = [...current];
  for (const x of incoming) {
    if (known.has(x.id)) continue;
    known.add(x.id);
    merged.push(x);
  }
  return merged.sort((a, b) => (a.id < b.id ? 1 : a.id > b.id ? -1 : 0));
}

export class PendingColumnEvents {
  #columns = new Map<string, PendingColumn>();
  // 閉じたカラムの id(再利用されない)。閉じたあとに届いたイベントは保管しない。
  #closed = new Set<string>();

  constructor(readonly cap: number) {}

  #entry(columnId: string): PendingColumn {
    let entry = this.#columns.get(columnId);
    if (!entry) {
      entry = { notes: [], notifications: [], gapMarker: null };
      this.#columns.set(columnId, entry);
    }
    return entry;
  }

  addNotes(columnId: string, notes: Note[], gapMarker: GapMarker | null = null) {
    if (this.#closed.has(columnId)) return;
    const entry = this.#entry(columnId);
    entry.notes = mergeById(entry.notes, notes).slice(0, this.cap);
    if (gapMarker) entry.gapMarker = gapMarker;
  }

  addNotifications(columnId: string, items: Notification[]) {
    if (this.#closed.has(columnId)) return;
    const entry = this.#entry(columnId);
    entry.notifications = mergeById(entry.notifications, items).slice(0, this.cap);
  }

  take(columnId: string): PendingColumn | null {
    const entry = this.#columns.get(columnId) ?? null;
    this.#columns.delete(columnId);
    return entry;
  }

  discard(columnId: string) {
    this.#columns.delete(columnId);
  }

  close(columnId: string) {
    this.discard(columnId);
    this.#closed.add(columnId);
  }
}
