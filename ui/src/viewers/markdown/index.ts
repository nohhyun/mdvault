import type { Doc } from "../../documents";
import { h } from "../../dom";
import type { AppContext, Location, Mode, Viewer, ViewerFactory } from "../../workbench";
import { Editor, type EditorSnapshot } from "./editor";
import { Preview } from "./preview";

/** Source editor and preview, side by side or one at a time. */
class MarkdownViewer implements Viewer {
  #doc: Doc | null = null;
  #editor: Editor | null = null;
  #preview: Preview | null = null;
  #gone = false;
  #stop: (() => void)[] = [];
  #el!: HTMLElement;

  constructor(private ctx: AppContext) {}

  async mount(el: HTMLElement, path: string, at?: Location, state?: unknown): Promise<void> {
    const { api, documents, workbench } = this.ctx;
    this.#el = el;
    // Only visible if reading takes a while, as when downloading from iCloud.
    const waiting = h("p.empty.late", {}, "Opening…");
    el.append(waiting);
    const doc = await documents.open(path);
    if (this.#gone) return documents.release(doc);
    waiting.remove();
    this.#doc = doc;

    const left = h("div.source");
    const right = h("div.preview", { tabIndex: 0 });
    el.classList.add("markdown");
    el.append(left, right);
    const preview = (this.#preview = new Preview(right, doc, this.ctx));
    const editor = (this.#editor = new Editor(left, doc, api, state as EditorSnapshot | undefined));
    editor.onEdit = () => preview.update();
    editor.onScroll = (line) => this.#mode === "split" && preview.scrollTo(line);
    preview.onScroll = (line) => this.#mode === "split" && editor.scrollTo(line);
    this.#stop.push(
      doc.on("replaced", (text) => {
        editor.replace(text);
        preview.update();
      }),
      workbench.on("mode", (mode) => this.#setMode(mode)),
      workbench.on("tree", () => preview.update()),
    );
    this.#setMode(workbench.mode);
    if (at) this.goTo(at);
    else if (this.#mode === "split") preview.scrollTo(editor.topLine());
    this.focus();
  }

  get #mode(): Mode {
    return this.ctx.workbench.mode;
  }

  #setMode(mode: Mode): void {
    // Keep the place when switching from one side to the other.
    const line = this.#el.dataset.mode === "preview" ? this.#preview?.topLine() : this.#editor?.topLine();
    this.#el.dataset.mode = mode;
    if (this.#preview) this.#preview.visible = mode !== "edit";
    if (line && mode !== "preview") this.#editor?.scrollTo(line);
    if (line && mode !== "edit") this.#preview?.scrollTo(line);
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
    this.#editor?.jumpTo(line);
    this.#preview?.scrollTo(line);
  }

  find(): void {
    if (this.#mode === "preview") this.ctx.workbench.setMode("split");
    this.#editor?.find();
  }

  focus(): void {
    if (this.#mode !== "preview") this.#editor?.focus();
  }

  destroy(): unknown {
    this.#gone = true;
    for (const stop of this.#stop) stop();
    const state = this.#editor?.snapshot();
    if (this.#doc) this.ctx.documents.release(this.#doc);
    this.#preview?.destroy();
    this.#editor?.destroy();
    return state;
  }
}

export const markdown: ViewerFactory = (ctx) => new MarkdownViewer(ctx);
