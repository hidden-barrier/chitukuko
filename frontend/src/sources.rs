use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Source {
    category: String,
    name: String,
    url: String,
    description: String,
    status: String,
    status_label: String,
}

#[derive(Clone, Debug, Deserialize)]
struct SourcesResp {
    sources: Vec<Source>,
    note: String,
}

#[derive(Clone, Debug, Deserialize)]
struct CdfFigures {
    per_constituency_mwk: f64,
    total_mwk: f64,
    constituencies: u32,
    wards: u32,
}

#[derive(Deserialize)]
struct Reference {
    cdf: CdfFigures,
}

/// Categories in the order the server first lists them.
fn categories(list: &[Source]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in list {
        if !out.contains(&s.category) {
            out.push(s.category.clone());
        }
    }
    out
}

fn fmt_billions(v: f64) -> String {
    let (n, unit) = if v >= 1e12 {
        (v / 1e12, "trillion")
    } else {
        (v / 1e9, "billion")
    };
    let n = format!("{n:.3}");
    let n = n.trim_end_matches('0').trim_end_matches('.');
    format!("K{n} {unit}")
}

async fn fetch_figures() -> Option<CdfFigures> {
    let resp = Request::get("/api/reference").send().await.ok()?;
    if !resp.ok() {
        return None;
    }
    resp.json::<Reference>().await.ok().map(|r| r.cdf)
}

#[component]
pub fn SourcesView() -> impl IntoView {
    let (data, set_data) = signal(None::<SourcesResp>);
    let (error, set_error) = signal(None::<String>);
    let (figures, set_figures) = signal(None::<CdfFigures>);

    spawn_local(async move {
        set_figures.set(fetch_figures().await);
    });

    spawn_local(async move {
        let result = async {
            let resp = Request::get("/api/sources")
                .send()
                .await
                .map_err(|e| format!("Could not reach the server: {e}"))?;
            if !resp.ok() {
                return Err(format!("Server error: HTTP {}", resp.status()));
            }
            resp.json::<SourcesResp>()
                .await
                .map_err(|e| format!("Bad source list from the server: {e}"))
        }
        .await;
        match result {
            Ok(d) => set_data.set(Some(d)),
            Err(e) => set_error.set(Some(e)),
        }
    });

    view! {
        <section class="panel">
            <div class="page-hero">
                <img class="page-hero-img" src="/assets/photos/sources.jpg" alt="" />
                <div class="page-hero-body">
                    <span class="eyebrow">"Data sources"</span>
                    <h2>"Sources"</h2>
                    <p>
                        "Where the data comes from, and where to check details. Live sources load in this app. Included sources have figures built in. Other sites are reference links."
                    </p>
                </div>
            </div>
            {move || error.get().map(|e| view! { <div class="error">{e}</div> })}
            {move || {
                data.get()
                    .map(|d| {
                        let note = d.note.clone();
                        let list = d.sources;
                        view! {
                            <p class="muted small">{note}</p>
                            {categories(&list)
                                .into_iter()
                                .map(|cat| {
                                    let items: Vec<Source> = list
                                        .iter()
                                        .filter(|s| s.category == cat)
                                        .cloned()
                                        .collect();
                                    view! {
                                        <div class="source-group">
                                            <h3>{cat}</h3>
                                            <div class="sources-grid">
                                                {items
                                                    .into_iter()
                                                    .map(|s| {
                                                        let cls = format!(
                                                            "badge {}",
                                                            match s.status.as_str() {
                                                                "live" => "badge-done",
                                                                "included" => "badge-active",
                                                                _ => "badge-planned",
                                                            },
                                                        );
                                                        view! {
                                                            <article class="source-card">
                                                                <div class="source-head">
                                                                    <a
                                                                        href=s.url.clone()
                                                                        target="_blank"
                                                                        rel="noopener"
                                                                    >
                                                                        <strong>{s.name.clone()}</strong>
                                                                    </a>
                                                                    <span class=cls>{s.status_label.clone()}</span>
                                                                </div>
                                                                <div class="muted small source-url">
                                                                    {s.url.clone()}
                                                                </div>
                                                                <p>{s.description.clone()}</p>
                                                            </article>
                                                        }
                                                    })
                                                    .collect_view()}
                                            </div>
                                        </div>
                                    }
                                })
                                .collect_view()}
                        }
                    })
            }}

            <div class="guide">
                <h3>"How to check a project"</h3>
                <div class="guide-cols">
                    <div>
                        <h4>"CDF and projects"</h4>
                        <ul>
                            <li>
                                <strong>"Allocations by council: "</strong>
                                "Annex 5 of the 2026/27 Approved Financial Statement. "
                                {move || {
                                    figures
                                        .get()
                                        .map(|f| {
                                            format!(
                                                "It gives {} per constituency, {} for {} constituencies. ",
                                                fmt_billions(f.per_constituency_mwk),
                                                fmt_billions(f.total_mwk),
                                                f.constituencies,
                                            )
                                        })
                                }}
                                <a
                                    href="https://finance.gov.mw/documents/uploads/2026-06/Doc%203_%202026-27%20Approved%20Financial%20Statement.pdf"
                                    target="_blank"
                                    rel="noopener"
                                >
                                    "Open the Financial Statement (PDF)"
                                </a>
                            </li>
                            <li>
                                <strong>"Planned projects: "</strong>
                                "the District Council's approved CDF list and tender notices in the newspapers. Some approvals also make the news."
                            </li>
                            <li>
                                <strong>"Current and completed: "</strong>
                                "ask the Director of Planning and Development (DPD) at the council for the CDF progress report. Your MP's office and the Constituency Development Committee (CDC) should also know."
                            </li>
                            <li>
                                <strong>"CDF dashboard: "</strong>
                                <a href="https://cdf.local.gov.mw/projects" target="_blank" rel="noopener">
                                    "cdf.local.gov.mw"
                                </a>
                                " shows council, constituency, location, budget, spent and progress. It does not show wards; add the ward from the MEC map."
                            </li>
                            <li>
                                <strong>"Tenders and awards: "</strong>
                                <a href="https://ppda.mw/tenders" target="_blank" rel="noopener">
                                    "ppda.mw"
                                </a>
                                " publishes procurement notices, award notices and intentions to award."
                            </li>
                        </ul>
                    </div>
                    <div>
                        <h4>"District and ward data"</h4>
                        <ul>
                            <li>
                                <strong>"District Development Plan and Socio-Economic Profile: "</strong>
                                "from the DPD's office. The best single source for a district's needs, planned projects and local statistics."
                            </li>
                            <li>
                                <strong>"Population: "</strong>
                                "NSO 2018 census reports give figures by district and Traditional Authority. Ask NSO for ward-level tables."
                            </li>
                            <li>
                                <strong>"Ward boundaries and councillors: "</strong>
                                "MEC ("
                                <a href="https://mec.org.mw/" target="_blank" rel="noopener">
                                    "mec.org.mw"
                                </a>
                                "). "
                                {move || {
                                    figures
                                        .get()
                                        .map(|f| {
                                            format!(
                                                "Malawi has {} wards and {} constituencies under the 2025 boundaries.",
                                                f.wards,
                                                f.constituencies,
                                            )
                                        })
                                }}
                            </li>
                        </ul>
                    </div>
                </div>
                <p class="muted small">
                    "Your tracker stores entries in data/projects.json on this server. It does not verify them. Check each entry against its source before you share it."
                </p>
            </div>
        </section>
    }
}