import type { Api, Exported, ExportFormat } from "../../../api";
import type { Doc } from "../../../documents";
import { notice, title } from "../../../workbench";
import { finishedNote } from "../note";
import { layOut } from "../print";
import { toHtml } from "./html";
import { toLatex } from "./latex";
import { readNote } from "./model";
import { diagramsToImages, loadPictures } from "./pictures";
import { type Part, toWord } from "./word";

/** Saves a copy in another format, wherever the reader chooses. The note itself isn't touched. */
export async function exportNote(api: Api, doc: Doc, format: ExportFormat): Promise<void> {
  const name = title(doc.path);
  let failed: string[] = [];
  let note: HTMLElement;
  let done: Exported | null;
  if (format === "pdf") {
    note = await layOut(api, doc);
    done = await api.exportPdf(name);
  } else {
    note = await finishedNote(api, doc);
    if (format !== "html") diagramsToImages(note);
    const loaded = await loadPictures(note);
    failed = loaded.failed;
    done = await api.exportFiles(format, name, convert(note, name, format, loaded.pictures));
  }
  if (!done) return;
  const undrawn = [...note.querySelectorAll<HTMLElement>("[data-problem]")].map((el) => el.dataset.problem);
  const problems = [
    failed.length > 0 ? `These images couldn't be read: ${failed.join(", ")}.` : "",
    undrawn.length > 0 ? `Kept as source, because of mistakes: ${undrawn.join(" ")}` : "",
    done.missing.length > 0 ? `The fonts don't have these characters, so they're left out: ${done.missing.join(" ")}` : "",
  ].filter(Boolean).join(" ");
  notice(`Exported ${done.name}. ${problems}`.trim(), {
    bad: problems !== "", action: { label: "Show in Finder", run: () => void api.revealExport() },
  });
}

function convert(note: HTMLElement, name: string, format: ExportFormat, pictures: Awaited<ReturnType<typeof loadPictures>>["pictures"]): Part[] {
  if (format === "html") return [{ name: "page.html", text: toHtml(note, name, pictures) }];
  const blocks = readNote(note, pictures);
  if (format === "word") return toWord(blocks, name);
  const latex = toLatex(blocks);
  return [{ name: "note.tex", text: latex.text }, ...latex.pictures.map(({ name, data }) => ({ name, data }))];
}
