import { autocompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { Annotation, EditorState, type Extension, StateEffect, Transaction } from "@codemirror/state";
import { drawSelection, EditorView, highlightActiveLine, keymap } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import type { Api, LinkKind } from "../../api";
import type { Doc } from "../../documents";

/** Text, selection and undo history. */
export type EditorSnapshot = EditorState;

/** Marks changes that come from the disk, not from the user. */
const fromDisk = Annotation.define<boolean>();

const style = HighlightStyle.define([
  { tag: tags.heading1, fontWeight: "700", fontSize: "1.35em" },
  { tag: tags.heading2, fontWeight: "700", fontSize: "1.2em" },
  { tag: tags.heading, fontWeight: "700" },
  { tag: tags.strong, fontWeight: "700" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through" },
  { tag: [tags.link, tags.url], color: "var(--link)" },
  { tag: tags.monospace, color: "var(--code)" },
  { tag: [tags.processingInstruction, tags.contentSeparator, tags.meta, tags.comment], color: "var(--faint)" },
  { tag: tags.quote, color: "var(--soft)" },
  { tag: [tags.keyword, tags.operatorKeyword], color: "var(--hl-keyword)" },
  { tag: [tags.string, tags.special(tags.string)], color: "var(--hl-string)" },
  { tag: [tags.number, tags.bool, tags.atom], color: "var(--hl-number)" },
  { tag: [tags.typeName, tags.className], color: "var(--hl-type)" },
]);

export class Editor {
  onEdit: () => void = () => {};
  #view: EditorView;
  #doc: Doc;

  constructor(parent: HTMLElement, doc: Doc, api: Api, before?: EditorSnapshot) {
    this.#doc = doc;
    const text = doc.text;
    const extensions = this.#extensions(api);
    let state = EditorState.create({ doc: this.#lines(text), extensions });
    // Keeps the text, selection and undo history, but the old handlers belong to an editor
    // and a document that are gone: edits reported there would never be saved.
    if (before) state = before.update({ effects: StateEffect.reconfigure.of(extensions) }).state;
    this.#view = new EditorView({ state, parent });
    if (this.#text() !== text) this.replace(text);
    doc.busy = () => this.#view.composing;
  }

  /** Splits only at `\n`. Any `\r` stays in its line, so mixed line endings survive. */
  #lines(text: string) {
    return EditorState.create({ extensions: EditorState.lineSeparator.of("\n") }).toText(text);
  }

  #text(): string {
    return this.#view.state.doc.toString();
  }

  #extensions(api: Api): Extension {
    const doc = this.#doc;
    return [
      EditorState.lineSeparator.of("\n"),
      EditorState.readOnly.of(!doc.editable),
      EditorView.contentAttributes.of({ spellcheck: "true", autocorrect: "off", autocapitalize: "off" }),
      EditorView.clipboardInputFilter.of((text) => text.replace(/\r\n?/g, "\n")),
      history(),
      drawSelection(),
      highlightActiveLine(),
      highlightSelectionMatches(),
      search({ top: true }),
      EditorView.lineWrapping,
      markdown({ base: markdownLanguage, codeLanguages: languages, completeHTMLTags: false }),
      syntaxHighlighting(style),
      autocompletion({ override: [completeLinks(api, () => doc.path)], icons: false }),
      keymap.of([...searchKeymap, ...defaultKeymap, ...historyKeymap, indentWithTab]),
      EditorView.updateListener.of((update) => {
        if (!update.docChanged) return;
        if (update.transactions.every((t) => t.annotation(fromDisk))) return;
        const now = update.state.doc;
        doc.edited(() => now.toString());
        this.onEdit();
      }),
    ];
  }

  /** Changes only the part that differs, so the cursor and scroll position stay put. */
  replace(text: string): void {
    const old = this.#text();
    if (old === text) return;
    let start = 0;
    const shortest = Math.min(old.length, text.length);
    while (start < shortest && old.charCodeAt(start) === text.charCodeAt(start)) start++;
    let end = 0;
    while (end < shortest - start && old.charCodeAt(old.length - 1 - end) === text.charCodeAt(text.length - 1 - end)) end++;
    this.#view.dispatch({
      changes: { from: start, to: old.length - end, insert: this.#lines(text.slice(start, text.length - end)) },
      annotations: [fromDisk.of(true), Transaction.addToHistory.of(false)],
    });
  }

  topLine(): number {
    const view = this.#view;
    const top = view.scrollDOM.getBoundingClientRect().top - view.documentTop;
    const block = view.lineBlockAtHeight(top);
    const part = block.height > 0 ? Math.min(1, Math.max(0, (top - block.top) / block.height)) : 0;
    return view.state.doc.lineAt(block.from).number + part;
  }

  /** Leaves the cursor where it is. */
  scrollTo(line: number): void {
    const { doc } = this.#view.state;
    const at = doc.line(Math.min(doc.lines, Math.max(1, Math.floor(line)))).from;
    const inside = (line % 1) * this.#view.lineBlockAt(at).height;
    this.#view.dispatch({ effects: EditorView.scrollIntoView(at, { y: "start", yMargin: -inside }) });
  }

  jumpTo(line: number): void {
    const { doc } = this.#view.state;
    const at = doc.line(Math.min(doc.lines, Math.max(1, line))).from;
    this.#view.dispatch({ selection: { anchor: at }, effects: EditorView.scrollIntoView(at, { y: "start", yMargin: 40 }) });
  }

  find(): void {
    openSearchPanel(this.#view);
  }

  focus(): void {
    this.#view.focus();
  }

  snapshot(): EditorSnapshot {
    return this.#view.state;
  }

  destroy(): void {
    this.#view.destroy();
  }
}

/** Offers files after `[[` and `](`. */
function completeLinks(api: Api, path: () => string) {
  return async (context: CompletionContext): Promise<CompletionResult | null> => {
    const wiki = context.matchBefore(/\[\[[^\]\n|#]*$/);
    const inline = wiki ? null : context.matchBefore(/\]\([^)\s#]*$/);
    const found = wiki ?? inline;
    if (!found) return null;
    const kind: LinkKind = wiki ? "wiki" : "markdown";
    const from = found.from + 2;
    const query = found.text.slice(2);
    if (/^[a-z]+:/i.test(query)) return null;
    const suggestions = await api.completeLink(path(), query, kind);
    if (context.aborted) return null;
    const close = wiki ? "]]" : ")";
    return {
      from,
      // The core has filtered and ranked these already.
      filter: false,
      options: suggestions.map(({ path, insert }) => ({
        label: path,
        apply: (view: EditorView, _: unknown, from: number, to: number) => {
          const closed = view.state.sliceDoc(to, to + close.length) === close;
          const text = closed ? insert : insert + close;
          view.dispatch({
            changes: { from, to, insert: text },
            selection: { anchor: from + insert.length + close.length },
            userEvent: "input.complete",
          });
        },
      })),
    };
  };
}
