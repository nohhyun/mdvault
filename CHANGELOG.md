# Changelog

What's under a version here becomes its release notes, on GitHub and inside mdvault.

## 0.3.0-beta.4

- Show Only Notes, in the tree's right-click menu, hides every file that isn't a note, and folders such as `node_modules`. The files stay in the vault. It is remembered for each vault.

## 0.3.0-beta.3

- Math: `$E = mc^2$` within a line and `$$…$$` on its own are typeset, on screen, in print and in every export. Word and LaTeX keep the source of a formula they can't have, and a notice says which.
- Mermaid diagrams are drawn, on screen, in print and in every export.
- Very large folders open much faster and use less memory.
- Remove from Vault, in the tree's right-click menu, leaves a file or folder out without touching it on disk. Show Removed Items brings it back into view, with Add to Vault.
- Folders that programs fill, such as `node_modules`, are left out by themselves. They are shown dimmed and can be added.
- Show Hidden Folders, in the same menu, shows folders such as `.git`. They can't be added.
- The same menu copies the path of a file or folder.
- Go to File and link suggestions no longer offer files that mdvault can't show, such as Word files, unless a note links to them.
- A note that ends in a long table no longer jumps when it is shown again.

## 0.3.0-beta.2

- Check for Updates… says so in a green box if you are on the latest version.

## 0.3.0-beta.1

- File > Export saves a note as a web page, a Word file that also opens in Google Docs, a PDF, or LaTeX. With LaTeX installed, it can also typeset the PDF.
- Help > Release Notes shows what changed in each version.
- Include Preview Versions, in the mdvault menu, makes Check for Updates… offer versions that aren't finished yet. It is off unless you turn it on.
- File > Print… (⇧⌘P) prints a note like a page of a book, with page numbers. The print window can also save it as a PDF.

## 0.2.0

- Check for Updates… in the mdvault menu gets new versions from GitHub. mdvault only goes online when you choose it.
- Notes open formatted. Edit, at the top left, shows the Markdown source.
- Cmd+F finds text in the formatted note.
- New icon, and an installer.
- If the record of an interrupted rename can't be read, mdvault now says so instead of ignoring it.
