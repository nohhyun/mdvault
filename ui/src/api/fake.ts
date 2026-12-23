import type { Api, ExportFile, Failure, Host, NoteMatches, NoteText, RenamePreview, TreeEntry, VaultEvent, VaultInfo } from "./index";

const folderOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));

/** A stand-in for the core, for tests and for running the window in a browser. */
export class FakeVault implements Api {
  readonly files = new Map<string, string>();
  readonly calls: string[] = [];
  /** Set to make every save fail. */
  failSaves = false;
  /** Awaited before each save, to act in the middle of one. */
  beforeSave: () => Promise<void> = async () => {};
  readonly info: VaultInfo;
  #handlers: ((event: VaultEvent) => void)[] = [];
  /** Items that were removed, and all below them. */
  #removed = new Set<string>();
  #plan: { from: string; to: string } | null = null;

  constructor(files: Record<string, string>, info: Partial<VaultInfo> = {}) {
    for (const [path, text] of Object.entries(files)) this.files.set(path, text);
    this.info = {
      id: 1, name: "sample", root: "/sample", readOnly: false, ready: true, interrupted: null, renameProblem: null,
      choicesProblem: null,
      session: { tabs: [], active: null, onlyNotes: false }, ...info,
    };
  }

  emit(event: VaultEvent) {
    for (const handler of this.#handlers) handler(event);
  }

  /** What another program would do. `null` deletes. */
  writeOutside(path: string, text: string | null) {
    const known = this.files.has(path);
    if (text === null) this.files.delete(path);
    else this.files.set(path, text);
    if (known !== (text !== null)) this.emit({ type: "treeChanged" });
    this.emit({ type: "fileChanged", path });
  }

  #get(path: string): string {
    const text = this.files.get(path);
    if (text === undefined) throw { code: "notFound", message: `${path} does not exist` } satisfies Failure;
    return text;
  }

