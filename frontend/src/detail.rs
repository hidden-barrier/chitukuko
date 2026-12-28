//! A page for one CDF project, opened by a `#cdf/ID` link.

use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

use crate::projects::fmt_mwk;
use crate::watch::{self, Watched};

#[derive(Clone, Deserialize)]
struct Project {
    id: u64,
    name: String,
    description: String,
    district: String,
    constituency: String,
    location: String,
    sector: String,
    status_label: String,
    budget_mwk: f64,
    spent_mwk: f64,
    progress: u8,
    start_date: String,
    end_date: String,
    flags: Vec<String>,
}

#[derive(Clone, Deserialize)]
struct Change {
    date: String,
    field: String,
    from: String,
    to: String,
}

#[derive(Clone, Deserialize)]
struct Detail {
    project: Project,
    changes: Vec<Change>,
    fetched_at: String,
}

fn id_from_hash() -> Option<u64> {
    let hash = window().location().hash().ok()?;
    hash.strip_prefix("#cdf/")?.parse().ok()
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn fetch_detail(id: u64) -> Result<Detail, String> {
    let resp = Request::get(&format!("/api/cdf/projects/{id}"))
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if resp.status() == 404 {
        return Err("That project is not on the CDF dashboard list.".to_string());
    }
    if !resp.ok() {
        return Err(format!("Could not load the project: HTTP {}", resp.status()));
    }
    resp.json::<Detail>()
        .await
        .map_err(|e| format!("Bad project data from the server: {e}"))
}

fn body(d: Detail, watched: watch::Watchlist) -> impl IntoView {
    let p = d.project;
    let item = Watched {
        kind: "cdf".to_string(),
        key: p.id.to_string(),
        title: p.name.clone(),
        district: p.district.clone(),
        nickname: String::new(),
        status: p.status_label.clone(),
        progress: p.progress,
        budget_mwk: p.budget_mwk,
        spent_mwk: p.spent_mwk,
        url: String::new(),
    };
    let key = item.key.clone();
    let following = move || watch::is_watched(watched, "cdf", &key);
    let label = following.clone();
    let link = window().location().href().unwrap_or_default();
    let message = format!(
        "{}\n{} | {}, {}% complete\nBudget {}\n{}",
        p.name,
        p.district,
        p.status_label,
        p.progress,
        fmt_mwk(p.budget_mwk),
        link,
    );
    let share = format!("https://wa.me/?text={}", encode(&message));
    let changes = if d.changes.is_empty() {
        view! { <p class="muted">"No changes recorded yet."</p> }.into_any()
    } else {
        view! {
            <ul>
                {d.changes
                    .into_iter()
                    .map(|c| {
                        view! {
                            <li>{format!("{}: {} changed from {} to {}", c.date, c.field, c.from, c.to)}</li>
                        }
                    })
                    .collect_view()}
            </ul>
        }
        .into_any()
    };

    view! {
        <h2>{p.name.clone()}</h2>
        <p class="muted">
            {format!("{} | {} | {}", p.district, p.constituency, p.location)}
        </p>
        {p.flags
            .into_iter()
            .map(|f| view! { <div><span class="badge badge-stalled">{f}</span></div> })
            .collect_view()}
        <p>{p.description}</p>
        <ul>
            <li>{format!("Status: {}", p.status_label)}</li>
            <li>{format!("Progress: {}%", p.progress)}</li>
            <li>{format!("Budget: {}", fmt_mwk(p.budget_mwk))}</li>
            <li>{format!("Spent: {}", fmt_mwk(p.spent_mwk))}</li>
            <li>{format!("Sector: {}", p.sector)}</li>
            <li>{format!("Dates: {} to {}", p.start_date, p.end_date)}</li>
        </ul>
        <div class="detail-actions">
            <button
                class="btn btn-quiet"
                disabled=following
                on:click=move |_| watch::add(watched, item.clone())
            >
                {move || if label() { "In tracker" } else { "Add to tracker" }}
            </button>
            <a class="btn" href=share target="_blank" rel="noopener">"Share on WhatsApp"</a>
        </div>
        <label class="field">
            <span>"Link to this project"</span>
            <input type="text" readonly prop:value=link />
        </label>
        <h3>"Change history"</h3>
        {changes}
        <p class="muted small">
            {format!(
                "Figures as published on the CDF dashboard, downloaded {}. Flags mean a figure is worth checking, not that anything is wrong.",
                d.fetched_at,
            )}
        </p>
    }
}

#[component]
pub fn ProjectDetail() -> impl IntoView {
    let watched = watch::watchlist();
    let (id, set_id) = signal(id_from_hash());
    let (detail, set_detail) = signal(None::<Result<Detail, String>>);

    let listener = window_event_listener(leptos::ev::hashchange, move |_| {
        set_id.set(id_from_hash());
    });
    on_cleanup(move || listener.remove());

    Effect::new(move |_| {
        let wanted = id.get();
        set_detail.set(None);
        let Some(wanted) = wanted else { return };
        spawn_local(async move {
            let result = fetch_detail(wanted).await;
            // Ignore a late answer for a project that is no longer open.
            if id.get_untracked() == Some(wanted) {
                set_detail.set(Some(result));
            }
        });
    });

    let close = move |_| {
        let _ = window().location().set_hash("");
    };

    view! {
        <Show when=move || id.get().is_some()>
            <div class="detail-overlay" role="dialog" aria-modal="true" aria-label="Project details">
                <div class="detail-card">
                    <div class="detail-actions">
                        <button class="btn btn-quiet" on:click=close>"Close"</button>
                    </div>
                    {move || match detail.get() {
                        None => view! { <p class="muted">"Loading project..."</p> }.into_any(),
                        Some(Err(e)) => view! { <div class="error">{e}</div> }.into_any(),
                        Some(Ok(d)) => body(d, watched).into_any(),
                    }}
                </div>
            </div>
        </Show>
    }
}
