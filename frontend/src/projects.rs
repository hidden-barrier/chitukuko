use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

use crate::watch::{self, Watched};

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Council {
    name: String,
    region: String,
    kind: String,
    constituencies: u32,
    allocation_mwk: f64,
    population: Option<u64>,
    allocation_per_person_mwk: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct CdfLine {
    label: String,
    amount_mwk: f64,
    share_pct: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct CdfInfo {
    per_constituency_mwk: f64,
    total_mwk: f64,
    constituencies: u32,
    wards: u32,
    lines: Vec<CdfLine>,
}

#[derive(Clone, Debug, Deserialize)]
struct Reference {
    cdf: CdfInfo,
    councils: Vec<Council>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct CdfProject {
    id: u64,
    name: String,
    description: String,
    district: String,
    region: String,
    constituency: String,
    location: String,
    coverage: String,
    sector: String,
    category: String,
    status: String,
    status_label: String,
    budget_mwk: f64,
    spent_mwk: f64,
    progress: u8,
    financial_year: String,
    start_date: String,
    end_date: String,
    url: String,
    #[serde(default)]
    flags: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct CdfSnapshot {
    projects: Vec<CdfProject>,
    count: usize,
    fetched_at: String,
    source: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Notice {
    kind: String,
    kind_label: String,
    title: String,
    institution: String,
    reference: String,
    publish_date: String,
    closing_date: String,
    financial_year: String,
    url: String,
    council: bool,
    district: String,
}

#[derive(Clone, Debug, Deserialize)]
struct PpdaSnapshot {
    notices: Vec<Notice>,
    fetched_at: String,
    source: String,
}

fn watch_cdf(p: &CdfProject) -> Watched {
    Watched {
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
    }
}

/// PPDA notices have no ID, so these three fields identify one.
fn notice_key(n: &Notice) -> String {
    format!("{}|{}|{}", n.kind, n.reference, n.title)
}

fn watch_notice(n: &Notice) -> Watched {
    Watched {
        kind: "ppda".to_string(),
        key: notice_key(n),
        title: n.title.clone(),
        district: n.district.clone(),
        nickname: String::new(),
        status: n.kind_label.clone(),
        progress: 0,
        budget_mwk: 0.0,
        spent_mwk: 0.0,
        url: n.url.clone(),
    }
}

fn cdf_badge_class(status: &str) -> &'static str {
    match status {
        "completed_practical_completion" | "closed_fully_completed" | "operational_in_use"
        | "under_defects_liability" => "badge-done",
        "contractor_awarded" | "mobilization" | "implementation_ongoing" | "under_construction"
        | "commissioning" => "badge-active",
        "procurement_stage" | "procurement_tendering" => "badge-tender",
        "stalled_suspended" | "abandoned" | "delayed" => "badge-stalled",
        _ => "badge-planned",
    }
}

fn group_thousands(n: i64) -> String {
    let neg = n < 0;
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

pub(crate) fn fmt_mwk(v: f64) -> String {
    if !v.is_finite() {
        return "-".to_string();
    }
    let a = v.abs();
    let trim = |x: f64, digits: usize| -> String {
        let s = format!("{x:.digits$}");
        let s = if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        };
        s
    };
    if a >= 1e12 {
        format!("K{} trillion", trim(v / 1e12, 2))
    } else if a >= 1e9 {
        format!("K{} billion", trim(v / 1e9, 2))
    } else if a >= 1e6 {
        format!("K{} million", trim(v / 1e6, 1))
    } else {
        format!("K{}", group_thousands(v.round() as i64))
    }
}

async fn server_error(resp: gloo_net::http::Response) -> String {
    let status = resp.status();
    match resp.json::<serde_json::Value>().await {
        Ok(v) => v
            .get("error")
            .and_then(|e| e.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Server error: HTTP {status}")),
        Err(_) => format!("Server error: HTTP {status}"),
    }
}

async fn fetch_reference() -> Result<Reference, String> {
    let resp = Request::get("/api/reference")
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if !resp.ok() {
        return Err(server_error(resp).await);
    }
    resp.json::<Reference>()
        .await
        .map_err(|e| format!("Bad reference data from the server: {e}"))
}

async fn fetch_cdf() -> Result<CdfSnapshot, String> {
    let resp = Request::get("/api/cdf/projects")
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if !resp.ok() {
        return Err(server_error(resp).await);
    }
    resp.json::<CdfSnapshot>()
        .await
        .map_err(|e| format!("Bad CDF dashboard data from the server: {e}"))
}

async fn fetch_ppda() -> Result<PpdaSnapshot, String> {
    let resp = Request::get("/api/ppda/notices")
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if !resp.ok() {
        return Err(server_error(resp).await);
    }
    resp.json::<PpdaSnapshot>()
        .await
        .map_err(|e| format!("Bad PPDA data from the server: {e}"))
}

#[component]
pub fn ProjectsTracker() -> impl IntoView {
    let watched = watch::watchlist();
    let (reference, set_reference) = signal(None::<Reference>);
    let (ref_error, set_ref_error) = signal(None::<String>);
    let (section, set_section) = signal(String::from("tracker"));
    let (cdf, set_cdf) = signal(None::<CdfSnapshot>);
    let (cdf_loading, set_cdf_loading) = signal(true);
    let (cdf_error, set_cdf_error) = signal(None::<String>);
    let (cdf_district, set_cdf_district) = signal(String::from("All"));
    let (cdf_status, set_cdf_status) = signal(String::from("All"));
    let (cdf_sector, set_cdf_sector) = signal(String::from("All"));
    let (cdf_search, set_cdf_search) = signal(String::new());
    let (cdf_limit, set_cdf_limit) = signal(20usize);
    let (flagged_only, set_flagged_only) = signal(false);
    let (ppda, set_ppda) = signal(None::<PpdaSnapshot>);
    let (ppda_loading, set_ppda_loading) = signal(true);
    let (ppda_error, set_ppda_error) = signal(None::<String>);
    let (ppda_kind, set_ppda_kind) = signal(String::from("all"));
    let (ppda_scope, set_ppda_scope) = signal(String::from("councils"));
    let (ppda_search, set_ppda_search) = signal(String::new());
    let (ppda_limit, set_ppda_limit) = signal(20usize);

    spawn_local(async move {
        match fetch_reference().await {
            Ok(r) => set_reference.set(Some(r)),
            Err(e) => set_ref_error.set(Some(e)),
        }
    });
    spawn_local(async move {
        match fetch_cdf().await {
            Ok(s) => {
                set_cdf.set(Some(s));
                set_cdf_error.set(None);
            }
            Err(e) => set_cdf_error.set(Some(e)),
        }
        set_cdf_loading.set(false);
    });
    spawn_local(async move {
        match fetch_ppda().await {
            Ok(s) => {
                set_ppda.set(Some(s));
                set_ppda_error.set(None);
            }
            Err(e) => set_ppda_error.set(Some(e)),
        }
        set_ppda_loading.set(false);
    });

    // CDF projects with council, status and search filters, but not the sector filter.
    let cdf_base = move || -> Vec<CdfProject> {
        let Some(snap) = cdf.get() else {
            return Vec::new();
        };
        let f_district = cdf_district.get();
        let f_status = cdf_status.get();
        let q = cdf_search.get().trim().to_lowercase();
        snap.projects
            .into_iter()
            .filter(|p| {
                (f_district == "All" || p.district == f_district)
                    && (f_status == "All" || p.status == f_status)
                    && (q.is_empty()
                        || p.name.to_lowercase().contains(&q)
                        || p.constituency.to_lowercase().contains(&q)
                        || p.location.to_lowercase().contains(&q)
                        || p.district.to_lowercase().contains(&q)
                        || p.sector.to_lowercase().contains(&q)
                        || p.category.to_lowercase().contains(&q))
            })
            .collect()
    };

    let cdf_filtered = move || -> Vec<CdfProject> {
        let f_sector = cdf_sector.get();
        cdf_base()
            .into_iter()
            .filter(|p| f_sector == "All" || p.sector == f_sector)
            .filter(|p| !flagged_only.get() || !p.flags.is_empty())
            .collect()
    };

    let ppda_filtered = move || -> Vec<Notice> {
        let Some(snap) = ppda.get() else {
            return Vec::new();
        };
        let f_kind = ppda_kind.get();
        let f_scope = ppda_scope.get();
        let q = ppda_search.get().trim().to_lowercase();
        snap.notices
            .into_iter()
            .filter(|n| {
                (f_kind == "all" || n.kind == f_kind)
                    && (f_scope == "all" || n.council)
                    && (q.is_empty()
                        || n.title.to_lowercase().contains(&q)
                        || n.institution.to_lowercase().contains(&q)
                        || n.reference.to_lowercase().contains(&q))
            })
            .collect()
    };

    view! {
        <section class="panel">
            <div class="page-hero">
                <img class="page-hero-img" src="/assets/photos/projects.jpg" alt="" />
                <div class="page-hero-body">
                    <span class="eyebrow">"Accountability"</span>
                    <h2>"Projects tracker"</h2>
                    <p>
                        "Follow CDF projects and tenders. Your list is saved in this browser, and the figures come straight from the official sources."
                    </p>
                </div>
            </div>

            {move || ref_error.get().map(|e| view! { <div class="error">{e}</div> })}
            {move || {
                reference
                    .get()
                    .map(|r| {
                        let cdf = r.cdf.clone();
                        let selected = cdf_district.get();
                        let council_line = r
                            .councils
                            .iter()
                            .find(|c| c.name == selected)
                            .map(|c| {
                                let kind = match c.kind.as_str() {
                                    "City" => "City Council",
                                    "District" => "District Council",
                                    _ => "Municipal or Town Council",
                                };
                                let pop = match (c.population, c.allocation_per_person_mwk) {
                                    (Some(pop), Some(per)) => {
                                        format!(
                                            " Population {} (2023), about K{} per person.",
                                            group_thousands(pop as i64),
                                            group_thousands(per.round() as i64),
                                        )
                                    }
                                    _ => String::new(),
                                };
                                format!(
                                    "{} ({}): {} constituencies, CDF 2026/27 allocation {} ({} x {}).{}",
                                    c.name,
                                    kind,
                                    c.constituencies,
                                    fmt_mwk(c.allocation_mwk),
                                    c.constituencies,
                                    fmt_mwk(cdf.per_constituency_mwk),
                                    pop,
                                )
                            });
                        let lines = cdf.lines.clone();
                        view! {
                            <div class="cdf-banner">
                                <p>
                                    <strong>{format!("{} per constituency", fmt_mwk(cdf.per_constituency_mwk))}</strong>
                                    {format!(
                                        " for 2026/27: {} constituencies, {} wards, {} in total (Annex 5, 2026/27 Approved Financial Statement).",
                                        cdf.constituencies,
                                        cdf.wards,
                                        fmt_mwk(cdf.total_mwk),
                                    )}
                                </p>
                                {council_line.map(|l| view! { <p class="muted">{l}</p> })}
                                <details class="inline-details">
                                    <summary>
                                        {format!(
                                            "How one constituency's {} is meant to be used",
                                            fmt_mwk(cdf.per_constituency_mwk),
                                        )}
                                    </summary>
                                    <div class="data-table">
                                        <table>
                                            <thead>
                                                <tr>
                                                    <th>"Purpose"</th>
                                                    <th class="num">"Per constituency"</th>
                                                    <th class="num">"Share"</th>
                                                </tr>
                                            </thead>
                                            <tbody>
                                                {lines
                                                    .into_iter()
                                                    .map(|l| {
                                                        view! {
                                                            <tr>
                                                                <td>{l.label}</td>
                                                                <td class="num">{fmt_mwk(l.amount_mwk)}</td>
                                                                <td class="num">{format!("{:.0}%", l.share_pct)}</td>
                                                            </tr>
                                                        }
                                                    })
                                                    .collect_view()}
                                            </tbody>
                                        </table>
                                    </div>
                                </details>
                            </div>
                        }
                    })
            }}

            <nav class="subtabs" role="tablist">
                <button
                    class="subtab"
                    class:active=move || section.get() == "tracker"
                    on:click=move |_| set_section.set(String::from("tracker"))
                >
                    {move || format!("My tracker ({})", watched.with(|w| w.len()))}
                </button>
                <button
                    class="subtab"
                    class:active=move || section.get() == "cdf"
                    on:click=move |_| set_section.set(String::from("cdf"))
                >
                    {move || match cdf.get() {
                        Some(s) => format!("CDF dashboard ({})", s.count),
                        None => "CDF dashboard".to_string(),
                    }}
                </button>
                <button
                    class="subtab"
                    class:active=move || section.get() == "ppda"
                    on:click=move |_| set_section.set(String::from("ppda"))
                >
                    {move || match ppda.get() {
                        Some(s) => format!("PPDA notices ({})", s.notices.len()),
                        None => "PPDA notices".to_string(),
                    }}
                </button>
            </nav>

            <div class:hidden=move || section.get() != "tracker">
                {move || {
                    let items = watched.get();
                    if items.is_empty() {
                        return view! {
                            <div class="empty">
                                "Your tracker is empty. Open the CDF dashboard or PPDA notices tab and choose Add to tracker."
                            </div>
                        }
                            .into_any();
                    }
                    let cards = items
                        .into_iter()
                        .map(|item| {
                            let live = if item.kind == "cdf" {
                                cdf.with(|c| {
                                    c.as_ref().and_then(|c| {
                                        c.projects
                                            .iter()
                                            .find(|p| p.id.to_string() == item.key)
                                            .cloned()
                                    })
                                })
                            } else {
                                None
                            };
                            let key = item.key.clone();
                            let rename_key = item.key.clone();
                            let shown = if item.nickname.is_empty() {
                                item.title.clone()
                            } else {
                                item.nickname.clone()
                            };
                            let official = (!item.nickname.is_empty()).then(|| item.title.clone());
                            let details = if item.kind == "ppda" {
                                let doc = (!item.url.is_empty()).then(|| {
                                    view! {
                                        <a href=item.url.clone() target="_blank" rel="noopener">
                                            "Open PDF"
                                        </a>
                                    }
                                });
                                view! {
                                    <p>{format!("PPDA {}", item.status.to_lowercase())}</p>
                                    {doc}
                                }
                                    .into_any()
                            } else if let Some(p) = live.clone() {
                                let mut changes = Vec::new();
                                if p.status_label != item.status {
                                    changes.push(format!("Status was {}", item.status));
                                }
                                if p.progress != item.progress {
                                    changes.push(format!("Progress was {}%", item.progress));
                                }
                                if p.spent_mwk != item.spent_mwk {
                                    changes.push(format!("Spent was {}", fmt_mwk(item.spent_mwk)));
                                }
                                if p.budget_mwk != item.budget_mwk {
                                    changes.push(format!("Budget was {}", fmt_mwk(item.budget_mwk)));
                                }
                                let changed = (!changes.is_empty()).then(|| {
                                    let fresh = watch_cdf(&p);
                                    view! {
                                        <div class="notice">
                                            {format!("Changed: {}.", changes.join(", "))}
                                            <button
                                                class="link-btn"
                                                on:click=move |_| {
                                                    watched.update(|l| {
                                                        for w in l.iter_mut() {
                                                            if w.kind == "cdf" && w.key == fresh.key {
                                                                let nickname = w.nickname.clone();
                                                                *w = fresh.clone();
                                                                w.nickname = nickname;
                                                            }
                                                        }
                                                    });
                                                }
                                            >
                                                "Mark as seen"
                                            </button>
                                        </div>
                                    }
                                });
                                view! {
                                    <p>
                                        {format!(
                                            "{}: {}, {}% complete. Budget {}, spent {}.",
                                            p.district,
                                            p.status_label,
                                            p.progress,
                                            fmt_mwk(p.budget_mwk),
                                            fmt_mwk(p.spent_mwk),
                                        )}
                                    </p>
                                    {changed}
                                    <a href=format!("#cdf/{}", p.id)>"View project"</a>
                                }
                                    .into_any()
                            } else {
                                let why = if cdf_loading.get() {
                                    "Loading the latest figures..."
                                } else if cdf.with(|c| c.is_none()) {
                                    "The CDF dashboard could not be loaded."
                                } else {
                                    "No longer listed on the CDF dashboard."
                                };
                                view! {
                                    <p>
                                        {format!(
                                            "{}: last saw {}, {}% complete.",
                                            item.district,
                                            item.status,
                                            item.progress,
                                        )}
                                    </p>
                                    <p class="muted small">{why}</p>
                                }
                                    .into_any()
                            };
                            let kind = item.kind.clone();
                            let kind_remove = item.kind.clone();
                            view! {
                                <article class="source-card">
                                    <strong>{shown}</strong>
                                    {official.map(|t| view! { <div class="muted small">{t}</div> })}
                                    {details}
                                    <label class="field">
                                        <span>"My name for it (optional)"</span>
                                        <input
                                            type="text"
                                            maxlength="80"
                                            prop:value=item.nickname.clone()
                                            on:change=move |ev| {
                                                let value = event_target_value(&ev).trim().to_string();
                                                watched.update(|l| {
                                                    for w in l.iter_mut() {
                                                        if w.kind == kind && w.key == rename_key {
                                                            w.nickname = value.clone();
                                                        }
                                                    }
                                                });
                                            }
                                        />
                                    </label>
                                    <button
                                        class="link-btn danger"
                                        on:click=move |_| {
                                            watched.update(|l| {
                                                l.retain(|w| !(w.kind == kind_remove && w.key == key))
                                            });
                                        }
                                    >
                                        "Remove"
                                    </button>
                                </article>
                            }
                        })
                        .collect_view();
                    view! { <div class="sources-grid">{cards}</div> }.into_any()
                }}
            </div>

            <div class="cdf-live" class:hidden=move || section.get() != "cdf">
                <div class="panel-head">
                    <div>
                        <h3>"CDF dashboard projects"</h3>
                        <p class="muted">
                            "Published projects from the Ministry of Local Government CDF dashboard (cdf.local.gov.mw), kept for one hour. Add a project to My tracker to see when its figures change. "
                            <a href="https://cdf.local.gov.mw/projects" target="_blank" rel="noopener">
                                "Open the CDF dashboard"
                            </a>
                        </p>
                    </div>
                    <div class="toolbar">
                        <a class="btn btn-quiet" href="/api/cdf/projects.csv" download>
                            "Download CDF list (CSV)"
                        </a>
                    </div>
                </div>
                {move || cdf_error.get().map(|e| view! { <div class="error">{e}</div> })}
                {move || match (cdf.get(), cdf_loading.get()) {
                    (Some(snap), _) => {
                        view! {
                            <p class="muted small">
                                {format!(
                                    "{} projects, downloaded {} from {}.",
                                    snap.count,
                                    snap.fetched_at,
                                    snap.source,
                                )}
                            </p>
                        }
                            .into_any()
                    }
                    (None, true) => {
                        view! {
                            <p class="muted">
                                "Downloading the project list from cdf.local.gov.mw. This can take about 10 seconds the first time."
                            </p>
                        }
                            .into_any()
                    }
                    (None, false) => {
                        view! {
                            <div class="empty">
                                "The CDF dashboard list could not be loaded. The site may be down or busy."
                            </div>
                        }
                            .into_any()
                    }
                }}
                <div class="stats">
                    {move || {
                        if cdf.get().is_none() {
                            return ().into_any();
                        }
                        let list = cdf_filtered();
                        let total: f64 = list.iter().map(|p| p.budget_mwk).sum();
                        let spent: f64 = list.iter().map(|p| p.spent_mwk).sum();
                        let avg = if list.is_empty() {
                            0.0
                        } else {
                            list.iter().map(|p| p.progress as f64).sum::<f64>() / list.len() as f64
                        };
                        view! {
                            <div class="stat">
                                <span class="stat-num">{list.len()}</span>
                                <span class="stat-label">"projects shown"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{fmt_mwk(total)}</span>
                                <span class="stat-label">"total budget"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{fmt_mwk(spent)}</span>
                                <span class="stat-label">"total spent"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{format!("{avg:.1}%")}</span>
                                <span class="stat-label">"average progress"</span>
                            </div>
                        }
                            .into_any()
                    }}
                </div>
                {move || {
                    if cdf.get().is_none() {
                        return ().into_any();
                    }
                    let base = cdf_base();
                    if base.len() < 2 {
                        return ().into_any();
                    }
                    let mut counts: Vec<(String, usize)> = Vec::new();
                    for p in &base {
                        match counts.iter_mut().find(|(s, _)| s == &p.sector) {
                            Some((_, n)) => *n += 1,
                            None => counts.push((p.sector.clone(), 1)),
                        }
                    }
                    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    let max = counts.first().map(|c| c.1).unwrap_or(1).max(1);
                    let shown: Vec<(String, usize)> = counts.into_iter().take(8).collect();
                    let active = cdf_sector.get();
                    view! {
                        <div class="bars-card">
                            <div class="bars-head">
                                <h4>"Projects by sector"</h4>
                                <span class="muted small">
                                    "Click a bar to filter the table. Click it again to clear the filter."
                                </span>
                            </div>
                            <div class="bars-list">
                                {shown
                                    .into_iter()
                                    .map(|(sector, n)| {
                                        let s_click = sector.clone();
                                        let s_title = format!("Filter by {sector}");
                                        let s_name = sector.clone();
                                        let is_active = active == sector;
                                        let pct = (n as f64 / max as f64 * 100.0).max(2.0);
                                        view! {
                                            <button
                                                class="bar-row bar-btn"
                                                class:active=is_active
                                                title=s_title
                                                on:click=move |_| {
                                                    if cdf_sector.get_untracked() == s_click {
                                                        set_cdf_sector.set(String::from("All"));
                                                    } else {
                                                        set_cdf_sector.set(s_click.clone());
                                                    }
                                                    set_cdf_limit.set(20);
                                                }
                                            >
                                                <span class="bar-name">{s_name}</span>
                                                <span class="bar-track">
                                                    <span
                                                        class="bar-fill"
                                                        style=format!("width:{pct:.0}%")
                                                    ></span>
                                                </span>
                                                <span class="bar-val">{n}</span>
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </div>
                        </div>
                    }
                    .into_any()
                }}
                <div class="chips">
                    <button
                        class="chip"
                        class:active=move || flagged_only.get()
                        on:click=move |_| {
                            set_flagged_only.update(|f| *f = !*f);
                            set_cdf_limit.set(20);
                        }
                    >
                        "Flagged only"
                    </button>
                </div>
                <div class="filters">
                    <label class="field">
                        <span>"Council"</span>
                        <select
                            prop:value=move || cdf_district.get()
                            on:change=move |ev| set_cdf_district.set(event_target_value(&ev))
                        >
                            <option value="All">"All councils"</option>
                            {move || {
                                cdf.get()
                                    .map(|snap| {
                                        let mut ds: Vec<String> = snap
                                            .projects
                                            .iter()
                                            .map(|p| p.district.clone())
                                            .collect();
                                        ds.sort();
                                        ds.dedup();
                                        ds.into_iter()
                                            .map(|d| view! { <option value=d.clone()>{d.clone()}</option> })
                                            .collect_view()
                                    })
                            }}
                        </select>
                    </label>
                    <label class="field">
                        <span>"Status"</span>
                        <select
                            prop:value=move || cdf_status.get()
                            on:change=move |ev| set_cdf_status.set(event_target_value(&ev))
                        >
                            <option value="All">"All statuses"</option>
                            {move || {
                                cdf.get()
                                    .map(|snap| {
                                        let mut seen: Vec<(String, String)> = Vec::new();
                                        for p in &snap.projects {
                                            if !seen.iter().any(|(s, _)| s == &p.status) {
                                                seen.push((p.status.clone(), p.status_label.clone()));
                                            }
                                        }
                                        seen.sort_by(|a, b| a.1.cmp(&b.1));
                                        seen.into_iter()
                                            .map(|(v, l)| view! { <option value=v.clone()>{l}</option> })
                                            .collect_view()
                                    })
                            }}
                        </select>
                    </label>
                    <label class="field">
                        <span>"Sector"</span>
                        <select
                            prop:value=move || cdf_sector.get()
                            on:change=move |ev| set_cdf_sector.set(event_target_value(&ev))
                        >
                            <option value="All">"All sectors"</option>
                            {move || {
                                cdf.get()
                                    .map(|snap| {
                                        let mut ss: Vec<String> = snap
                                            .projects
                                            .iter()
                                            .map(|p| p.sector.clone())
                                            .collect();
                                        ss.sort();
                                        ss.dedup();
                                        ss.into_iter()
                                            .map(|s| view! { <option value=s.clone()>{s.clone()}</option> })
                                            .collect_view()
                                    })
                            }}
                        </select>
                    </label>
                    <label class="field grow">
                        <span>"Search"</span>
                        <input
                            type="search"
                            placeholder="Project, constituency, location or council"
                            prop:value=move || cdf_search.get()
                            on:input=move |ev| set_cdf_search.set(event_target_value(&ev))
                        />
                    </label>
                </div>
                {move || {
                    if cdf.get().is_none() {
                        return ().into_any();
                    }
                    let list = cdf_filtered();
                    if list.is_empty() {
                        return view! {
                            <div class="empty">"No CDF dashboard project matches these filters."</div>
                        }
                            .into_any();
                    }
                    let limit = cdf_limit.get().max(20);
                    let rows = list
                        .into_iter()
                        .take(limit)
                        .map(|p| {
                            let item = watch_cdf(&p);
                            let is_tracked = watch::is_watched(watched, "cdf", &item.key);
                            let desc = if p.description.chars().count() > 220 {
                                format!("{}...", p.description.chars().take(220).collect::<String>())
                            } else {
                                p.description.clone()
                            };
                            let constituency = if p.constituency.is_empty() {
                                "District-wide".to_string()
                            } else {
                                p.constituency.clone()
                            };
                            let place = format!("{}, {}", constituency, p.location);
                            let sector_text = if p.category.is_empty() {
                                p.sector.clone()
                            } else {
                                format!("{} / {}", p.sector, p.category)
                            };
                            let status_cls = format!("badge {}", cdf_badge_class(&p.status));
                            let dates = if p.start_date.is_empty() && p.end_date.is_empty() {
                                format!("FY {}", p.financial_year)
                            } else {
                                format!(
                                    "FY {} | {} to {}",
                                    p.financial_year, p.start_date, p.end_date
                                )
                            };
                            let action = if is_tracked {
                                view! { <span class="badge badge-done">"In tracker"</span> }.into_any()
                            } else {
                                view! {
                                    <button class="link-btn" on:click=move |_| watch::add(watched, item.clone())>
                                        "Add to tracker"
                                    </button>
                                }
                                    .into_any()
                            };
                            view! {
                                <tr>
                                    <td>
                                        <a href=format!("#cdf/{}", p.id)>
                                            <strong>{p.name.clone()}</strong>
                                        </a>
                                        {p.flags
                                            .iter()
                                            .map(|f| {
                                                view! {
                                                    <div>
                                                        <span class="badge badge-stalled">{f.clone()}</span>
                                                    </div>
                                                }
                                            })
                                            .collect_view()}
                                        {(!desc.is_empty())
                                            .then(|| {
                                                view! { <div class="muted small">{desc}</div> }
                                            })}
                                        <div class="muted small">{dates}</div>
                                    </td>
                                    <td>
                                        {p.district.clone()}
                                        <div class="muted small">{place}</div>
                                        <div class="muted small">{format!("{} Region", p.region)}</div>
                                    </td>
                                    <td>{sector_text}</td>
                                    <td>
                                        <span class=status_cls>{p.status_label.clone()}</span>
                                    </td>
                                    <td class="num">{fmt_mwk(p.budget_mwk)}</td>
                                    <td class="num">
                                        {if p.spent_mwk > 0.0 {
                                            fmt_mwk(p.spent_mwk)
                                        } else {
                                            "-".to_string()
                                        }}
                                    </td>
                                    <td>
                                        <div
                                            class="progress"
                                            role="img"
                                            aria-label=format!("{} percent complete", p.progress)
                                        >
                                            <span style=format!("width:{}%", p.progress)></span>
                                        </div>
                                        <span class="muted small">{format!("{}%", p.progress)}</span>
                                    </td>
                                    <td class="actions">{action}</td>
                                </tr>
                            }
                        })
                        .collect_view();
                    view! {
                        <div class="table-wrap">
                            <table class="projects-table">
                                <thead>
                                    <tr>
                                        <th>"Project"</th>
                                        <th>"Council, constituency, location"</th>
                                        <th>"Sector"</th>
                                        <th>"Status"</th>
                                        <th class="num">"Budget"</th>
                                        <th class="num">"Spent"</th>
                                        <th>"Progress"</th>
                                        <th></th>
                                    </tr>
                                </thead>
                                <tbody>{rows}</tbody>
                            </table>
                        </div>
                        <div class="cdf-more">
                            {move || {
                                let total = cdf_filtered().len();
                                let limit = cdf_limit.get().max(20);
                                if total > limit {
                                    let step = 20.min(total - limit);
                                    Some(view! {
                                        <button
                                            class="btn btn-quiet"
                                            on:click=move |_| set_cdf_limit.update(|n| *n += 20)
                                        >
                                            {format!("Show {} more ({} of {} shown)", step, limit, total)}
                                        </button>
                                    })
                                } else {
                                    None
                                }
                            }}
                        </div>
                    }
                        .into_any()
                }}
            </div>

            <div class="cdf-live ppda-live" class:hidden=move || section.get() != "ppda">
                <div class="panel-head">
                    <div>
                        <h3>"Procurement notices"</h3>
                        <p class="muted">
                            "Tenders, award notices and intentions to award from ppda.mw. Council notices are marked. Add a notice to My tracker to keep it handy. "
                            <a href="https://ppda.mw/tenders" target="_blank" rel="noopener">
                                "Open PPDA notices"
                            </a>
                        </p>
                    </div>
                </div>
                {move || ppda_error.get().map(|e| view! { <div class="error">{e}</div> })}
                {move || match (ppda.get(), ppda_loading.get()) {
                    (Some(snap), _) => {
                        view! {
                            <p class="muted small">
                                {format!(
                                    "{} notices, downloaded {} from {}.",
                                    snap.notices.len(),
                                    snap.fetched_at,
                                    snap.source,
                                )}
                            </p>
                        }
                            .into_any()
                    }
                    (None, true) => {
                        view! { <p class="muted">"Downloading notices from ppda.mw..."</p> }
                            .into_any()
                    }
                    (None, false) => {
                        view! {
                            <div class="empty">
                                "The PPDA notices could not be loaded. The site may be down or may have changed."
                            </div>
                        }
                            .into_any()
                    }
                }}
                <div class="stats">
                    {move || {
                        if ppda.get().is_none() {
                            return ().into_any();
                        }
                        let list = ppda_filtered();
                        let tenders = list.iter().filter(|n| n.kind == "tender").count();
                        let awards = list.iter().filter(|n| n.kind == "award").count();
                        let intentions = list.iter().filter(|n| n.kind == "intention").count();
                        let councils = list.iter().filter(|n| n.council).count();
                        view! {
                            <div class="stat">
                                <span class="stat-num">{list.len()}</span>
                                <span class="stat-label">"notices shown"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{councils}</span>
                                <span class="stat-label">"from councils"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{tenders}</span>
                                <span class="stat-label">"tenders"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{awards}</span>
                                <span class="stat-label">"award notices"</span>
                            </div>
                            <div class="stat">
                                <span class="stat-num">{intentions}</span>
                                <span class="stat-label">"intentions to award"</span>
                            </div>
                        }
                            .into_any()
                    }}
                </div>
                <div class="filters">
                    <label class="field">
                        <span>"Notice type"</span>
                        <select
                            prop:value=move || ppda_kind.get()
                            on:change=move |ev| set_ppda_kind.set(event_target_value(&ev))
                        >
                            <option value="all">"All notices"</option>
                            <option value="tender">"Tenders"</option>
                            <option value="award">"Award notices"</option>
                            <option value="intention">"Intentions to award"</option>
                        </select>
                    </label>
                    <label class="field">
                        <span>"Institution"</span>
                        <select
                            prop:value=move || ppda_scope.get()
                            on:change=move |ev| set_ppda_scope.set(event_target_value(&ev))
                        >
                            <option value="councils">"Councils only"</option>
                            <option value="all">"All institutions"</option>
                        </select>
                    </label>
                    <label class="field grow">
                        <span>"Search"</span>
                        <input
                            type="search"
                            placeholder="Title, institution or reference"
                            prop:value=move || ppda_search.get()
                            on:input=move |ev| set_ppda_search.set(event_target_value(&ev))
                        />
                    </label>
                </div>
                {move || {
                    if ppda.get().is_none() {
                        return ().into_any();
                    }
                    let list = ppda_filtered();
                    if list.is_empty() {
                        return view! {
                            <div class="empty">"No PPDA notice matches these filters."</div>
                        }
                            .into_any();
                    }
                    let limit = ppda_limit.get().max(20);
                    let rows = list
                        .into_iter()
                        .take(limit)
                        .map(|n| {
                            let item = watch_notice(&n);
                            let is_tracked = watch::is_watched(watched, "ppda", &item.key);
                            let ref_text = if n.reference.is_empty() {
                                "-".to_string()
                            } else {
                                n.reference.clone()
                            };
                            let when = match n.kind.as_str() {
                                "tender" => {
                                    if n.closing_date.is_empty() {
                                        format!("Published {}", n.publish_date)
                                    } else {
                                        format!("Closing {}", n.closing_date)
                                    }
                                }
                                _ => {
                                    if n.financial_year.is_empty() {
                                        format!("Published {}", n.publish_date)
                                    } else {
                                        format!("FY {}", n.financial_year)
                                    }
                                }
                            };
                            let kind_cls = format!(
                                "badge {}",
                                match n.kind.as_str() {
                                    "tender" => "badge-tender",
                                    "award" => "badge-active",
                                    _ => "badge-planned",
                                },
                            );
                            let action = if is_tracked {
                                view! { <span class="badge badge-done">"In tracker"</span> }.into_any()
                            } else {
                                view! {
                                    <button
                                        class="link-btn"
                                        on:click=move |_| watch::add(watched, item.clone())
                                    >
                                        "Add to tracker"
                                    </button>
                                }
                                    .into_any()
                            };
                            let attachment = if n.url.is_empty() {
                                view! { <span class="muted">"-"</span> }.into_any()
                            } else {
                                view! {
                                    <a href=n.url.clone() target="_blank" rel="noopener">
                                        "Open PDF"
                                    </a>
                                }
                                    .into_any()
                            };
                            view! {
                                <tr>
                                    <td>
                                        <span class=kind_cls>{n.kind_label.clone()}</span>
                                    </td>
                                    <td>
                                        <strong>{n.title.clone()}</strong>
                                        <div class="muted small">{n.institution.clone()}</div>
                                        {n.council
                                            .then(|| {
                                                view! {
                                                    <div class="small">
                                                        <span class="badge badge-done">
                                                            {format!("Council: {}", n.district)}
                                                        </span>
                                                    </div>
                                                }
                                            })}
                                    </td>
                                    <td class="small">{ref_text}</td>
                                    <td class="small">{n.publish_date.clone()}</td>
                                    <td class="small">{when}</td>
                                    <td>{attachment}</td>
                                    <td class="actions">{action}</td>
                                </tr>
                            }
                        })
                        .collect_view();
                    view! {
                        <div class="table-wrap">
                            <table class="projects-table">
                                <thead>
                                    <tr>
                                        <th>"Type"</th>
                                        <th>"Notice and institution"</th>
                                        <th>"Reference"</th>
                                        <th>"Published"</th>
                                        <th>"Closing / year"</th>
                                        <th>"Document"</th>
                                        <th></th>
                                    </tr>
                                </thead>
                                <tbody>{rows}</tbody>
                            </table>
                        </div>
                        <div class="cdf-more">
                            {move || {
                                let total = ppda_filtered().len();
                                let limit = ppda_limit.get().max(20);
                                if total > limit {
                                    let step = 20.min(total - limit);
                                    Some(view! {
                                        <button
                                            class="btn btn-quiet"
                                            on:click=move |_| set_ppda_limit.update(|n| *n += 20)
                                        >
                                            {format!("Show {} more ({} of {} shown)", step, limit, total)}
                                        </button>
                                    })
                                } else {
                                    None
                                }
                            }}
                        </div>
                    }
                        .into_any()
                }}
            </div>

        </section>
    }
}