  onEvent(handler: (event: VaultEvent) => void) {
    this.#handlers.push(handler);
  }
  async saveSession() {}
  async tree() {
    const folders = new Set<string>();
    for (const path of this.files.keys()) {
      for (let i = path.indexOf("/"); i >= 0; i = path.indexOf("/", i + 1)) folders.add(path.slice(0, i));
    }
    return [
      ...[...folders].map((path) => ({ path, kind: "folder" as const, downloaded: true, out: null })),
      ...[...this.files.keys()].filter((path) => path.endsWith(".md"))
        .map((path) => ({ path, kind: "markdown" as const, downloaded: true, out: null })),
    ].filter(({ path }) => !this.#isRemoved(path));
  }
  async otherFiles(folder: string): Promise<TreeEntry[]> {
    const files = [...this.files.keys()].filter((path) => !path.endsWith(".md") && folderOf(path) === folder);
    return [
      ...files.filter((path) => !this.#removed.has(path)).map((path) => ({ path, kind: "other" as const, downloaded: true, out: null })),
      ...[...this.#removed].filter((path) => folderOf(path) === folder).map((path) => ({
        path, kind: this.files.has(path) ? "markdown" as const : "folder" as const, downloaded: true, out: "removed" as const,
      })),
      ...(folder ? [] : [{ path: ".git", kind: "folder" as const, downloaded: true, out: "hidden" as const }]),
    ];
  }
  #isRemoved(path: string) {
    return [...this.#removed].some((item) => path === item || path.startsWith(`${item}/`));
  }
  async setInVault(item: string, included: boolean) {
    if (included) this.#removed.delete(item);
    else this.#removed.add(item);
    this.emit({ type: "treeChanged" });
  }
  async removed() {
    return [...this.#removed];
  }
  async readNote(path: string): Promise<NoteText> {
    const text = this.#get(path);
    return { text, hash: `#${text}`, format: { bom: false, crlf: false }, editable: true };
  }
  async saveNote(path: string, text: string, _format: unknown, base: string) {
    this.calls.push(`save ${path}`);
    await this.beforeSave();
    if (this.failSaves) throw { code: "other", message: "disk full" } satisfies Failure;
    const now = this.files.get(path);
    if (now === undefined) return { type: "missing" as const };
    if (`#${now}` !== base) return { type: "conflict" as const };
    this.files.set(path, text);
    return { type: "saved" as const, hash: `#${text}` };
  }
  async createNote(path: string, text: string) {
    if (this.files.has(path)) throw { code: "alreadyExists", message: `${path} already exists` } satisfies Failure;
    this.writeOutside(path, text);
  }
  async createFolder() {}
  async trash(path: string) {
    for (const file of [...this.files.keys()]) {
      if (file === path || file.startsWith(`${path}/`)) this.writeOutside(file, null);
    }
  }
  async planRename(from: string, to: string): Promise<RenamePreview> {
    this.#get(from);
    this.#plan = { from, to };
    const notes = [...this.files].filter(([, text]) => text.includes(`(${from})`)).map(([path]) => path);
    return { id: 1, from, to, links: notes.length, notes, unchecked: [], unfixable: [] };
  }
  async applyRename() {
    const { from, to } = this.#plan!;
    this.files.set(to, this.#get(from));
    this.files.delete(from);
    this.emit({ type: "renamed", from, to });
    const updated: string[] = [];
    for (const [path, text] of this.files) {
      if (!text.includes(`(${from})`)) continue;
      updated.push(path);
      this.writeOutside(path, text.replaceAll(`(${from})`, `(${to})`));
    }
    this.emit({ type: "treeChanged" });
    return { updated, skipped: [] };
  }
  async undoRename() {
    this.#plan = { from: this.#plan!.to, to: this.#plan!.from };
    return this.applyRename();
  }
  finishRename = () => this.applyRename();
  async forgetRename() {
    this.calls.push("forget rename");
  }
  async render(_path: string, text: string) {
    const safe = text.replaceAll("&", "&amp;").replaceAll("<", "&lt;");
    let line = 1;
    return safe.split("\n\n").map((block) => {
      const html = `<div data-line="${line}"><p>${block.replace(
        /\[([^\]]*)\]\(([^)]*)\)/g, '<a class="internal" href="#" data-path="$2">$1</a>')}</p></div>`;
      line += block.split("\n").length + 1;
      return html;
    }).join("\n");
  }
  async search(query: string) {
    const notes: NoteMatches[] = [];
    for (const [path, text] of this.files) {
      const lines = text.split("\n").flatMap((line, i) => {
        const start = line.toLowerCase().indexOf(query.toLowerCase());
        return start < 0 ? [] : [{ line: i + 1, text: line, start, end: start + query.length }];
      });
      if (lines.length > 0) notes.push({ path, lines });
    }
    return { notes, more: false, skipped: 0 };
  }
  async quickOpen(query: string) {
    return [...this.files.keys()].filter((p) => p.toLowerCase().includes(query.toLowerCase()));
  }
  async completeLink(_path: string, query: string) {
    return (await this.quickOpen(query)).map((path) => ({ path, insert: path }));
  }
  async pathForLink(_path: string, target: string) {
    return target.endsWith(".md") ? target : `${target}.md`;
  }
  async headingLine(path: string, heading: string) {
    const at = this.#get(path).split("\n").findIndex((l) => l.startsWith("#") && l.endsWith(heading));
    return at < 0 ? null : at + 1;
  }
  async backlinks(path: string) {
    return (await this.search(`(${path})`)).notes;
  }
  async openExternal(url: string) {
    this.calls.push(`external ${url}`);
  }
  async openFile(path: string) {
    this.calls.push(`open ${path}`);
  }
  async reveal(path: string) {
    this.calls.push(`reveal ${path}`);
  }
  async print(title: string) {
    this.calls.push(`print ${title}`);
  }
  exported: ExportFile[] = [];
  async exportFiles(format: string, title: string, files: ExportFile[]) {
    this.calls.push(`export ${format} ${title}`);
    this.exported = files;
    return { name: `${title}.${format}`, missing: [] };
  }
  async exportPdf(title: string) {
    this.calls.push(`export pdf ${title}`);
    return { name: `${title}.pdf`, missing: [] };
  }
  async revealExport() {
    this.calls.push("reveal export");
  }
}

export function connectFake(vault: FakeVault): Host {
  return {
    startup: async () => vault.info,
    chooseVault: async () => vault.info,
    quit: async () => void vault.calls.push("quit"),
    checkUpdate: async () => ({ current: "0.0.0", preview: false, previews: false, newer: null }),
    downloadUpdate: async () => void vault.calls.push("download update"),
    installUpdate: async () => void vault.calls.push("install update"),
    releaseNotes: async () => "# Changelog\n\n## 0.2.0\n\n- Second\n\n## 0.1.0\n\n- First\n",
    restart: async () => void vault.calls.push("restart"),
    openDownloads: async () => void vault.calls.push("open downloads"),
    onMenu: () => {},
    onFailure: () => {},
    vault: () => vault,
  };
}

export const sample: Record<string, string> = {
  "welcome.md": "# Welcome\n\nThis is [the plan](trips/plan.md).\n\n" + "Some text to scroll past.\n\n".repeat(40),
  "trips/plan.md": "# Plan\n\nBack to [welcome](welcome.md).\n",
  "trips/past/2025.md": "# 2025\n\nNothing yet.\n",
  "report.pdf": "",
};
