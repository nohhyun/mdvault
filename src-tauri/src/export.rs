//! Saves a note in other formats. The window writes the content; this asks where it should go,
//! packs it, and runs LaTeX.

use crate::commands::{Failure, Reply};
use crate::print;
use crate::state::AppState;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ExportFormat {
    Html,
    Word,
    Pdf,
    Latex,
    LatexPdf,
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Word => "docx",
            Self::Latex => "tex",
            Self::Pdf | Self::LatexPdf => "pdf",
        }
    }
}

/// Holds either text or Base64.
#[derive(Debug, Deserialize, TS)]
#[ts(export, optional_fields)]
pub struct ExportFile {
    pub name: String,
    pub text: Option<String>,
    pub data: Option<String>,
}

impl ExportFile {
    fn bytes(&self) -> Reply<Vec<u8>> {
        match (&self.text, &self.data) {
            (Some(text), _) => Ok(text.clone().into_bytes()),
            (_, Some(data)) => BASE64_STANDARD.decode(data).map_err(Failure::other),
            _ => Err(Failure::other(format!("{} is empty", self.name))),
        }
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Exported {
    pub name: String,
    /// Characters that no font had, so they aren't in the PDF.
    pub missing: Vec<String>,
}

/// In the text, stands for the folder that holds the images.
const FOLDER: &str = "IMAGES-FOLDER";
const LATEX_TIME: Duration = Duration::from_secs(120);

/// Asks where to save. `None` if the reader changes their mind.
fn choose(app: &AppHandle, title: &str, format: ExportFormat) -> Reply<Option<PathBuf>> {
    let extension = format.extension();
    let name = format!("{title}.{extension}");
    #[cfg(feature = "smoke")]
    if let Some(folder) = std::env::var_os("MDVAULT_EXPORT_TO") {
        return Ok(Some(
            Path::new(&folder).join(format!("{format:?}-{name}").to_lowercase()),
        ));
    }
    app.dialog()
        .file()
        .set_can_create_directories(true)
        .set_file_name(name)
        .add_filter(extension, &[extension])
        .blocking_save_file()
        .map(|file| file.into_path().map_err(Failure::other))
        .transpose()
}

fn done(state: &AppState, target: PathBuf, missing: Vec<String>) -> Exported {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let name = name.into_owned();
    state.set_exported(target);
    Exported { name, missing }
}

#[tauri::command(async)]
pub fn export_files(
    app: AppHandle,
    state: State<AppState>,
    format: ExportFormat,
    title: String,
    files: Vec<ExportFile>,
) -> Reply<Option<Exported>> {
    let Some(target) = choose(&app, &title, format)? else {
        return Ok(None);
    };
    let main = files.first().ok_or_else(|| Failure::other("no content"))?;
    let mut missing = Vec::new();
    match format {
        ExportFormat::Html => save(&target, &main.bytes()?)?,
        ExportFormat::Word => save(&target, &pack(&files)?)?,
        ExportFormat::Latex => save_latex(&target, &files)?,
        ExportFormat::LatexPdf => {
            let (pdf, left_out) = typeset(&files)?;
            missing = left_out;
            save(&target, &pdf)?;
        }
        ExportFormat::Pdf => return Err(Failure::other("a PDF is printed, not written")),
    }
    Ok(Some(done(&state, target, missing)))
}

/// Prints what the print styles show to a file.
#[tauri::command(async)]
pub fn export_pdf(
    app: AppHandle,
    window: WebviewWindow,
    state: State<AppState>,
    title: String,
) -> Reply<Option<Exported>> {
    let Some(target) = choose(&app, &title, ExportFormat::Pdf)? else {
        return Ok(None);
    };
    let folder = Temporary::new()?;
    let file = folder.0.join("note.pdf");
    print::to_file(&window, &title, &file)?;
    // macOS doesn't say when it's done, but a PDF is complete once its end is written.
    let end = Instant::now() + Duration::from_secs(60);
    let pdf = loop {
        if let Ok(pdf) = fs::read(&file)
            && pdf[pdf.len().saturating_sub(32)..]
                .windows(5)
                .any(|w| w == b"%%EOF")
        {
            break pdf;
        }
        if Instant::now() > end {
            return Err(Failure::other("macOS didn't finish the PDF"));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    save(&target, &pdf)?;
    Ok(Some(done(&state, target, Vec::new())))
}

/// Shows the last exported file in Finder.
#[tauri::command(async)]
pub fn reveal_export(state: State<AppState>) -> Reply<()> {
    match state.exported() {
        Some(file) => crate::commands::run_open(&["-R".as_ref(), file.as_os_str()]),
        None => Ok(()),
    }
}

/// Replaces the file in one step, so a failure never leaves half of one.
fn save(target: &Path, bytes: &[u8]) -> Reply<()> {
    let failed = |e| Failure::other(format!("Could not save {}: {e}", target.display()));
    let folder = target.parent().unwrap_or(Path::new("/"));
    let temporary = folder.join(format!(".mdvault-export-{}.tmp", std::process::id()));
    fs::write(&temporary, bytes)
        .and_then(|()| fs::rename(&temporary, target))
        .map_err(|e| {
            let _ = fs::remove_file(&temporary);
            failed(e)
        })
}

fn pack(files: &[ExportFile]) -> Reply<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in files {
        zip.start_file(&file.name, zip::write::SimpleFileOptions::default())
            .map_err(Failure::other)?;
        zip.write_all(&file.bytes()?).map_err(Failure::other)?;
    }
    Ok(zip.finish().map_err(Failure::other)?.into_inner())
}

/// Image names come from the window, and must stay inside their folder.
fn plain_name(name: &str) -> bool {
    !name.starts_with('.')
        && !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
}

/// Writes the text to `main`, and the images to `folder` next to it.
fn write_latex(main: &Path, folder: &str, files: &[ExportFile]) -> Reply<()> {
    let [text, images @ ..] = files else {
        return Err(Failure::other("no content"));
    };
    if !images.is_empty() {
        let folder = main.with_file_name(folder);
        fs::create_dir_all(&folder).map_err(Failure::other)?;
        for image in images {
            if !plain_name(&image.name) {
                return Err(Failure::other(format!("invalid name: {}", image.name)));
            }
            save(&folder.join(&image.name), &image.bytes()?)?;
        }
    }
    let text = String::from_utf8(text.bytes()?).map_err(Failure::other)?;
    // Only the first: the note itself may contain the same words.
    save(main, text.replacen(FOLDER, folder, 1).as_bytes())
}

fn save_latex(target: &Path, files: &[ExportFile]) -> Reply<()> {
    let stem = target.file_stem().unwrap_or_default().to_string_lossy();
    // LaTeX reads some characters as commands.
    let folder: String = stem
        .chars()
        .map(|c| match c {
            c if c.is_alphanumeric() || matches!(c, '-' | ' ' | '.') => c,
            _ => '-',
        })
        .collect();
    write_latex(target, &format!("{folder}-images"), files)
}

/// Where installers put it. An app doesn't get the PATH of the terminal.
pub fn latex() -> Option<&'static Path> {
    [
        "/Library/TeX/texbin/xelatex",
        "/opt/homebrew/bin/xelatex",
        "/usr/local/bin/xelatex",
        "/opt/local/bin/xelatex",
    ]
    .into_iter()
    .map(Path::new)
    .find(|p| p.exists())
}

/// Returns the PDF, and the characters that no font had.
fn typeset(files: &[ExportFile]) -> Reply<(Vec<u8>, Vec<String>)> {
    let program = latex().ok_or_else(|| Failure::other("LaTeX isn't installed"))?;
    let folder = Temporary::new()?;
    write_latex(&folder.0.join("note.tex"), "images", files)?;
    // Tables and links need a second run to settle.
    for _ in 0..2 {
        run_latex(program, &folder.0)?;
    }
    let log = fs::read(folder.0.join("note.log")).unwrap_or_default();
    let pdf = fs::read(folder.0.join("note.pdf"))
        .map_err(|_| Failure::other("LaTeX didn't make a PDF"))?;
    Ok((pdf, missing_characters(&String::from_utf8_lossy(&log))))
}

fn run_latex(program: &Path, folder: &Path) -> Reply<()> {
    let mut child = Command::new(program)
        .args([
            "-interaction=nonstopmode",
            "-halt-on-error",
            "-no-shell-escape",
            "note.tex",
        ])
        .current_dir(folder)
        // No reading or writing elsewhere, and long log lines in one piece.
        .env("openin_any", "p")
        .env("openout_any", "p")
        .env("max_print_line", "1000")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(Failure::other)?;
    let end = Instant::now() + LATEX_TIME;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(Failure::other)? {
            break status;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::other("LaTeX took too long"));
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    if status.success() {
        return Ok(());
    }
    let log = fs::read(folder.join("note.log")).unwrap_or_default();
    Err(Failure::other(format!(
        "LaTeX stopped: {}",
        problem(&String::from_utf8_lossy(&log))
    )))
}

fn problem(log: &str) -> &str {
    log.lines()
        .find_map(|line| line.strip_prefix("! "))
        .unwrap_or("it didn't say why")
}

fn missing_characters(log: &str) -> Vec<String> {
    let mut found: Vec<String> = log
        .lines()
        .filter_map(|line| line.strip_prefix("Missing character: There is no "))
        .filter_map(|rest| rest.split(' ').next())
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

/// A folder that is removed again.
struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Reply<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("mdvault-export-{}-{n}", std::process::id());
        // LaTeX refuses paths that lead through a link.
        let folder = std::env::temp_dir()
            .canonicalize()
            .map_err(Failure::other)?
            .join(name);
        fs::create_dir(&folder).map_err(Failure::other)?;
        Ok(Self(folder))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, text: &str) -> ExportFile {
        ExportFile {
            name: name.into(),
            text: Some(text.into()),
            data: None,
        }
    }

    #[test]
    fn latex_source_finds_its_images() {
        let folder = Temporary::new().unwrap();
        let target = folder.0.join("50% & more_여행.tex");
        let files = [
            file("n", "{IMAGES-FOLDER/} IMAGES-FOLDER"),
            file("a-1.png", "x"),
        ];
        save_latex(&target, &files).unwrap();
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "{50- - more-여행-images/} IMAGES-FOLDER"
        );
        assert!(folder.0.join("50- - more-여행-images/a-1.png").exists());
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 2);
    }

    #[test]
    fn images_stay_in_their_folder() {
        let folder = Temporary::new().unwrap();
        for name in ["../x.png", "/x.png", ".x", "", "a/b.png"] {
            let files = [file("n", ""), file(name, "x")];
            assert!(
                save_latex(&folder.0.join("a.tex"), &files).is_err(),
                "{name}"
            );
        }
    }

    #[test]
    fn packs_a_zip() {
        let bytes = pack(&[file("[Content_Types].xml", "a"), file("word/b.xml", "é")]).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(
            zip.by_index(0).unwrap().name().unwrap(),
            "[Content_Types].xml"
        );
        let text = std::io::read_to_string(zip.by_name("word/b.xml").unwrap()).unwrap();
        assert_eq!(text, "é");
    }

    #[test]
    fn reads_the_log() {
        let log = "x\n! LaTeX Error: File `a.sty' not found.\nMissing character: There is no ⏸ (U+23F8) in font A\nMissing character: There is no ⏸ (U+23F8) in font B\n";
        assert_eq!(problem(log), "LaTeX Error: File `a.sty' not found.");
        assert_eq!(missing_characters(log), ["⏸"]);
    }
}
