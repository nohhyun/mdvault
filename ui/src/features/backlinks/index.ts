import { debounce, h, marked } from "../../dom";
import { type Feature, title } from "../../workbench";
import { describe } from "../../api";

/** Notes that link to the current file. */
export const backlinks: Feature = ({ api, documents, workbench }) => {
  const heading = h("h2", {}, "Backlinks");
  const list = h("div.results");
  workbench.setRightPanel(h("div.backlinks", {}, heading, list));
  let shown = false;

  async function update() {
    if (!shown) return;
    const path = workbench.active;
    if (!path) return list.replaceChildren();
    try {
      const notes = await api.backlinks(path);
      if (path !== workbench.active) return;
      if (notes.length === 0) return list.replaceChildren(h("p.info", {}, "No notes link here."));
      list.replaceChildren(...notes.map((note) => h("section", {},
        h("h3", { title: note.path }, title(note.path), h("span.hint", {}, workbench.hint(note.path))),
        ...note.lines.map((line) => h("button.result", {
          onclick: (e: MouseEvent) =>
            void workbench.openFile({ path: note.path, at: { line: line.line }, newTab: e.metaKey }),
        }, marked(line.text, line.start, line.end))))));
    } catch (e) {
      list.replaceChildren(h("p.info", {}, describe(e)));
    }
  }

  const later = debounce(100, () => void update());
  workbench.on("active", later);
  documents.on("status", (doc) => doc.status === "clean" && later());
  api.onEvent(later);
  workbench.command("toggle-backlinks", {
    keys: "mod+shift+b",
    run: () => {
      shown = workbench.toggleRight();
      return update();
    },
  });
};
