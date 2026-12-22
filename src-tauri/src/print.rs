//! Prints the window through the Mac's own print panel, which can also save a PDF.
//! What appears on paper is decided by the print styles in the window's CSS.

use crate::commands::{Failure, Reply};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSPrintHeaderAndFooter, NSPrintInfo, NSPrintPanelOptions};
use objc2_foundation::{NSCopying, NSNumber, NSPoint, NSRect, NSString};
use objc2_web_kit::WKWebView;
use tauri::WebviewWindow;

/// In points, 72 to an inch. Wide sides keep the lines short enough to read well.
const TOP: f64 = 72.0;
const BOTTOM: f64 = 76.0;
const SIDES: f64 = 83.0;

/// `title` becomes the suggested name of a PDF.
#[tauri::command]
pub fn print(window: WebviewWindow, title: String) -> Reply<()> {
    window
        .with_webview(move |webview| {
            // SAFETY: Tauri runs this on the main thread, with a valid WKWebView.
            unsafe { run(&*webview.inner().cast::<WKWebView>(), &title) }
        })
        .map_err(Failure::other)
}

unsafe fn run(webview: &WKWebView, title: &str) {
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
    #[cfg(feature = "smoke")]
    let file = std::env::var("MDVAULT_PRINT_TO").ok();
    #[cfg(feature = "smoke")]
    if let Some(file) = &file {
        use objc2_app_kit::{NSPrintJobSavingURL, NSPrintSaveJob};
        info.setJobDisposition(unsafe { NSPrintSaveJob });
        let url = objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(file));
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
    #[cfg(feature = "smoke")]
    if file.is_some() {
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
