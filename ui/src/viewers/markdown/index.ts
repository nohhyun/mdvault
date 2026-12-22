import type { ExportFormat } from "../../api";
import type { Doc } from "../../documents";
import { h } from "../../dom";
import type { AppContext, Location, Viewer, ViewerFactory } from "../../workbench";
import { Editor, type EditorSnapshot } from "./editor";
import { FindBar } from "./find";
import { Preview } from "./preview";
import { printNote } from "./print";

/** What a tab remembers while another one is shown. */
interface Kept {
  editing: boolean;
  line: number;
  editor?: EditorSnapshot;
}

/** Shows the formatted note. The Edit button swaps it for the Markdown source, and back. */
class MarkdownViewer implements Viewer {
  #doc: Doc | null = null;
  /** Made when first needed: most notes are only read. */
  #editor: Editor | null = null;
  #before: EditorSnapshot | undefined;
  #preview: Preview | null = null;
  #find: FindBar | null = null;
  #editing = false;
  /** Where the editor was when it was last left. */
  #line = 1;
  /** The reader went elsewhere since, so the editor should follow. */
  #moved = true;
  #gone = false;
  #stop: (() => void)[] = [];
  #el!: HTMLElement;
  #source = h("div.source");
  #button = h("button.edit", { onclick: () => this.toggleEdit() });

  constructor(private ctx: AppContext) {}

  async mount(el: HTMLElement, path: string, at?: Location, state?: unknown): Promise<void> {
    const { documents, workbench } = this.ctx;
    this.#el = el;
    // Only visible if reading takes a while, as when downloading from iCloud.
    const waiting = h("p.empty.late", {}, "Opening…");
    el.append(waiting);
    const doc = await documents.open(path);
    if (this.#gone) return documents.release(doc);
    waiting.remove();
    this.#doc = doc;

    const formatted = h("div.preview", { tabIndex: 0 });
    const preview = (this.#preview = new Preview(formatted, doc, this.ctx));
    const find = (this.#find = new FindBar(preview.body, () => preview.focus()));
    preview.onScroll = () => (this.#moved = true);
    preview.onRendered = () => find.refresh();
    el.classList.add("markdown");
    el.append(h("div.doc-bar", {}, this.#button, find.el), this.#source, formatted);
    this.#stop.push(
      doc.on("replaced", (text) => {
        this.#editor?.replace(text);
        preview.update();
      }),
      workbench.on("tree", () => preview.update()),
    );

    const kept = state as Kept | undefined;
    this.#before = kept?.editor;
    // An empty note has nothing to read, so it opens ready for typing.
    this.#show(kept?.editing ?? (doc.editable && doc.text === ""));
    if (at) this.goTo(at);
    else if (kept) this.#side.scrollTo(kept.line);
    this.focus();
  }

  /** The side being shown. */
  get #side(): Editor | Preview {
    return this.#editing ? this.#editor! : this.#preview!;
  }

  #show(editing: boolean): void {
    this.#editing = editing;
    this.#el.dataset.show = editing ? "source" : "formatted";
    this.#button.textContent = editing ? "Done" : "Edit";
    this.#button.title = editing ? "Show the formatted note (⌘E)" : "Edit the Markdown (⌘E)";
    if (editing) {
      this.#find!.close();
      if (!this.#editor) {
        this.#editor = new Editor(this.#source, this.#doc!, this.ctx.api, this.#before);
        this.#editor.onEdit = () => this.#preview!.update();
      }
    }
    this.#preview!.visible = !editing;
  }

  toggleEdit(): void {
    if (!this.#doc) return;
    const line = this.#side.topLine();
    if (this.#editing) {
      this.#line = line;
      this.#show(false);
      this.#preview!.scrollTo(line);
      this.#moved = false;
    } else {
      this.#show(true);
      // Back to the same spot and cursor, unless the reader has moved on.
      if (this.#moved) this.#editor!.jumpTo(Math.floor(line));
      else this.#editor!.scrollTo(this.#line);
    }
    this.focus();
  }

  goTo(at: Location): void {
    if ("line" in at) this.#jump(at.line);
    if ("heading" in at && this.#doc) {
      void this.ctx.api.headingLine(this.#doc.path, at.heading).then((line) => {
        if (line !== null && !this.#gone) this.#jump(line);
      });
    }
  }

  #jump(line: number): void {
    this.#moved = true;
    if (this.#editing) this.#editor?.jumpTo(line);
    else this.#preview?.scrollTo(line);
  }

  find(): void {
    if (this.#editing) this.#editor?.find();
    else this.#find?.open();
  }

  async print(): Promise<void> {
    if (this.#doc) await printNote(this.ctx.api, this.#doc);
  }

  async export(format: ExportFormat): Promise<void> {
    const doc = this.#doc;
    // Loaded when first needed.
    if (doc) await (await import("./export")).exportNote(this.ctx.api, doc, format);
  }

  focus(): void {
    if (this.#doc) this.#side.focus();
  }

  destroy(): unknown {
    this.#gone = true;
    for (const stop of this.#stop) stop();
    if (!this.#doc) return undefined;
    const kept: Kept = {
      editing: this.#editing,
      line: this.#side.topLine(),
      editor: this.#editor?.snapshot() ?? this.#before,
    };
    this.ctx.documents.release(this.#doc);
    this.#find?.close();
    this.#preview?.destroy();
    this.#editor?.destroy();
    return kept;
  }
}

export const markdown: ViewerFactory = (ctx) => new MarkdownViewer(ctx);
