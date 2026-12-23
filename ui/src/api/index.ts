import type { Exported } from "./types/Exported";
import type { ExportFile } from "./types/ExportFile";
import type { ExportFormat } from "./types/ExportFormat";
import type { Failure } from "./types/Failure";
import type { LinkKind } from "./types/LinkKind";
import type { LinkSuggestion } from "./types/LinkSuggestion";
import type { NoteMatches } from "./types/NoteMatches";
import type { NoteText } from "./types/NoteText";
import type { RenamePreview } from "./types/RenamePreview";
import type { RenameResult } from "./types/RenameResult";
import type { SaveResult } from "./types/SaveResult";
import type { SearchResult } from "./types/SearchResult";
import type { Session } from "./types/Session";
import type { TextFormat } from "./types/TextFormat";
import type { TreeEntry } from "./types/TreeEntry";
import type { UpdateCheck } from "./types/UpdateCheck";
import type { VaultEvent } from "./types/VaultEvent";
import type { VaultInfo } from "./types/VaultInfo";

export type {
  Exported, ExportFile, ExportFormat, Failure, LinkKind, LinkSuggestion, NoteMatches, NoteText, RenamePreview, RenameResult, SaveResult,
  SearchResult, Session, TextFormat, TreeEntry, UpdateCheck, VaultEvent, VaultInfo,
};
export type { FailureCode } from "./types/FailureCode";
export type { Kind } from "./types/Kind";
export type { Out } from "./types/Out";
export type { Snippet } from "./types/Snippet";

/** The app itself, apart from any vault. */
export interface Host {
  startup(): Promise<VaultInfo | null>;
  chooseVault(): Promise<VaultInfo | null>;
  /** Leaves without asking. Save everything first. */
  quit(): Promise<void>;
  /** A menu item was chosen, or the window's close button was pressed (`quit`). */
  onMenu(handler: (id: string) => void): void;
  onFailure(handler: (message: string) => void): void;
  vault(info: VaultInfo): Api;
  /** Asks GitHub. The only things that use the network are these first two. */
  checkUpdate(): Promise<UpdateCheck>;
  downloadUpdate(): Promise<void>;
  /** Replaces the app on disk. It keeps running until `restart`. */
  installUpdate(): Promise<void>;
  /** Leaves without asking, like `quit`. */
  restart(): Promise<void>;
  /** What changed in each version, as Markdown. */
  releaseNotes(): Promise<string>;
  /** Shows the releases in the browser. */
  openDownloads(): Promise<void>;
}

/** Everything the core can do with one vault. Failures are thrown as `Failure`. */
export interface Api {
  readonly info: VaultInfo;
  onEvent(handler: (event: VaultEvent) => void): void;
  saveSession(session: Session): Promise<void>;
  /** Folders, and the files that mdvault can show. Also folders that aren't part of the vault,
   *  if something in them is. */
  tree(): Promise<TreeEntry[]>;
  /** The other files in a folder, and what isn't part of the vault. An empty path is the top level. */
  otherFiles(folder: string): Promise<TreeEntry[]>;
  /** Adds something to the vault or removes it. Nothing on disk changes. */
  setInVault(item: string, included: boolean): Promise<void>;
  /** What was removed from the vault and still exists. */
  removed(): Promise<string[]>;
  readNote(path: string): Promise<NoteText>;
  saveNote(path: string, text: string, format: TextFormat, base: string): Promise<SaveResult>;
  createNote(path: string, text: string): Promise<void>;
  createFolder(path: string): Promise<void>;
  trash(path: string): Promise<void>;
  planRename(from: string, to: string): Promise<RenamePreview>;
  applyRename(plan: number): Promise<RenameResult>;
  undoRename(): Promise<RenameResult>;
  finishRename(): Promise<RenameResult>;
  /** Gives up a record of a rename that can't be read. */
  forgetRename(): Promise<void>;
  render(path: string, text: string): Promise<string>;
  /** `null` if a newer search has started. */
  search(query: string): Promise<SearchResult | null>;
  quickOpen(query: string): Promise<string[]>;
  completeLink(path: string, query: string, kind: LinkKind): Promise<LinkSuggestion[]>;
  pathForLink(path: string, target: string, kind: LinkKind): Promise<string>;
  headingLine(path: string, heading: string): Promise<number | null>;
  backlinks(path: string): Promise<NoteMatches[]>;
  openExternal(url: string): Promise<void>;
  openFile(path: string): Promise<void>;
  reveal(path: string): Promise<void>;
  /** Opens the print panel for what the print styles show. `title` is the name of a saved PDF. */
  print(title: string): Promise<void>;
  /** Asks where to save, then writes the files in that format. `null` if the reader cancels. */
  exportFiles(format: ExportFormat, title: string, files: ExportFile[]): Promise<Exported | null>;
  /** The same for what the print styles show. */
  exportPdf(title: string): Promise<Exported | null>;
  /** Shows the last exported file in Finder. */
  revealExport(): Promise<void>;
}

export function isFailure(e: unknown): e is Failure {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

export function describe(e: unknown): string {
  return isFailure(e) || e instanceof Error ? e.message : String(e);
}
