import { type Api, describe, isFailure, type TextFormat } from "../api";
import { Emitter } from "../dom";

export type Status =
  /** Everything is on disk. */
  | "clean"
  /** Edited. Will be saved shortly. */
  | "dirty"
  /** Edited here and changed on disk. Waits for a decision; nothing is overwritten. */
  | "conflict"
  /** No longer on disk. */
  | "missing"
  /** The last save failed. It's tried again. */
  | "failed";

type DocEvents = {
  status: Status;
  /** The text was replaced from outside the editor. */
  replaced: string;
  renamed: string;
};

const AUTOSAVE = 500;
const RETRY = 5000;

/**
 * An open note: its text, where it stands compared with the disk, and all saving.
 * Viewers show and edit it but never save, so the rules that protect notes are only here.
 */
export class Doc extends Emitter<DocEvents> {
  status: Status = "clean";
  error = "";
  /** True while the editor can't take a new text, such as during Korean input. */
  busy: () => boolean = () => false;
  #text: () => string;
  /** Counts edits, to notice those made during a save. */
  #version = 0;
  #saved = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Saves and disk checks run one after another. */
  #queue: Promise<unknown> = Promise.resolve();

  constructor(
    private api: Api,
    public path: string,
    text: string,
    private base: string,
    private format: TextFormat,
    public readonly editable: boolean,
  ) {
    super();
    this.#text = () => text;
  }

  get text(): string {
    return this.#text();
  }

  /** Has edits that aren't on disk. */
  get unsaved(): boolean {
    return this.#version !== this.#saved;
  }

  /** The editor reports an edit. `text` is only called when the text is needed. */
  edited(text: () => string): void {
    this.#text = text;
    this.#version++;
    if (this.status === "clean" || this.status === "failed") this.#set("dirty");
    this.#schedule(AUTOSAVE);
  }

  /** The editor is going away: keep the text itself. */
  settle(): void {
    const text = this.#text();
    this.#text = () => text;
    this.busy = () => false;
  }

  /** Saves now if there is something to save. */
  save(): Promise<void> {
    clearTimeout(this.#timer);
    return this.#enqueue(() => this.#save());
  }

  /** The file may have changed on disk. */
  check(): Promise<void> {
    return this.#enqueue(() => this.#check());
  }

  async keepMine(): Promise<void> {
    await this.#enqueue(async () => {
      const disk = await this.api.readNote(this.path);
      this.base = disk.hash;
      this.format = disk.format;
      this.#set("dirty");
      await this.#save();
    });
  }

  async useDisk(): Promise<void> {
    await this.#enqueue(async () => {
      const disk = await this.api.readNote(this.path);
      this.#replace(disk.text, disk.hash, disk.format);
    });
  }

  /** Writes this version to a new note beside the original, then shows the one on disk. */
  async saveBoth(now = new Date()): Promise<string> {
    const pad = (n: number) => String(n).padStart(2, "0");
    const date = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
    const stamp = `${date} ${pad(now.getHours())}${pad(now.getMinutes())}`;
    const base = this.path.replace(/\.[^./]*$/, "");
    for (let n = 1; ; n++) {
      const copy = `${base} (conflict ${stamp}${n > 1 ? ` ${n}` : ""}).md`;
      try {
        await this.api.createNote(copy, this.text);
      } catch (e) {
        if (isFailure(e) && e.code === "alreadyExists") continue;
        throw e;
      }
      await this.useDisk();
      return copy;
    }
  }

  /** Puts a deleted note back. */
  async restore(): Promise<void> {
    await this.#enqueue(async () => {
      const version = this.#version;
      await this.api.createNote(this.path, this.text);
      this.base = (await this.api.readNote(this.path)).hash;
      this.#saved = version;
      this.#set(this.unsaved ? "dirty" : "clean");
      if (this.unsaved) this.#schedule(AUTOSAVE);
    });
  }

  moved(path: string): void {
    this.path = path;
    this.emit("renamed", path);
    // A save may have looked for the old name in the meantime.
    if (this.status === "missing") {
      this.#set(this.unsaved ? "dirty" : "clean");
      void this.check();
    }
    if (this.unsaved) this.#schedule(AUTOSAVE);
  }

  #enqueue<T>(run: () => Promise<T>): Promise<T> {
    const result = this.#queue.then(run);
    this.#queue = result.catch(() => {});
    return result;
  }

  #schedule(ms: number): void {
    clearTimeout(this.#timer);
    if (this.status === "conflict" || this.status === "missing") return;
    this.#timer = setTimeout(() => void this.save(), ms);
  }

  #set(status: Status): void {
    this.status = status;
    this.emit("status", status);
  }

  async #save(): Promise<void> {
    if (!this.unsaved || !this.editable) return;
    if (this.status === "conflict" || this.status === "missing") return;
    const version = this.#version;
    const text = this.text;
    try {
      const result = await this.api.saveNote(this.path, text, this.format, this.base);
      if (result.type === "saved") {
        this.base = result.hash;
        this.#saved = version;
        this.#set(this.unsaved ? "dirty" : "clean");
      } else if (result.type === "conflict") {
        await this.#check();
      } else {
        this.#set("missing");
      }
    } catch (e) {
      this.error = describe(e);
      this.#set("failed");
      this.#schedule(RETRY);
    }
  }

  async #check(): Promise<void> {
    let disk;
    try {
      disk = await this.api.readNote(this.path);
    } catch (e) {
      if (isFailure(e) && e.code === "notFound") this.#set("missing");
      return;
    }
    while (this.busy()) await new Promise((done) => setTimeout(done, 100));
    if (disk.hash === this.base) {
      // Back again after being missing.
      if (this.status === "missing" || this.status === "conflict") {
        this.#set(this.unsaved ? "dirty" : "clean");
        if (this.unsaved) this.#schedule(AUTOSAVE);
      }
      return;
    }
    if (disk.text === this.text || !this.unsaved) {
      this.#replace(disk.text, disk.hash, disk.format);
    } else {
      clearTimeout(this.#timer);
      this.#set("conflict");
    }
  }

  #replace(text: string, hash: string, format: TextFormat): void {
    const changed = text !== this.text;
    this.base = hash;
    this.format = format;
    this.#text = () => text;
    this.#saved = this.#version;
    if (changed) this.emit("replaced", text);
    this.#set("clean");
  }
}

