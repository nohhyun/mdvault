import { type Api, describe, type ExportFormat, type Host, type Kind, type TreeEntry } from "../api";
import type { Doc, Documents } from "../documents";
import { debounce, Emitter, h } from "../dom";
import { ask, contextMenu, type MenuItem, notice, type Question } from "./dialogs";

export type { MenuItem, Question };
export { ask, notice };

/** A place in a file. */
export type Location = { line: number } | { heading: string } | { page: number };

/** Reads the part of a link after `#`. */
export function parseLocation(fragment: string | undefined): Location | undefined {
  if (!fragment) return undefined;
  const page = /^page=(\d+)$/.exec(fragment);
  return page ? { page: Number(page[1]) } : { heading: fragment };
}

export interface AppContext {
  api: Api;
  documents: Documents;
  workbench: Workbench;
}

export type Feature = (ctx: AppContext) => void;
export type ViewerFactory = (ctx: AppContext) => Viewer;

/** Shows one file. */
export interface Viewer {
  /** `state` is what `destroy` returned the last time this tab was shown. */
  mount(el: HTMLElement, path: string, at?: Location, state?: unknown): Promise<void>;
  goTo(at: Location): void;
  find?(): void;
  focus?(): void;
  /** Switches between reading and editing, if the viewer has both. */
  toggleEdit?(): void;
  print?(): Promise<void>;
  export?(format: ExportFormat): Promise<void>;
  destroy(): unknown;
}

export interface OpenRequest {
  path: string;
  at?: Location;
  newTab?: boolean;
}

interface Tab {
  path: string;
  state?: unknown;
}

interface Command {
  keys?: string;
  run(arg?: string): unknown;
}

type Events = {
  active: string | null;
  tree: TreeEntry[];
  /** Asks the tree to show a folder or file. */
  showInTree: string;
};

export const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);
export const folderOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));
/** File name for display: notes without their extension. */
export const title = (path: string) => baseName(path).replace(/\.md$/i, "");

/** At most a few names, to keep a dialog readable. */
export function some(paths: string[]): string {
  const shown = paths.slice(0, 5).join(", ");
  return paths.length > 5 ? `${shown} and ${paths.length - 5} more` : shown;
}

/** Layout, tabs, commands and shortcuts. Knows nothing about particular features or viewers. */
export class Workbench extends Emitter<Events> {
  files = new Map<string, Kind>();
  #entries: TreeEntry[] = [];
  #names = new Map<string, number>();
  #tabs: Tab[] = [];
  #active = -1;
  #viewer: Viewer | null = null;
  /** The tab the viewer belongs to. */
  #shown: Tab | null = null;
  /** Increases with every switch, so a slow one can tell it was overtaken. */
  #turn = 0;
  #history: { path: string; at?: Location }[] = [];
  #position = -1;
  #commands = new Map<string, Command>();
  #ctx!: AppContext;
  #panels = new Map<string, { button: HTMLElement; panel: HTMLElement; shown?: () => void }>();

