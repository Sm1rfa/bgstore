//! Network work runs on background threads and reports back through `Event`s, so the screen
//! never freezes. The app polls with `Jobs::poll()` from its idle handler.

use bgstore_core::install::{self, Layout};
use bgstore_core::manifest::Manifest;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

pub enum Event {
    /// The catalog was read: the app ids it lists, in order (or why it failed).
    Catalog { gen: u64, result: Result<Vec<String>, String> },
    /// One app's manifest was read and its signature checked.
    Manifest { gen: u64, id: String, result: Result<Box<Manifest>, String> },
    /// Every manifest of load `gen` has been read (or tried).
    LoadDone,
    Progress { id: String, done: u64, total: u64 },
    /// Install finished: Ok(true) = the store must restart to finish.
    Installed { id: String, result: Result<bool, String> },
}

pub struct Jobs {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    running: usize,
}

impl Jobs {
    pub fn new() -> Jobs {
        let (tx, rx) = channel();
        Jobs { tx, rx, running: 0 }
    }

    pub fn busy(&self) -> bool {
        self.running > 0
    }

    pub fn poll(&mut self) -> Vec<Event> {
        let evs: Vec<Event> = self.rx.try_iter().collect();
        for e in &evs {
            if matches!(e, Event::Installed { .. } | Event::LoadDone | Event::Catalog { result: Err(_), .. }) {
                self.running = self.running.saturating_sub(1);
            }
        }
        evs
    }

    /// Read the catalog, then every app's manifest. `gen` tags the answers so a refresh
    /// can ignore those of an earlier load.
    pub fn load(&mut self, gen: u64, catalog_url: String, trusted: Vec<String>) {
        let tx = self.tx.clone();
        self.running += 1;
        std::thread::spawn(move || {
            let cat = match bgstore_core::load_catalog(&catalog_url) {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(Event::Catalog { gen, result: Err(e) });
                    return;
                }
            };
            let ids: Vec<String> = cat.apps.iter().map(|a| a.id.clone()).collect();
            let _ = tx.send(Event::Catalog { gen, result: Ok(ids) });
            let keys: Vec<&str> = trusted.iter().map(String::as_str).collect();
            for entry in &cat.apps {
                let result = bgstore_core::load_manifest(entry, &catalog_url, &keys).map(Box::new);
                let _ = tx.send(Event::Manifest { gen, id: entry.id.clone(), result });
            }
            let _ = tx.send(Event::LoadDone);
        });
    }

    /// Download the package, check it, and install it.
    pub fn install(&mut self, layout: Layout, m: Manifest, deferred: Vec<String>) {
        let tx = self.tx.clone();
        self.running += 1;
        std::thread::spawn(move || {
            let id = m.id.clone();
            let zip = layout.tmp().join(format!("{id}.zip"));
            let mut last = Instant::now();
            let mut progress = |done: u64, total: u64| {
                if last.elapsed().as_millis() >= 700 || done == total {
                    last = Instant::now();
                    let _ = tx.send(Event::Progress { id: id.clone(), done, total });
                }
            };
            let result = bgstore_core::fetch::download(&m.package.url, &zip, m.package.size, &m.package.sha256, &mut progress)
                .and_then(|_| {
                    let d: Vec<&str> = deferred.iter().map(String::as_str).collect();
                    install::install(&layout, &m, &zip, &d)
                })
                .map(|o| o.restart_needed);
            let _ = std::fs::remove_file(&zip);
            let _ = tx.send(Event::Installed { id, result });
        });
    }
}