type DocumentsEvents = { status: Doc };

/** All open notes. */
export class Documents extends Emitter<DocumentsEvents> {
  #docs = new Map<Doc, number>();

  constructor(private api: Api) {
    super();
    api.onEvent((event) => {
      if (event.type === "fileChanged") {
        this.find(event.path)?.check().catch(() => {});
      } else if (event.type === "renamed") {
        for (const doc of this.#docs.keys()) {
          if (doc.path === event.from || doc.path.startsWith(`${event.from}/`)) {
            doc.moved(event.to + doc.path.slice(event.from.length));
          }
        }
      } else if (event.type === "ready") {
        // Changes made before the index existed were not reported one by one.
        for (const doc of this.#docs.keys()) doc.check().catch(() => {});
      }
    });
  }

  find(path: string): Doc | undefined {
    return [...this.#docs.keys()].find((doc) => doc.path === path);
  }

  /** Call `release` once the document is no longer shown. */
  async open(path: string): Promise<Doc> {
    let doc = this.find(path);
    if (!doc) {
      const note = await this.api.readNote(path);
      // Someone else may have opened it while we were reading.
      doc = this.find(path);
      if (!doc) {
        const opened = new Doc(
          this.api, path, note.text, note.hash, note.format, note.editable && !this.api.info.readOnly,
        );
        opened.on("status", () => {
          this.emit("status", opened);
          this.#forget(opened);
        });
        this.#docs.set((doc = opened), 0);
      }
    }
    this.#docs.set(doc, this.#docs.get(doc)! + 1);
    return doc;
  }

  release(doc: Doc): void {
    doc.settle();
    this.#docs.set(doc, Math.max(0, (this.#docs.get(doc) ?? 0) - 1));
    if (doc.unsaved) void doc.save();
    this.#forget(doc);
  }

  /** Documents with unsaved edits are kept even when nothing shows them. */
  #forget(doc: Doc): void {
    if (this.#docs.get(doc) === 0 && !doc.unsaved) this.#docs.delete(doc);
  }

  /** Gives up the edits of a document. Only after asking. */
  discard(doc: Doc): void {
    this.#docs.delete(doc);
    doc.edited = () => {};
    doc.save = async () => {};
  }

  /** Saves everything. Returns the documents that still couldn't be saved. */
  async flush(): Promise<Doc[]> {
    // A second round catches edits made during the first.
    for (let round = 0; round < 2; round++) {
      await Promise.all([...this.#docs.keys()].map((doc) => doc.save()));
    }
    return [...this.#docs.keys()].filter((doc) => doc.unsaved);
  }
}