  #tabBar = h("div.tabs", { role: "tablist" });
  #pane = h("div.pane");
  #bars = h("div.bars");
  #leftTabs = h("div.side-tabs");
  #left = h("aside.left", {}, this.#leftTabs);
  #right = h("aside.right", { hidden: true });
  #status = h("div.status");
  #onlyNotes = false;
  #saveSession = debounce(300, () => {
    const session = { tabs: this.#tabs.map((t) => t.path), active: this.active, onlyNotes: this.#onlyNotes };
    this.api.saveSession(session).catch(() => {});
  });

  constructor(
    root: HTMLElement,
    private host: Host,
    private api: Api,
    private documents: Documents,
    private viewers: Record<string, () => Promise<ViewerFactory>>,
  ) {
    super();
    const grip = h("div.grip");
    grip.onpointerdown = (down) => {
      grip.setPointerCapture(down.pointerId);
      const start = this.#left.offsetWidth - down.clientX;
      grip.onpointermove = (e) => {
        this.#left.style.width = `${Math.min(600, Math.max(160, start + e.clientX))}px`;
      };
      grip.onpointerup = () => (grip.onpointermove = null);
    };
    const center = h("main", {}, this.#tabBar, this.#bars, this.#pane);
    root.replaceChildren(h("div.workbench", {}, this.#left, grip, center, this.#right), this.#status);
    document.addEventListener("keydown", (e) => this.#onKey(e));
    window.addEventListener("blur", () => void documents.flush());

    const state = this.statusItem();
    documents.on("status", (doc) => {
      this.#drawTabs();
      if (doc.path !== this.active) return;
      const text = { clean: "Saved", dirty: "Editing…", conflict: "Changed on disk", missing: "Deleted", failed: "Not saved" };
      state.textContent = text[doc.status];
      state.title = doc.status === "failed" ? doc.error : "";
      state.classList.toggle("bad", !["clean", "dirty"].includes(doc.status));
    });
    this.on("active", () => (state.textContent = ""));
    if (api.info.readOnly) this.statusItem().textContent = "Read-only";

    api.onEvent((event) => {
      if (event.type === "treeChanged") void this.refreshTree();
      if (event.type === "renamed") this.#moved(event.from, event.to);
    });
    this.command("quit", { run: () => this.#quit() });
    this.command("close-tab", { keys: "mod+w", run: () => this.closeTab(this.#active) });
    this.command("save", { keys: "mod+s", run: () => documents.flush() });
    this.command("back", { keys: "mod+[", run: () => this.#travel(-1) });
    this.command("forward", { keys: "mod+]", run: () => this.#travel(1) });
    this.command("find", { keys: "mod+f", run: () => this.#viewer?.find?.() });
    this.command("print", { keys: "mod+shift+p", run: () => this.#viewer?.print?.() });
    const formats: Record<string, ExportFormat> = { html: "html", word: "word", pdf: "pdf", latex: "latex", "latex-pdf": "latexPdf" };
    for (const [id, format] of Object.entries(formats)) {
      this.command(`export-${id}`, { run: () => this.#viewer?.export?.(format) });
    }
    this.command("toggle-edit", { keys: "mod+e", run: () => this.#viewer?.toggleEdit?.() });
  }

  /** Called once, after features are registered. */
  async start(ctx: AppContext, features: Feature[]): Promise<void> {
    this.#ctx = ctx;
    this.#onlyNotes = this.api.info.session.onlyNotes;
    for (const feature of features) feature(ctx);
    await this.refreshTree();
    const { tabs, active } = this.api.info.session;
    this.#tabs = tabs.map((path) => ({ path }));
    if (active !== null && tabs.includes(active)) await this.openFile({ path: active });
    else await this.#show(-1);
  }

  /** Whether the tree leaves out files that aren't notes. Remembered for each vault. */
  get onlyNotes(): boolean {
    return this.#onlyNotes;
  }

  set onlyNotes(on: boolean) {
    this.#onlyNotes = on;
    this.#saveSession();
  }

  get active(): string | null {
    return this.#tabs[this.#active]?.path ?? null;
  }

  // ---- What features add

  command(id: string, command: Command): void {
    this.#commands.set(id, command);
  }

  /** Runs a command, showing any failure. */
  async run(id: string, arg?: string): Promise<void> {
    try {
      await this.#commands.get(id)?.run(arg);
    } catch (e) {
      this.notice(describe(e), { bad: true });
    }
  }

  addLeftPanel(id: string, label: string, panel: HTMLElement, shown?: () => void): void {
    const button = h("button", { onclick: () => this.showPanel(id) }, label);
    this.#panels.set(id, { button, panel, shown });
    this.#leftTabs.append(button);
    this.#left.append(panel);
    const first = this.#panels.size === 1;
    panel.hidden = !first;
    button.classList.toggle("on", first);
  }

  showPanel(id: string): void {
    for (const [key, { button, panel }] of this.#panels) {
      panel.hidden = key !== id;
      button.classList.toggle("on", key === id);
    }
    this.#panels.get(id)?.shown?.();
  }

  setRightPanel(panel: HTMLElement): void {
    this.#right.replaceChildren(panel);
  }

  toggleRight(): boolean {
    this.#right.hidden = !this.#right.hidden;
    return !this.#right.hidden;
  }

  addBar(bar: HTMLElement): void {
    this.#bars.append(bar);
  }

  statusItem(): HTMLElement {
    const item = h("span");
    this.#status.append(item);
    return item;
  }

  notice = notice;
  ask = ask;
  contextMenu(e: MouseEvent, items: MenuItem[]): void {
    contextMenu(e, items, (failure) => this.notice(describe(failure), { bad: true }));
  }

  // ---- Files and tabs

  async refreshTree(): Promise<void> {
    this.#entries = await this.api.tree();
    this.files = new Map(this.#entries.map((e) => [e.path, e.kind]));
    this.#names = new Map();
    for (const { path, kind } of this.#entries) {
      if (kind !== "folder") this.#names.set(title(path), (this.#names.get(title(path)) ?? 0) + 1);
    }
    this.emit("tree", this.#entries);
    this.#drawTabs();
  }

  /** The folder, if the name alone wouldn't say which file is meant. */
  hint(path: string): string {
    return (this.#names.get(title(path)) ?? 0) > 1 ? baseName(folderOf(path)) || "top level" : "";
  }

  #viewerFor(path: string) {
    return this.viewers[baseName(path).split(".").pop()!.toLowerCase()];
  }

  /** The one way to open anything: from the tree, search, links or the switcher. */
  async openFile(request: OpenRequest): Promise<void> {
    try {
      await this.#openFile(request);
    } catch (e) {
      this.notice(describe(e), { bad: true });
    }
  }

  async #openFile(request: OpenRequest): Promise<void> {
    if (this.files.get(request.path) === "folder") {
      this.emit("showInTree", request.path);
      return;
    }
    if (!this.#viewerFor(request.path)) return this.api.openFile(request.path);
    await this.#open(request);
    this.#history.length = this.#position + 1;
    this.#history.push({ path: request.path, at: request.at });
    this.#position = this.#history.length - 1;
  }

  async #open({ path, at, newTab }: OpenRequest): Promise<void> {
    let index = this.#tabs.findIndex((tab) => tab.path === path);
    if (index < 0) {
      if (newTab || this.#active < 0) {
        index = this.#active + 1;
        this.#tabs.splice(index, 0, { path });
      } else {
        index = this.#active;
        this.#tabs[index] = { path };
      }
    }
    await this.#show(index, at);
  }

  async #travel(step: number): Promise<void> {
    const target = this.#history[this.#position + step];
    if (!target) return;
    this.#position += step;
    await this.#open(target);
  }

  async #show(index: number, at?: Location): Promise<void> {
    const tab = this.#tabs[index];
    this.#active = tab ? index : -1;
    const turn = ++this.#turn;
    if (tab && tab === this.#shown) {
      if (at) this.#viewer?.goTo(at);
      this.#drawTabs();
      return;
    }
    this.#leave();
    this.#drawTabs();
    this.#saveSession();
    this.emit("active", tab?.path ?? null);
    const el = h("div.viewer");
    this.#pane.replaceChildren(el);
    if (!tab) {
      el.append(h("p.empty", {}, "Choose a note, or press ⌘P to go to a file."));
      return;
    }
    try {
      const factory = await this.#viewerFor(tab.path)!();
      if (turn !== this.#turn) return;
      this.#viewer = factory(this.#ctx);
      this.#shown = tab;
      await this.#viewer.mount(el, tab.path, at, tab.state);
    } catch (e) {
      if (turn === this.#turn) el.replaceChildren(h("p.empty", {}, describe(e)));
    }
  }

  #leave(): void {
    const state = this.#viewer?.destroy();
    if (this.#shown) this.#shown.state = state;
    this.#viewer = null;
    this.#shown = null;
  }

  async closeTab(index: number): Promise<void> {
    const tab = this.#tabs[index];
    if (!tab) return;
    const doc = this.documents.find(tab.path);
    if (doc) {
      await doc.save();
      if (doc.unsaved && !(await this.#mayDiscard([doc]))) return;
    }
    // Saving takes a moment, in which tabs may have moved.
    index = this.#tabs.indexOf(tab);
    if (index < 0) return;
    const wasActive = index === this.#active;
    if (wasActive) this.#leave();
    this.#tabs.splice(index, 1);
    if (index < this.#active) this.#active--;
    if (wasActive) await this.#show(Math.min(index, this.#tabs.length - 1));
    this.#drawTabs();
    this.#saveSession();
  }

  /** Closes the tabs of a file, or of everything in a folder. False if one has to stay open. */
  async closeTabs(path: string): Promise<boolean> {
    for (;;) {
      const index = this.#tabs.findIndex((tab) => tab.path === path || tab.path.startsWith(`${path}/`));
      const tab = this.#tabs[index];
      if (!tab) return true;
      await this.closeTab(index);
      if (this.#tabs.includes(tab)) return false;
    }
  }

  /** Asks before giving up edits that couldn't be saved. */
  async #mayDiscard(docs: Doc[]): Promise<boolean> {
    const answer = await this.ask({
      title: docs.length === 1 ? `“${title(docs[0]!.path)}” isn't saved` : `${docs.length} notes aren't saved`,
      body: [...docs.map((d) => d.path), "Closing now loses these edits."],
      buttons: [{ id: "keep", label: "Keep Open", primary: true }, { id: "discard", label: "Discard Edits", danger: true }],
    });
    if (answer?.button !== "discard") return false;
    for (const doc of docs) this.documents.discard(doc);
    return true;
  }

  async #quit(): Promise<void> {
    const unsaved = await this.documents.flush();
    if (unsaved.length > 0 && !(await this.#mayDiscard(unsaved))) return;
    await this.host.quit();
  }

  #moved(from: string, to: string): void {
    const move = (item: { path: string }) => {
      if (item.path === from || item.path.startsWith(`${from}/`)) item.path = to + item.path.slice(from.length);
    };
    this.#tabs.forEach(move);
    this.#history.forEach(move);
    this.#drawTabs();
    this.#saveSession();
    this.emit("active", this.active);
  }

  #drawTabs(): void {
    this.#tabBar.replaceChildren(...this.#tabs.map((tab, i) => {
      const hint = this.hint(tab.path);
      const doc = this.documents.find(tab.path);
      const el = h("div.tab", {
        title: tab.path, role: "tab", "aria-selected": i === this.#active,
        onclick: () => void this.openFile({ path: tab.path }),
        onauxclick: (e: MouseEvent) => e.button === 1 && void this.closeTab(i),
      }, h("span.name", {}, title(tab.path)), ...(hint ? [h("span.hint", {}, hint)] : []));
      if (doc && ["conflict", "missing", "failed"].includes(doc.status)) el.classList.add("bad");
      el.append(h("button.close", {
        "aria-label": "Close tab",
        onclick: (e: MouseEvent) => {
          e.stopPropagation();
          void this.closeTab(i);
        },
      }, "×"));
      return el;
    }));
  }

  #onKey(e: KeyboardEvent): void {
    if (!e.metaKey || e.isComposing) return;
    const key = `mod+${e.shiftKey ? "shift+" : ""}${e.key.toLowerCase()}`;
    for (const [id, command] of this.#commands) {
      if (command.keys === key) {
        // Also keeps the menu item with the same keys from running it twice.
        e.preventDefault();
        void this.run(id);
        return;
      }
    }
  }
}
