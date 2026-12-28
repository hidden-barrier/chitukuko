use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

mod detail;
mod districts;
mod projects;
mod sources;
use detail::ProjectDetail;
use districts::DistrictsView;
use projects::ProjectsTracker;
use sources::SourcesView;

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Point {
    year: i32,
    value: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Indicator {
    theme: String,
    code: String,
    label: String,
    unit: String,
    data: Vec<Point>,
}

#[derive(Clone, Debug, Deserialize)]
struct Overview {
    indicators: Vec<Indicator>,
}

#[derive(Deserialize)]
struct Council {
    population: Option<u64>,
}

#[derive(Deserialize)]
struct Reference {
    councils: Vec<Council>,
}

/// The 28 districts and 4 cities. Municipal and town councils sit inside them.
const COUNCILS_WITH_POPULATION: usize = 32;

/// National total from the live district figures. Returns None unless all
/// are present, so a partial sum is never shown as the national figure.
async fn fetch_population() -> Option<u64> {
    let resp = Request::get("/api/reference").send().await.ok()?;
    if !resp.ok() {
        return None;
    }
    let reference = resp.json::<Reference>().await.ok()?;
    let found: Vec<u64> = reference
    .councils
    .iter()
    .filter_map(|c| c.population)
    .collect();
    (found.len() == COUNCILS_WITH_POPULATION).then(|| found.iter().sum())
}

#[derive(Clone)]
enum LoadState {
    Loading,
    Error(String),
    Ready(Vec<Indicator>),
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

fn fmt_value(value: f64, unit: &str) -> String {
    if !value.is_finite() {
        return "-".to_string();
    }
    let abs = value.abs();
    match unit {
        "US$" => {
            if abs >= 1e9 {
                format!("${:.2} billion", value / 1e9)
            } else if abs >= 1e6 {
                format!("${:.1} million", value / 1e6)
            } else {
                format!("${}", group_thousands(value.round() as i64))
            }
        }
        "%" => format!("{value:.1}%"),
        "% of GDP" => format!("{value:.1}% of GDP"),
        "% gross" => format!("{value:.1}% gross"),
        "years" => format!("{value:.1} years"),
        "per 1,000 live births" => format!("{value:.1} per 1,000"),
        "per 1,000 people" => format!("{value:.2}"),
        "per 100 people" => format!("{value:.1}"),
        "index" => format!("{value:.1}"),
        _ => group_thousands(value.round() as i64),
    }
}

struct Spark {
    line: String,
    area: String,
    cx: String,
    cy: String,
    aria: String,
    single: bool,
}

/// Build the SVG parts for the trend chart of up to 20 points.
fn make_spark(points: &[Point]) -> Option<Spark> {
    let first = points.first()?;
    let last = points.last()?;
    let aria = format!("Trend chart from {} to {}", first.year, last.year);
    if points.len() == 1 {
        return Some(Spark {
            line: String::new(),
                    area: String::new(),
                    cx: "120".to_string(),
                    cy: "32".to_string(),
                    aria,
                    single: true,
        });
    }
    let (w, h, pad) = (240.0_f64, 64.0_f64, 6.0_f64);
    let min = points.iter().map(|p| p.value).fold(f64::INFINITY, f64::min);
    let max = points.iter().map(|p| p.value).fold(f64::NEG_INFINITY, f64::max);
    let span = if (max - min).abs() < f64::EPSILON { 1.0 } else { max - min };
    let n = (points.len() - 1) as f64;
    let coords: Vec<(f64, f64)> = points
    .iter()
    .enumerate()
    .map(|(i, p)| {
        let x = pad + (i as f64 / n) * (w - pad * 2.0);
        let y = h - pad - ((p.value - min) / span) * (h - pad * 2.0);
        (x, y)
    })
    .collect();
    let line = coords
    .iter()
    .map(|(x, y)| format!("{x:.1},{y:.1}"))
    .collect::<Vec<_>>()
    .join(" ");
    let (fx, _fy) = coords[0];
    let (lx, ly) = coords[coords.len() - 1];
    let area = format!("M{fx:.1},{:.1} L{} L{lx:.1},{:.1} Z", h - 2.0, line, h - 2.0);
    Some(Spark {
        line,
         area,
         cx: format!("{lx:.1}"),
         cy: format!("{ly:.1}"),
         aria,
         single: false,
    })
}

#[component]
fn IndicatorCard(ind: Indicator) -> impl IntoView {
    let unit = ind.unit.clone();
    let label = ind.label.clone();
    let theme = ind.theme.clone();
    let csv_href = format!("/api/export.csv?indicators={}", ind.code);

    let latest = ind.data.last().cloned();
    let total_points = ind.data.len();
    let recent: Vec<Point> = {
        let skip = ind.data.len().saturating_sub(20);
        ind.data[skip..].to_vec()
    };
    let has_data = !ind.data.is_empty();
    let range = match (recent.first(), recent.last()) {
        (Some(a), Some(b)) => format!(
            "{} to {} ({} data points)",
                                      a.year, b.year, total_points
        ),
        _ => String::new(),
    };
    let spark = make_spark(&recent);
    let rows: Vec<(i32, String)> = ind
    .data
    .iter()
    .rev()
    .map(|p| (p.year, fmt_value(p.value, &unit)))
    .collect();

    view! {
        <article class="card">
        <span class="theme">{theme}</span>
        <h3>{label}</h3>
        {match latest {
            Some(p) => {
                let latest_text = fmt_value(p.value, &unit);
                let latest_year = format!("latest: {}", p.year);
                view! {
                    <div class="latest">
                    <span class="value">{latest_text}</span>
                    <span class="year">{latest_year}</span>
                    </div>
                }
                .into_any()
            }
            None => view! { <div class="spark-empty">"No data for Malawi in this series."</div> }.into_any(),
        }}
        {match spark {
            Some(s) => {
                let has_line = !s.single;
                view! {
                    <svg viewBox="0 0 240 64" preserveAspectRatio="none" role="img" aria-label=s.aria.clone()>
                    {has_line.then(|| {
                        view! {
                            <path d=s.area.clone() fill="rgba(27,122,67,0.10)"></path>
                            <polyline
                            points=s.line.clone()
                            fill="none"
                            stroke="#1b7a43"
                            stroke-width="2"
                            stroke-linejoin="round"
                            stroke-linecap="round"
                            ></polyline>
                        }
                    })}
                    <circle cx=s.cx.clone() cy=s.cy.clone() r="3" fill="#ce1126"></circle>
                    </svg>
                }
                .into_any()
            }
            None => view! { <div class="spark-empty">"No chart: no data points."</div> }.into_any(),
        }}
        <div class="muted" style="font-size:.78rem">{range}</div>
        <div class="foot">
        {has_data.then(|| {
            view! {
                <details>
                <summary>"View table"</summary>
                <div class="data-table">
                <table>
                <thead>
                <tr>
                <th>"Year"</th>
                <th class="num">"Value"</th>
                </tr>
                </thead>
                <tbody>
                {rows
                    .into_iter()
                    .map(|(year, value)| {
                        view! {
                            <tr>
                            <td>{year}</td>
                            <td class="num">{value}</td>
                            </tr>
                        }
                    })
                    .collect_view()}
                    </tbody>
                    </table>
                    </div>
                    </details>
            }
        })}
        <a href=csv_href download>"Download CSV"</a>
        </div>
        </article>
    }
}

#[component]
fn App() -> impl IntoView {
    let (data, set_data) = signal(LoadState::Loading);
    let (theme, set_theme) = signal(String::from("All"));
    let (tab, set_tab) = signal(String::from("national"));
    let (population, set_population) = signal(None::<u64>);

    spawn_local(async move {
        set_population.set(fetch_population().await);
    });

    spawn_local(async move {
        let result = async {
            let resp = Request::get("/api/overview")
            .send()
            .await
            .map_err(|e| format!("Could not reach the server: {e}"))?;
            if !resp.ok() {
                return Err(format!("Server error: HTTP {}", resp.status()));
            }
            let body = resp
            .json::<Overview>()
            .await
            .map_err(|e| format!("Bad data from the server: {e}"))?;
            Ok::<_, String>(body.indicators)
        }
        .await;
        match result {
            Ok(list) => set_data.set(LoadState::Ready(list)),
                Err(e) => set_data.set(LoadState::Error(e)),
        }
    });

    view! {
        <header class="site-header">
        <div class="wrap header-inner">
        <div class="brand">
        <img class="logo-mark" src="/assets/brand/logo-mark.png" alt="" width="48" height="48" />
        <div>
        <h1>"CHITUKUKO"</h1>
        <p class="tagline">"Development Indices for Malawi"</p>
        </div>
        </div>
        <nav class="tabs" role="tablist">
        <button
        class="tab"
        class:active=move || tab.get() == "national"
        on:click=move |_| set_tab.set(String::from("national"))
        >
        "National indicators"
        </button>
        <button
        class="tab"
        class:active=move || tab.get() == "districts"
        on:click=move |_| set_tab.set(String::from("districts"))
        >
        "Districts"
        </button>
        <button
        class="tab"
        class:active=move || tab.get() == "projects"
        on:click=move |_| set_tab.set(String::from("projects"))
        >
        "Projects tracker"
        </button>
        <button
        class="tab"
        class:active=move || tab.get() == "sources"
        on:click=move |_| set_tab.set(String::from("sources"))
        >
        "Sources"
        </button>
        </nav>
        </div>
        </header>
        <main class="wrap">
        <div class:hidden=move || tab.get() != "national">
        <section class="panel">
        <div class="hero hero-photo" style="background-image: url('/assets/photos/hero.jpg')">
        <div class="hero-copy">
        <span class="hero-eyebrow">"Overview"</span>
        <h2>"National indicators"</h2>
        <p>
        "World Bank time series for Malawi. Headline figures below. Open a card's table for the full series, or download CSV."
        </p>
        <div class="hero-actions">
        <a class="btn btn-light" href="/api/export.csv" download>"Download all (CSV)"</a>
        </div>
        </div>
        {move || match data.get() {
            LoadState::Ready(list) => {
                let mut figures: Vec<(&'static str, String, String)> = Vec::new();
                for (code, label) in [
                    ("NY.GDP.MKTP.CD", "GDP"),
                    ("NY.GDP.PCAP.CD", "GDP per person"),
                    ("SP.DYN.LE00.IN", "Life expectancy"),
                    ("SI.POV.NAHC", "Poverty rate"),
                ] {
                    if let Some(ind) = list.iter().find(|i| i.code == code) {
                        if let Some(p) = ind.data.last() {
                            figures.push((
                                label,
                                fmt_value(p.value, &ind.unit),
                                          format!("latest {}", p.year),
                            ));
                        }
                    }
                }
                if let Some(total) = population.get() {
                    figures.push((
                        "Population",
                        format!("{:.2} million", total as f64 / 1e6),
                            "2023 projection, HDX".to_string(),
                    ));
                }
                view! {
                    <div class="hero-figures">
                    {figures
                        .into_iter()
                        .map(|(label, value, year)| {
                            view! {
                                <div class="hero-fig">
                                <span class="hero-num">{value}</span>
                                <span class="hero-label">{label}</span>
                                <span class="hero-year">{year}</span>
                                </div>
                            }
                        })
                        .collect_view()}
                        </div>
                }
                .into_any()
            }
            _ => ().into_any(),
        }}
        </div>
        {move || match data.get() {
            LoadState::Loading => {
                view! {
                    <p class="muted">"Loading data from the World Bank..."</p>
                }
                .into_any()
            }
            LoadState::Error(e) => view! { <div class="error">{e}</div> }.into_any(),
            LoadState::Ready(list) => {
                let mut themes = vec!["All".to_string()];
                for ind in &list {
                    if !themes.contains(&ind.theme) {
                        themes.push(ind.theme.clone());
                    }
                }
                let chips = themes
                .into_iter()
                .map(|t| {
                    let t_click = t.clone();
                    let t_active = t.clone();
                    let t_label = t.clone();
                    view! {
                        <button
                        class="chip"
                        class:active=move || theme.get() == t_active.clone()
                        on:click=move |_| set_theme.set(t_click.clone())
                        >
                        {t_label}
                        </button>
                    }
                })
                .collect_view();
                view! {
                    <div class="chips">{chips}</div>
                    <div class="cards">
                    <For
                    each=move || {
                        let t = theme.get();
                        list.iter()
                        .filter(|i| t == "All" || i.theme == t)
                        .cloned()
                        .collect::<Vec<_>>()
                    }
                    key=|ind| ind.code.clone()
                    children=|ind| view! { <IndicatorCard ind=ind/> }
                    />
                    </div>
                }
                .into_any()
            }
        }}
        </section>
        </div>
        <div class:hidden=move || tab.get() != "districts">
        <DistrictsView/>
        </div>
        <div class:hidden=move || tab.get() != "projects">
        <ProjectsTracker/>
        </div>
        <div class:hidden=move || tab.get() != "sources">
        <SourcesView/>
        </div>
        </main>
        <ProjectDetail/>
        <footer class="site-footer">
        <div class="wrap">
        <p>
        "Sources: World Bank Open Data, cdf.local.gov.mw, ppda.mw, finance.gov.mw, HDX and MEC. Values can differ from official figures. See the Sources tab for links."
        </p>
        <p class="credit">
        "Photos: Craig Manners, Abrahan Echeverria, Omar Hakeem (Unsplash) and Sinal Multimedia (Pexels). Free licence."
        </p>
        </div>
        </footer>
    }
}

fn main() {
    leptos::mount::mount_to_body(|| view! { <App/> });
}use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

mod detail;
mod districts;
mod projects;
mod sources;
use detail::ProjectDetail;
use districts::DistrictsView;
use projects::ProjectsTracker;
use sources::SourcesView;

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Point {
    year: i32,
    value: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Indicator {
    theme: String,
    code: String,
    label: String,
    unit: String,
    data: Vec<Point>,
}

#[derive(Clone, Debug, Deserialize)]
struct Overview {
    indicators: Vec<Indicator>,
}

#[derive(Deserialize)]
struct Council {
    population: Option<u64>,
}

#[derive(Deserialize)]
struct Reference {
    councils: Vec<Council>,
}

/// The 28 districts and 4 cities. Municipal and town councils sit inside them.
const COUNCILS_WITH_POPULATION: usize = 32;

/// National total from the live district figures. Returns None unless all
/// are present, so a partial sum is never shown as the national figure.
async fn fetch_population() -> Option<u64> {
    let resp = Request::get("/api/reference").send().await.ok()?;
    if !resp.ok() {
        return None;
    }
    let reference = resp.json::<Reference>().await.ok()?;
    let found: Vec<u64> = reference
    .councils
    .iter()
    .filter_map(|c| c.population)
    .collect();
    (found.len() == COUNCILS_WITH_POPULATION).then(|| found.iter().sum())
}

#[derive(Clone)]
enum LoadState {
    Loading,
    Error(String),
    Ready(Vec<Indicator>),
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

fn fmt_value(value: f64, unit: &str) -> String {
    if !value.is_finite() {
        return "-".to_string();
    }
    let abs = value.abs();
    match unit {
        "US$" => {
            if abs >= 1e9 {
                format!("${:.2} billion", value / 1e9)
            } else if abs >= 1e6 {
                format!("${:.1} million", value / 1e6)
            } else {
                format!("${}", group_thousands(value.round() as i64))
            }
        }
        "%" => format!("{value:.1}%"),
        "% of GDP" => format!("{value:.1}% of GDP"),
        "% gross" => format!("{value:.1}% gross"),
        "years" => format!("{value:.1} years"),
        "per 1,000 live births" => format!("{value:.1} per 1,000"),
        "per 1,000 people" => format!("{value:.2}"),
        "per 100 people" => format!("{value:.1}"),
        "index" => format!("{value:.1}"),
        _ => group_thousands(value.round() as i64),
    }
}

struct Spark {
    line: String,
    area: String,
    cx: String,
    cy: String,
    aria: String,
    single: bool,
}

/// Build the SVG parts for the trend chart of up to 20 points.
fn make_spark(points: &[Point]) -> Option<Spark> {
    let first = points.first()?;
    let last = points.last()?;
    let aria = format!("Trend chart from {} to {}", first.year, last.year);
    if points.len() == 1 {
        return Some(Spark {
            line: String::new(),
                    area: String::new(),
                    cx: "120".to_string(),
                    cy: "32".to_string(),
                    aria,
                    single: true,
        });
    }
    let (w, h, pad) = (240.0_f64, 64.0_f64, 6.0_f64);
    let min = points.iter().map(|p| p.value).fold(f64::INFINITY, f64::min);
    let max = points.iter().map(|p| p.value).fold(f64::NEG_INFINITY, f64::max);
    let span = if (max - min).abs() < f64::EPSILON { 1.0 } else { max - min };
    let n = (points.len() - 1) as f64;
    let coords: Vec<(f64, f64)> = points
    .iter()
    .enumerate()
    .map(|(i, p)| {
        let x = pad + (i as f64 / n) * (w - pad * 2.0);
        let y = h - pad - ((p.value - min) / span) * (h - pad * 2.0);
        (x, y)
    })
    .collect();
    let line = coords
    .iter()
    .map(|(x, y)| format!("{x:.1},{y:.1}"))
    .collect::<Vec<_>>()
    .join(" ");
    let (fx, _fy) = coords[0];
    let (lx, ly) = coords[coords.len() - 1];
    let area = format!("M{fx:.1},{:.1} L{} L{lx:.1},{:.1} Z", h - 2.0, line, h - 2.0);
    Some(Spark {
        line,
         area,
         cx: format!("{lx:.1}"),
         cy: format!("{ly:.1}"),
         aria,
         single: false,
    })
}

#[component]
fn IndicatorCard(ind: Indicator) -> impl IntoView {
    let unit = ind.unit.clone();
    let label = ind.label.clone();
    let theme = ind.theme.clone();
    let csv_href = format!("/api/export.csv?indicators={}", ind.code);

    let latest = ind.data.last().cloned();
    let total_points = ind.data.len();
    let recent: Vec<Point> = {
        let skip = ind.data.len().saturating_sub(20);
        ind.data[skip..].to_vec()
    };
    let has_data = !ind.data.is_empty();
    let range = match (recent.first(), recent.last()) {
        (Some(a), Some(b)) => format!(
            "{} to {} ({} data points)",
                                      a.year, b.year, total_points
        ),
        _ => String::new(),
    };
    let spark = make_spark(&recent);
    let rows: Vec<(i32, String)> = ind
    .data
    .iter()
    .rev()
    .map(|p| (p.year, fmt_value(p.value, &unit)))
    .collect();

    view! {
        <article class="card">
        <span class="theme">{theme}</span>
        <h3>{label}</h3>
        {match latest {
            Some(p) => {
                let latest_text = fmt_value(p.value, &unit);
                let latest_year = format!("latest: {}", p.year);
                view! {
                    <div class="latest">
                    <span class="value">{latest_text}</span>
                    <span class="year">{latest_year}</span>
                    </div>
                }
                .into_any()
            }
            None => view! { <div class="spark-empty">"No data for Malawi in this series."</div> }.into_any(),
        }}
        {match spark {
            Some(s) => {
                let has_line = !s.single;
                view! {
                    <svg viewBox="0 0 240 64" preserveAspectRatio="none" role="img" aria-label=s.aria.clone()>
                    {has_line.then(|| {
                        view! {
                            <path d=s.area.clone() fill="rgba(27,122,67,0.10)"></path>
                            <polyline
                            points=s.line.clone()
                            fill="none"
                            stroke="#1b7a43"
                            stroke-width="2"
                            stroke-linejoin="round"
                            stroke-linecap="round"
                            ></polyline>
                        }
                    })}
                    <circle cx=s.cx.clone() cy=s.cy.clone() r="3" fill="#ce1126"></circle>
                    </svg>
                }
                .into_any()
            }
            None => view! { <div class="spark-empty">"No chart: no data points."</div> }.into_any(),
        }}
        <div class="muted" style="font-size:.78rem">{range}</div>
        <div class="foot">
        {has_data.then(|| {
            view! {
                <details>
                <summary>"View table"</summary>
                <div class="data-table">
                <table>
                <thead>
                <tr>
                <th>"Year"</th>
                <th class="num">"Value"</th>
                </tr>
                </thead>
                <tbody>
                {rows
                    .into_iter()
                    .map(|(year, value)| {
                        view! {
                            <tr>
                            <td>{year}</td>
                            <td class="num">{value}</td>
                            </tr>
                        }
                    })
                    .collect_view()}
                    </tbody>
                    </table>
                    </div>
                    </details>
            }
        })}
        <a href=csv_href download>"Download CSV"</a>
        </div>
        </article>
    }
}

#[component]
fn App() -> impl IntoView {
    let (data, set_data) = signal(LoadState::Loading);
    let (theme, set_theme) = signal(String::from("All"));
    let (tab, set_tab) = signal(String::from("national"));
    let (population, set_population) = signal(None::<u64>);

    spawn_local(async move {
        set_population.set(fetch_population().await);
    });

    spawn_local(async move {
        let result = async {
            let resp = Request::get("/api/overview")
            .send()
            .await
            .map_err(|e| format!("Could not reach the server: {e}"))?;
            if !resp.ok() {
                return Err(format!("Server error: HTTP {}", resp.status()));
            }
            let body = resp
            .json::<Overview>()
            .await
            .map_err(|e| format!("Bad data from the server: {e}"))?;
            Ok::<_, String>(body.indicators)
        }
        .await;
        match result {
            Ok(list) => set_data.set(LoadState::Ready(list)),
                Err(e) => set_data.set(LoadState::Error(e)),
        }
    });

    view! {
        <header class="site-header">
        <div class="wrap header-inner">
        <div class="brand">
        <img class="logo-mark" src="/assets/brand/logo-mark.png" alt="" width="48" height="48" />
        <div>
        <h1>"CHITUKUKO"</h1>
        <p class="tagline">"Development Indices for Malawi"</p>
        </div>
        </div>
        <nav class="tabs" role="tablist">
        <button
        class="tab"
        class:active=move || tab.get() == "national"
        on:click=move |_| set_tab.set(String::from("national"))
        >
        "National indicators"
        </button>
        <button
        class="tab"
        class:active=move || tab.get() == "districts"
        on:click=move |_| set_tab.set(String::from("districts"))
        >
        "Districts"
        </button>
        <button
        class="tab"
        class:active=move || tab.get() == "projects"
        on:click=move |_| set_tab.set(String::from("projects"))
        >
        "Projects tracker"
        </button>
        <button
        class="tab"
        class:active=move || tab.get() == "sources"
        on:click=move |_| set_tab.set(String::from("sources"))
        >
        "Sources"
        </button>
        </nav>
        </div>
        </header>
        <main class="wrap">
        <div class:hidden=move || tab.get() != "national">
        <section class="panel">
        <div class="hero hero-photo" style="background-image: url('/assets/photos/hero.jpg')">
        <div class="hero-copy">
        <span class="hero-eyebrow">"Overview"</span>
        <h2>"National indicators"</h2>
        <p>
        "World Bank time series for Malawi. Headline figures below. Open a card's table for the full series, or download CSV."
        </p>
        <div class="hero-actions">
        <a class="btn btn-light" href="/api/export.csv" download>"Download all (CSV)"</a>
        </div>
        </div>
        {move || match data.get() {
            LoadState::Ready(list) => {
                let mut figures: Vec<(&'static str, String, String)> = Vec::new();
                for (code, label) in [
                    ("NY.GDP.MKTP.CD", "GDP"),
                    ("NY.GDP.PCAP.CD", "GDP per person"),
                    ("SP.DYN.LE00.IN", "Life expectancy"),
                    ("SI.POV.NAHC", "Poverty rate"),
                ] {
                    if let Some(ind) = list.iter().find(|i| i.code == code) {
                        if let Some(p) = ind.data.last() {
                            figures.push((
                                label,
                                fmt_value(p.value, &ind.unit),
                                          format!("latest {}", p.year),
                            ));
                        }
                    }
                }
                if let Some(total) = population.get() {
                    figures.push((
                        "Population",
                        format!("{:.2} million", total as f64 / 1e6),
                            "2023 projection, HDX".to_string(),
                    ));
                }
                view! {
                    <div class="hero-figures">
                    {figures
                        .into_iter()
                        .map(|(label, value, year)| {
                            view! {
                                <div class="hero-fig">
                                <span class="hero-num">{value}</span>
                                <span class="hero-label">{label}</span>
                                <span class="hero-year">{year}</span>
                                </div>
                            }
                        })
                        .collect_view()}
                        </div>
                }
                .into_any()
            }
            _ => ().into_any(),
        }}
        </div>
        {move || match data.get() {
            LoadState::Loading => {
                view! {
                    <p class="muted">"Loading data from the World Bank..."</p>
                }
                .into_any()
            }
            LoadState::Error(e) => view! { <div class="error">{e}</div> }.into_any(),
            LoadState::Ready(list) => {
                let mut themes = vec!["All".to_string()];
                for ind in &list {
                    if !themes.contains(&ind.theme) {
                        themes.push(ind.theme.clone());
                    }
                }
                let chips = themes
                .into_iter()
                .map(|t| {
                    let t_click = t.clone();
                    let t_active = t.clone();
                    let t_label = t.clone();
                    view! {
                        <button
                        class="chip"
                        class:active=move || theme.get() == t_active.clone()
                        on:click=move |_| set_theme.set(t_click.clone())
                        >
                        {t_label}
                        </button>
                    }
                })
                .collect_view();
                view! {
                    <div class="chips">{chips}</div>
                    <div class="cards">
                    <For
                    each=move || {
                        let t = theme.get();
                        list.iter()
                        .filter(|i| t == "All" || i.theme == t)
                        .cloned()
                        .collect::<Vec<_>>()
                    }
                    key=|ind| ind.code.clone()
                    children=|ind| view! { <IndicatorCard ind=ind/> }
                    />
                    </div>
                }
                .into_any()
            }
        }}
        </section>
        </div>
        <div class:hidden=move || tab.get() != "districts">
        <DistrictsView/>
        </div>
        <div class:hidden=move || tab.get() != "projects">
        <ProjectsTracker/>
        </div>
        <div class:hidden=move || tab.get() != "sources">
        <SourcesView/>
        </div>
        </main>
        <ProjectDetail/>
        <footer class="site-footer">
        <div class="wrap">
        <p>
        "Sources: World Bank Open Data, cdf.local.gov.mw, ppda.mw, finance.gov.mw, HDX and MEC. Values can differ from official figures. See the Sources tab for links."
        </p>
        <p class="credit">
        "Photos: Craig Manners, Abrahan Echeverria, Omar Hakeem (Unsplash) and Sinal Multimedia (Pexels). Free licence."
        </p>
        </div>
        </footer>
    }
}

fn main() {
    leptos::mount::mount_to_body(|| view! { <App/> });
}
