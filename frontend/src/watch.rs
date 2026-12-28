//! The visitor's own watchlist, kept in their browser. Official figures are
//! never edited: each item only records what was followed and what it said then.

use leptos::prelude::*;
use serde::{Deserialize, Serialize};

const STORAGE_KEY: &str = "chitukuko.watchlist";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watched {
    /// "cdf" or "ppda".
    pub kind: String,
    pub key: String,
    pub title: String,
    pub district: String,
    /// The visitor's own name for it. Empty means use the official title.
    #[serde(default)]
    pub nickname: String,
    // Figures as they were when added or last marked as seen.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub budget_mwk: f64,
    #[serde(default)]
    pub spent_mwk: f64,
    #[serde(default)]
    pub url: String,
}

pub type Watchlist = RwSignal<Vec<Watched>>;

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

/// Load the saved list and keep saving it whenever it changes.
pub fn provide_watchlist() {
    let saved: Vec<Watched> = storage()
        .and_then(|s| s.get_item(STORAGE_KEY).ok().flatten())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let list: Watchlist = RwSignal::new(saved);
    Effect::new(move |previous: Option<()>| {
        let text = list.with(|l| serde_json::to_string(l));
        // Skip the first run, so a list that failed to load is not overwritten.
        if previous.is_some()
            && let (Some(store), Ok(text)) = (storage(), text)
        {
            let _ = store.set_item(STORAGE_KEY, &text);
        }
    });
    provide_context(list);
}

pub fn watchlist() -> Watchlist {
    expect_context::<Watchlist>()
}

pub fn is_watched(list: Watchlist, kind: &str, key: &str) -> bool {
    list.with(|l| l.iter().any(|w| w.kind == kind && w.key == key))
}

pub fn add(list: Watchlist, item: Watched) {
    if !is_watched(list, &item.kind, &item.key) {
        list.update(|l| l.insert(0, item));
    }
}
