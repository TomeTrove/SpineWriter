/** A standalone audio file opened with File > Open, listed after the book's spine. */
export interface Extra {
  path: string;
  title: string;
}

/**
 * Reader state that outlives the component: which item is selected, the standalone audio
 * files opened this session, and the tag titles of audio items.
 */
class ReaderState {
  extras = $state<Extra[]>([]);
  /** Index into the reader's item list (spine first, then extras). */
  selected = $state(0);
  /** Title read from an audio item's tags, by item id. */
  titles = $state<Record<string, string>>({});
  /** What the sidebar lists: the book's contents, or its reading order (spine). */
  sidebar = $state<"toc" | "spine">("toc");

  /**
   * Adds a standalone file as an item after the spine (or selects it if already listed).
   * Returns its index in the item list.
   */
  addStandalone(path: string, title: string, spineCount: number): number {
    let at = this.extras.findIndex((x) => x.path === path);
    if (at < 0) {
      this.extras = [...this.extras, { path, title }];
      at = this.extras.length - 1;
    } else if (this.extras[at].title !== title) {
      this.extras = this.extras.map((x, i) => (i === at ? { ...x, title } : x));
    }
    this.selected = spineCount + at;
    return this.selected;
  }

  select(index: number): void {
    this.selected = index;
  }

  setTitle(id: string, title: string): void {
    if (this.titles[id] !== title) this.titles = { ...this.titles, [id]: title };
  }

  /** Called when a different book is opened: the selection starts again at the top. */
  resetSelection(): void {
    this.selected = 0;
  }
}

export const reader = new ReaderState();
