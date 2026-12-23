import { describe, type RenameResult } from "../../api";
import { baseName, type Feature, some, title } from "../../workbench";

const count = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** Rename and move, with the links that point there. */
export const rename: Feature = ({ api, documents, workbench }) => {
  function report(done: string, result: RenameResult, undo: boolean, detail?: string) {
    const updated = result.updated.length > 0 ? ` and updated ${count(result.updated.length, "note")}` : "";
    const action = undo ? { label: "Undo", run: () => void workbench.run("undo-rename") } : undefined;
    workbench.notice(`${done}${updated}.`, { action, detail });
    if (result.skipped.length > 0) {
      workbench.notice(
        `Links not updated in ${some(result.skipped)}, because the note changed or couldn't be written.`,
        { bad: true },
      );
    }
  }

  async function run(from: string | null | undefined = workbench.active) {
    if (!from) return;
    const name = baseName(from);
    const start = from.length - name.length;
    const answer = await workbench.ask({
      title: `Rename or move “${title(from)}”`,
      input: from,
      select: [start, start + title(from).length],
      buttons: [{ id: "cancel", label: "Cancel" }, { id: "ok", label: "Rename", primary: true }],
    });
    let to = answer?.value.trim().replace(/\/+$/, "");
    if (answer?.button !== "ok" || !to) return;
    if (/\.md$/i.test(from) && !/\.md$/i.test(to)) to += ".md";
    if (to === from) return;

    // The plan is made from what's on disk.
    const unsaved = await documents.flush();
    if (unsaved.length > 0) {
      workbench.notice(`Resolve unsaved notes first: ${some(unsaved.map((d) => d.path))}`, { bad: true });
      return;
    }
    const plan = await api.planRename(from, to);
    const removed = await api.removed();
    const inside = removed.filter((path) => path.startsWith(`${from}/`));
    if (plan.links + plan.unchecked.length + plan.unfixable.length + inside.length > 0) {
      const body = [];
      if (plan.links > 0) {
        body.push(`${count(plan.links, "link")} in ${count(plan.notes.length, "note")} will be updated: ${some(plan.notes)}`);
      }
      if (plan.unfixable.length > 0) body.push(`These links can't be written with the new name and will break: ${some(plan.unfixable)}`);
      if (plan.unchecked.length > 0) body.push(`Links in these notes can't be checked, as they aren't downloaded or aren't UTF-8: ${some(plan.unchecked)}`);
      if (inside.length > 0) body.push(`This moves too, but links in it aren't updated, as it was removed from the vault: ${some(inside)}`);
      const confirmed = await workbench.ask({
        title: `Rename to “${to}”?`,
        body,
        buttons: [{ id: "cancel", label: "Cancel" }, { id: "ok", label: "Rename", primary: true }],
      });
      if (confirmed?.button !== "ok") return;
      await documents.flush();
    }
    const unseen = removed.length > inside.length ? "Links in items removed from the vault weren't checked." : undefined;
    report("Renamed", await api.applyRename(plan.id), true, unseen);
  }

  workbench.command("rename", { run });
  workbench.command("undo-rename", {
    run: async () => {
      await documents.flush();
      report("Rename undone", await api.undoRename(), false);
    },
  });

  const { interrupted, renameProblem } = api.info;
  if (renameProblem) {
    void workbench.ask({
      title: "The last rename may be unfinished",
      body: [
        `${renameProblem[0]!.toUpperCase()}${renameProblem.slice(1)}.`,
        "If you went back to an older mdvault, open the newer one again to finish or undo the rename.",
        "Until then nothing can be renamed. If you forget the record, that rename can't be undone, and links to the renamed file may be broken.",
      ],
      buttons: [{ id: "forget", label: "Forget It", danger: true }, { id: "keep", label: "Keep It", primary: true }],
    }).then((answer) => (answer?.button === "forget" ? api.forgetRename() : undefined))
      .catch((e) => workbench.notice(describe(e), { bad: true }));
  }
  if (interrupted) {
    void workbench.ask({
      title: "A rename was interrupted",
      body: [`“${interrupted.from}” was being renamed to “${interrupted.to}”.`],
      buttons: [{ id: "undo", label: "Undo It" }, { id: "finish", label: "Finish It", primary: true }],
    }).then(async (answer) => {
      if (answer?.button === "finish") report("Rename finished", await api.finishRename(), true);
      if (answer?.button === "undo") report("Rename undone", await api.undoRename(), false);
    }).catch((e) => workbench.notice(e.message, { bad: true }));
  }
};
