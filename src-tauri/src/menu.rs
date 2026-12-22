//! The menu bar. App items send their id to the window, which runs the command of that name.

use tauri::menu::{Menu, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Wry};

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str, keys: &str| {
        let item = MenuItemBuilder::with_id(id, text);
        if keys.is_empty() {
            item.build(app)
        } else {
            item.accelerator(keys).build(app)
        }
    };
    let app_menu = SubmenuBuilder::new(app, "mdvault")
        .about(None)
        .item(&item("check-updates", "Check for Updates…", "")?)
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        // Not the standard item, which would quit without waiting for saves.
        .item(&item("quit", "Quit mdvault", "Cmd+Q")?)
        .build()?;
    let mut export = SubmenuBuilder::new(app, "Export")
        .item(&item("export-html", "Web Page…", "")?)
        .item(&item("export-word", "Word or Google Docs…", "")?)
        .item(&item("export-pdf", "PDF…", "")?)
        .separator();
    if crate::export::latex().is_some() {
        export = export.item(&item("export-latex-pdf", "PDF, Typeset with LaTeX…", "")?);
    }
    let export = export
        .item(&item("export-latex", "LaTeX Source…", "")?)
        .build()?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&item("new-note", "New Note", "Cmd+N")?)
        .item(&item("open-vault", "Open Vault…", "Cmd+O")?)
        .separator()
        .item(&item("save", "Save", "Cmd+S")?)
        .item(&item("rename", "Rename or Move…", "")?)
        .item(&item("undo-rename", "Undo Last Rename", "")?)
        .separator()
        .item(&export)
        .item(&item("print", "Print…", "Cmd+Shift+P")?)
        .separator()
        .item(&item("close-tab", "Close Tab", "Cmd+W")?)
        .build()?;
    // Undo and redo are left to the editor, which keeps its own history.
    let edit = SubmenuBuilder::new(app, "Edit")
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(&item("find", "Find in Note", "Cmd+F")?)
        .item(&item("search", "Search Vault", "Cmd+Shift+F")?)
        .build()?;
    let view = SubmenuBuilder::new(app, "View")
        .item(&item("switcher", "Go to File…", "Cmd+P")?)
        .item(&item("back", "Back", "Cmd+[")?)
        .item(&item("forward", "Forward", "Cmd+]")?)
        .separator()
        .item(&item("toggle-edit", "Edit or Show Formatted", "Cmd+E")?)
        .item(&item(
            "toggle-backlinks",
            "Show or Hide Backlinks",
            "Cmd+Shift+B",
        )?)
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .fullscreen()
        .build()?;
    let help = SubmenuBuilder::new(app, "Help")
        .item(&item("release-notes", "Release Notes", "")?)
        .build()?;
    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &window, &help])
}
