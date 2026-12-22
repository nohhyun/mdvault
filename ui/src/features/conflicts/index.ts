import type { Doc } from "../../documents";
import { h } from "../../dom";
import type { Feature } from "../../workbench";

/** The bar above a note that needs a decision. */
export const conflicts: Feature = ({ documents, workbench }) => {
  const bar = h("div.conflict", { hidden: true });
  workbench.addBar(bar);

  const button = (label: string, run: () => Promise<unknown>) =>
    h("button", { onclick: () => run().catch((e) => workbench.notice(e.message, { bad: true })) }, label);

  function draw(doc: Doc | undefined) {
    bar.hidden = true;
    if (doc?.status === "conflict") {
      bar.replaceChildren(
        "This note changed on disk while you were editing it.",
        button("Keep Mine", () => doc.keepMine()),
        button("Use Disk Version", () => doc.useDisk()),
        button("Save Both", async () => workbench.notice(`Your version is in “${await doc.saveBoth()}”.`)),
      );
      bar.hidden = false;
    } else if (doc?.status === "missing") {
      bar.replaceChildren("This note was deleted or moved.", button("Save It Again", () => doc.restore()));
      bar.hidden = false;
    } else if (doc?.status === "failed") {
      bar.replaceChildren(`Couldn't save: ${doc.error}`, button("Try Again", () => doc.save()));
      bar.hidden = false;
    }
  }

  documents.on("status", (doc) => doc.path === workbench.active && draw(doc));
  workbench.on("active", (path) => draw(path ? documents.find(path) : undefined));
};
