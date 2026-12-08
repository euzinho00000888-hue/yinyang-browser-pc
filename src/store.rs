use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Serialize, Deserialize)]
pub struct Site {
    pub t: String,
    pub u: String,
    pub d: i64,
}

pub struct SiteStore {
    items: Mutex<Vec<Site>>,
    path: PathBuf,
    max: usize,
}

impl SiteStore {
    fn load(path: PathBuf, max: usize) -> Self {
        let items = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<Site>>(&t).ok())
            .unwrap_or_default();
        SiteStore { items: Mutex::new(items), path, max }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Site>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn persist(&self, items: &Vec<Site>) {
        let _ = std::fs::write(&self.path, serde_json::to_string(items).unwrap_or_default());
    }
    pub fn all(&self) -> Vec<Site> {
        self.lock().clone()
    }
    pub fn contains(&self, url: &str) -> bool {
        self.lock().iter().any(|s| s.u == url)
    }
    pub fn add(&self, site: Site) {
        let mut g = self.lock();
        g.retain(|s| s.u != site.u);
        g.insert(0, site);
        let max = self.max;
        g.truncate(max);
        self.persist(&g);
    }
    pub fn add_all(&self, sites: Vec<Site>) -> usize {
        let mut g = self.lock();
        let mut added = 0;
        for s in sites {
            if g.len() >= self.max {
                break;
            }
            if !g.iter().any(|x| x.u == s.u) {
                g.push(s);
                added += 1;
            }
        }
        if added > 0 {
            self.persist(&g);
        }
        added
    }
    pub fn remove(&self, url: &str) {
        let mut g = self.lock();
        g.retain(|s| s.u != url);
        self.persist(&g);
    }
    pub fn clear(&self) {
        let mut g = self.lock();
        g.clear();
        self.persist(&g);
    }
}

static BOOKMARKS: OnceLock<SiteStore> = OnceLock::new();
static HISTORY: OnceLock<SiteStore> = OnceLock::new();

pub fn init(dir: &Path) {
    let _ = BOOKMARKS.set(SiteStore::load(dir.join("bookmarks.json"), 500));
    let _ = HISTORY.set(SiteStore::load(dir.join("history.json"), 1000));
}

pub fn bookmarks() -> &'static SiteStore {
    BOOKMARKS.get().expect("store")
}

pub fn history() -> &'static SiteStore {
    HISTORY.get().expect("store")
}
