//! Prints the window through the Mac's own print panel, which can also save a PDF.
//! What appears on paper is decided by the print styles in the window's CSS.

use crate::commands::{Failure, Reply};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSPrintHeaderAndFooter, NSPrintInfo, NSPrintJobSavingURL, NSPrintPanelOptions, NSPrintSaveJob,
};
use objc2_foundation::{NSCopying, NSNumber, NSPoint, NSRect, NSString, NSURL};
use objc2_web_kit::WKWebView;
use std::path::{Path, PathBuf};
use tauri::WebviewWindow;

/// In points, 72 to an inch. Wide sides keep the lines short enough to read well.
const TOP: f64 = 72.0;
const BOTTOM: f64 = 76.0;
const SIDES: f64 = 83.0;

/// `title` becomes the suggested name of a PDF.
#[tauri::command]
pub fn print(window: WebviewWindow, title: String) -> Reply<()> {
    #[cfg(feature = "smoke")]
    let to = std::env::var_os("MDVAULT_PRINT_TO").map(PathBuf::from);
    #[cfg(not(feature = "smoke"))]
    let to = None;
    start(&window, title, to)
}

/// Prints to a PDF without asking anything. Returns before it's written.
pub fn to_file(window: &WebviewWindow, title: &str, file: &Path) -> Reply<()> {
    start(window, title.to_owned(), Some(file.to_owned()))
}

fn start(window: &WebviewWindow, title: String, to: Option<PathBuf>) -> Reply<()> {
    window
        .with_webview(move |webview| {
            // SAFETY: Tauri runs this on the main thread, with a valid WKWebView.
            unsafe { run(&*webview.inner().cast::<WKWebView>(), &title, to.as_deref()) }
        })
        .map_err(Failure::other)
}

unsafe fn run(webview: &WKWebView, title: &str, to: Option<&Path>) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let Some(window) = webview.window() else {
        return;
    };
    // A copy, so that these margins don't become the app's defaults.
    let info: Retained<NSPrintInfo> = NSPrintInfo::sharedPrintInfo().copy();
    info.setTopMargin(TOP);
    info.setBottomMargin(BOTTOM);
    info.setLeftMargin(SIDES);
    info.setRightMargin(SIDES);
    unsafe {
        // Page numbers and the date.
        let yes: &AnyObject = &NSNumber::new_bool(true);
        info.dictionary().insert(NSPrintHeaderAndFooter, yes);
    }
    if let Some(file) = to {
        info.setJobDisposition(unsafe { NSPrintSaveJob });
        let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
        unsafe { info.dictionary().insert(NSPrintJobSavingURL, &url) };
    }

    let operation = unsafe { webview.printOperationWithPrintInfo(&info) };
    operation.setJobTitle(Some(&NSString::from_str(title)));
    // Without a size, the web view prints nothing.
    if let Some(view) = operation.view() {
        view.setFrame(NSRect::new(NSPoint::ZERO, info.paperSize()));
    }
    let panel = operation.printPanel();
    panel.setOptions(
        panel.options()
            | NSPrintPanelOptions::ShowsPaperSize
            | NSPrintPanelOptions::ShowsOrientation
            | NSPrintPanelOptions::ShowsScaling,
    );
    if to.is_some() {
        operation.setShowsPrintPanel(false);
        operation.setShowsProgressPanel(false);
    }
    unsafe {
        operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            &window,
            None,
            None,
            std::ptr::null_mut(),
        );
    }
}
