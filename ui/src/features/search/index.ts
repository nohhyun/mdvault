import { debounce, h, marked } from "../../dom";
import { type Feature, title } from "../../workbench";
import { describe } from "../../api";

/** Full-text search across the vault. */
export const search: Feature = ({ api, workbench }) => {
  const field = h("input", { type: "search", placeholder: "Search all notes", spellcheck: false });
  const info = h("p.info");
  const list = h("div.results");
  workbench.addLeftPanel("search", "Search", h("div.search", {}, field, info, list), () => field.select());

  async function run() {
    const query = field.value.trim();
    if (!query) {
      info.textContent = "";
      list.replaceChildren();
      return;
    }
    try {
      const found = await api.search(query);
      if (!found || field.value.trim() !== query) return;
      const lines = found.notes.reduce((n, note) => n + note.lines.length, 0);
      const parts = [lines === 0 ? "No matches" : `${lines}${found.more ? "+" : ""} matching lines`];
      if (found.skipped > 0) parts.push(`${found.skipped} notes not searched`);
      info.textContent = parts.join(" · ");
      info.title = found.skipped > 0 ? "Notes that aren't downloaded or aren't UTF-8 text" : "";
      list.replaceChildren(...found.notes.map((note) => h("section", {},
        h("h3", { title: note.path }, title(note.path), h("span.hint", {}, workbench.hint(note.path))),
        ...note.lines.map((line) => h("button.result", {
          onclick: (e: MouseEvent) =>
            void workbench.openFile({ path: note.path, at: { line: line.line }, newTab: e.metaKey }),
        }, marked(line.text, line.start, line.end))))));
    } catch (e) {
      info.textContent = describe(e);
    }
  }

  const later = debounce(60, () => void run());
  field.oninput = later;
  api.onEvent((event) => event.type === "ready" && later());
  workbench.command("search", {
    keys: "mod+shift+f",
    run: () => {
      workbench.showPanel("search");
      field.focus();
    },
  });
};
