//! Turns macOS file events into batches of vault paths.

use crate::{Change, ChangeHandler, Error, RelPath, Result, WatchGuard};
use notify::{Event, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

/// Send a batch once events have been quiet for this long...
const QUIET: Duration = Duration::from_millis(100);
/// ...or once the first event has waited this long.
const LONGEST: Duration = Duration::from_millis(500);
/// Beyond this many paths, a fresh scan is cheaper.
const MANY: usize = 2000;

pub fn watch(root: &Path, on_change: ChangeHandler) -> Result<WatchGuard> {
    let (send, receive) = channel::<notify::Result<Event>>();
    let fail = |e: notify::Error| Error::Watch(e.to_string());
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = send.send(event);
    })
    .map_err(fail)?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(fail)?;

    let root = root.to_owned();
    // Ends by itself when the watcher, and with it the sender, is dropped.
    thread::spawn(move || {
        while let Ok(first) = receive.recv() {
            let started = Instant::now();
            let mut batch = Batch::default();
            batch.add(&root, first);
            loop {
                let left = LONGEST.saturating_sub(started.elapsed());
                match receive.recv_timeout(QUIET.min(left)) {
                    Ok(event) => batch.add(&root, event),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                if left.is_zero() {
                    break;
                }
            }
            if let Some(change) = batch.finish() {
                on_change(change);
            }
        }
    });
    Ok(WatchGuard(Box::new(watcher)))
}

#[derive(Default)]
struct Batch {
    paths: BTreeSet<RelPath>,
    rescan: bool,
}

impl Batch {
    fn add(&mut self, root: &Path, event: notify::Result<Event>) {
        let Ok(event) = event else {
            self.rescan = true;
            return;
        };
        if event.need_rescan() {
            self.rescan = true;
        }
        if event.kind.is_access() {
            return;
        }
        for path in event.paths {
            let Some(path) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                continue;
            };
            // Hidden files are not valid paths, which drops them here.
            if let Ok(path) = RelPath::new(path) {
                self.paths.insert(path);
            }
        }
    }

    fn finish(self) -> Option<Change> {
        if self.rescan || self.paths.len() > MANY {
            Some(Change::Rescan)
        } else if self.paths.is_empty() {
            None
        } else {
            Some(Change::Paths(self.paths.into_iter().collect()))
        }
    }
}
