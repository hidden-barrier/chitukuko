use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
struct CouncilRow {
    name: String,
    region: String,
    kind: String,
    constituencies: u32,
    allocation_mwk: f64,
    population: Option<u64>,
    allocation_per_person_mwk: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
struct RefResp {
    councils: Vec<CouncilRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct CdfRow {
    district: String,
    budget_mwk: f64,
    progress: u8,
}

#[derive(Clone, Debug, Deserialize)]
struct CdfResp {
    projects: Vec<CdfRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct OwnRow {
    district: String,
    budget_mwk: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct OwnResp {
    projects: Vec<OwnRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct MapResp {
    features: Vec<MapFeature>,
}

#[derive(Clone, Debug, Deserialize)]
struct MapFeature {
    properties: MapProps,
    geometry: MapGeometry,
}

#[derive(Clone, Debug, Deserialize)]
struct MapProps {
    name: String,
}

#[derive(Clone, Debug, Deserialize)]
struct MapGeometry {
    #[serde(rename = "type")]
    kind: String,
    coordinates: serde_json::Value,
}

#[derive(Clone, PartialEq)]
struct MapShape {
    name: String,
    council: String,
    d: String,
}

#[derive(Clone, PartialEq)]
struct DistrictRow {
    name: String,
    region: String,
    kind: String,
    population: Option<u64>,
    constituencies: u32,
    allocation: f64,
    per_person: Option<f64>,
    cdf_count: usize,
    cdf_budget: f64,
    cdf_avg: f64,
    tracked_count: usize,
    tracked_budget: f64,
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

fn fmt_mwk(v: f64) -> String {
    if !v.is_finite() {
        return "-".to_string();
    }
    let a = v.abs();
    let trim = |x: f64, digits: usize| -> String {
        let s = format!("{x:.digits$}");
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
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

fn fmt_per_person(v: f64) -> String {
    if !v.is_finite() || v <= 0.0 {
        return "-".to_string();
    }
    format!("K{}", group_thousands(v.round() as i64))
}

async fn fetch_json<T: for<'de> Deserialize<'de>>(url: &str, label: &str) -> Result<T, String> {
    let resp = Request::get(url)
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if !resp.ok() {
        return Err(format!("{label}: server error HTTP {}", resp.status()));
    }
    resp.json::<T>()
        .await
        .map_err(|e| format!("Bad {label} data from the server: {e}"))
}

/// Match a boundary feature name (HDX COD) to a council name used by this app.
fn map_council_name(name: &str) -> String {
    match name {
        "Mzimba" => "M'mbelwa (Mzimba)".to_string(),
        "Nkhatabay" => "Nkhata Bay".to_string(),
        other => other.to_string(),
    }
}

fn parse_ring(v: &serde_json::Value) -> Vec<(f64, f64)> {
    v.as_array()
        .map(|pts| {
            pts.iter()
                .filter_map(|p| {
                    let a = p.as_array()?;
                    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Turn the district boundaries into SVG paths and a viewBox.
fn build_shapes(resp: &MapResp) -> (Vec<MapShape>, String) {
    let mut shapes: Vec<(String, Vec<Vec<(f64, f64)>>)> = Vec::new();
    for f in &resp.features {
        let coord = &f.geometry.coordinates;
        let poly_arrays: Vec<Vec<&serde_json::Value>> = if f.geometry.kind == "Polygon" {
            coord
                .as_array()
                .map(|rings| vec![rings.iter().collect()])
                .unwrap_or_default()
        } else {
            coord
                .as_array()
                .map(|polys| {
                    polys
                        .iter()
                        .filter_map(|p| p.as_array().map(|r| r.iter().collect()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
        for poly in poly_arrays {
            for rv in poly {
                let ring = parse_ring(rv);
                if ring.len() >= 4 {
                    rings.push(ring);
                }
            }
        }
        if !rings.is_empty() {
            shapes.push((f.properties.name.clone(), rings));
        }
    }
    let (mut min_lon, mut max_lon, mut min_lat, mut max_lat) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for (_, rings) in &shapes {
        for ring in rings {
            for (lon, lat) in ring {
                min_lon = min_lon.min(*lon);
                max_lon = max_lon.max(*lon);
                min_lat = min_lat.min(*lat);
                max_lat = max_lat.max(*lat);
            }
        }
    }
    if shapes.is_empty() || !min_lon.is_finite() {
        return (Vec::new(), String::from("0 0 300 700"));
    }
    let cos_lat = ((min_lat + max_lat) / 2.0).to_radians().cos();
    let span_x = ((max_lon - min_lon) * cos_lat).max(1e-6);
    let span_y = (max_lat - min_lat).max(1e-6);
    let pad = 8.0;
    let (target_w, target_h) = (400.0, 700.0);
    let k = ((target_w - 2.0 * pad) / span_x).min((target_h - 2.0 * pad) / span_y);
    let w = span_x * k + 2.0 * pad;
    let h = span_y * k + 2.0 * pad;
    let out: Vec<MapShape> = shapes
        .into_iter()
        .map(|(name, rings)| {
            let mut d = String::new();
            for ring in rings {
                for (i, (lon, lat)) in ring.iter().enumerate() {
                    let x = pad + (lon - min_lon) * cos_lat * k;
                    let y = pad + (max_lat - lat) * k;
                    d.push(if i == 0 { 'M' } else { 'L' });
                    d.push_str(&format!("{x:.1} {y:.1}"));
                }
                d.push('Z');
            }
            MapShape {
                council: map_council_name(&name),
                name,
                d,
            }
        })
        .collect();
    (out, format!("0 0 {w:.0} {h:.0}"))
}

/// Map a value to one of five colour levels (0 means no data).
/// Uses a log scale so small values stay visible when the range is wide.
fn level_for(value: f64, min: f64, max: f64) -> u8 {
    if value <= 0.0 || max <= 0.0 {
        return 0;
    }
    if max <= min {
        return 3;
    }
    let t = (value.ln() - min.ln()) / (max.ln() - min.ln());
    (1.0 + t.clamp(0.0, 1.0) * 4.99).floor() as u8
}

#[component]
pub fn DistrictsView() -> impl IntoView {
    let (councils, set_councils) = signal(Vec::<CouncilRow>::new());
    let (cdf, set_cdf) = signal(Vec::<CdfRow>::new());
    let (tracked, set_tracked) = signal(Vec::<OwnRow>::new());
    let (shapes, set_shapes) = signal(Vec::<MapShape>::new());
    let (map_vb, set_map_vb) = signal(String::from("0 0 300 700"));
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(None::<String>);
    let (region, set_region) = signal(String::from("All"));
    let (search, set_search) = signal(String::new());
    let (map_metric, set_map_metric) = signal(String::from("projects"));
    let (selected, set_selected) = signal(None::<String>);

    spawn_local(async move {
        let mut errors = Vec::new();
        match fetch_json::<RefResp>("/api/reference", "council list").await {
            Ok(r) => set_councils.set(r.councils),
            Err(e) => errors.push(e),
        }
        match fetch_json::<MapResp>("/api/map/districts", "district map").await {
            Ok(m) => {
                let (sh, vb) = build_shapes(&m);
                set_shapes.set(sh);
                set_map_vb.set(vb);
            }
            Err(e) => errors.push(e),
        }
        match fetch_json::<OwnResp>("/api/projects", "tracked projects").await {
            Ok(o) => set_tracked.set(o.projects),
            Err(e) => errors.push(e),
        }
        match fetch_json::<CdfResp>("/api/cdf/projects", "CDF dashboard").await {
            Ok(p) => set_cdf.set(p.projects),
            Err(e) => errors.push(e),
        }
        if !errors.is_empty() {
            set_error.set(Some(errors.join(" | ")));
        }
        set_loading.set(false);
    });

    let base_rows = Memo::new(move |_| {
        let cdf = cdf.get();
        let tracked = tracked.get();
        let mut list: Vec<DistrictRow> = councils
            .get()
            .into_iter()
            .map(|c| {
                let mine: Vec<&CdfRow> = cdf.iter().filter(|p| p.district == c.name).collect();
                let cdf_count = mine.len();
                let cdf_budget: f64 = mine.iter().map(|p| p.budget_mwk).sum();
                let cdf_avg = if cdf_count == 0 {
                    0.0
                } else {
                    mine.iter().map(|p| p.progress as f64).sum::<f64>() / cdf_count as f64
                };
                let own: Vec<&OwnRow> = tracked.iter().filter(|p| p.district == c.name).collect();
                let tracked_count = own.len();
                let tracked_budget: f64 = own.iter().map(|p| p.budget_mwk).sum();
                DistrictRow {
                    name: c.name,
                    region: c.region,
                    kind: c.kind,
                    population: c.population,
                    constituencies: c.constituencies,
                    allocation: c.allocation_mwk,
                    per_person: c.allocation_per_person_mwk,
                    cdf_count,
                    cdf_budget,
                    cdf_avg,
                    tracked_count,
                    tracked_budget,
                }
            })
            .collect();
        let rank = |r: &str| match r {
            "Northern" => 0,
            "Central" => 1,
            "Southern" => 2,
            _ => 3,
        };
        list.sort_by(|a, b| {
            rank(&a.region)
                .cmp(&rank(&b.region))
                .then_with(|| a.name.cmp(&b.name))
        });
        list
    });

    let filtered = move || -> Vec<DistrictRow> {
        let f_region = region.get();
        let q = search.get().trim().to_lowercase();
        let only = selected.get();
        base_rows.get()
            .into_iter()
            .filter(|r| {
                only.as_deref().map_or(true, |s| r.name == s)
                    && (f_region == "All" || r.region == f_region)
                    && (q.is_empty()
                        || r.name.to_lowercase().contains(&q)
                        || r.region.to_lowercase().contains(&q))
            })
            .collect()
    };

    // Value shown on the map and in the tooltip: (this council, lowest, highest across the map).
    let value_of = move |council: &str| -> (f64, f64, f64) {
        let rows = base_rows.get();
        let metric = map_metric.get();
        let get = |r: &DistrictRow| match metric.as_str() {
            "perperson" => r.per_person.unwrap_or(0.0),
            _ => r.cdf_count as f64,
        };
        let positive: Vec<f64> = rows.iter().map(|r| get(r)).filter(|v| *v > 0.0).collect();
        let min = positive.iter().copied().fold(f64::INFINITY, f64::min);
        let max = positive.iter().copied().fold(0.0_f64, f64::max);
        let mine = rows
            .iter()
            .find(|r| r.name == council)
            .map(|r| get(r))
            .unwrap_or(0.0);
        (mine, min, max)
    };

    // Select a council from the map or the bar list: it filters the table and shows its figures.
    let select = move |council: String| {
        if selected.get_untracked().as_deref() == Some(council.as_str()) {
            set_selected.set(None);
        } else {
            set_selected.set(Some(council));
            set_region.set(String::from("All"));
            set_search.set(String::new());
        }
    };

    let clear = move |_| {
        set_selected.set(None);
    };

    view! {
        <section class="panel">
            <div class="page-hero">
                <img class="page-hero-img" src="/assets/photos/districts.jpg" alt="" />
                <div class="page-hero-body">
                    <span class="eyebrow">"Local data"</span>
                    <h2>"District picture"</h2>
                    <p>
                        "CDF money, population and projects for all 36 councils. Population: 2023 projection from HDX, based on the NSO 2018 census. Allocation: K5 billion per constituency, Annex 5 of the 2026/27 Approved Financial Statement."
                    </p>
                </div>
            </div>

            {move || error.get().map(|e| view! { <div class="error">{e}</div> })}
            {move || loading.get().then(|| view! { <p class="muted">"Loading district data..."</p> })}

            <div class="stats">
                {move || {
                    let all = base_rows.get();
                    if all.is_empty() {
                        return ().into_any();
                    }
                    ["Northern", "Central", "Southern"]
                        .iter()
                        .map(|reg| {
                            let rows: Vec<&DistrictRow> = all.iter().filter(|r| r.region == *reg).collect();
                            let pop: u64 = rows.iter().filter_map(|r| r.population).sum();
                            let alloc: f64 = rows.iter().map(|r| r.allocation).sum();
                            let per: f64 = if pop > 0 { alloc / pop as f64 } else { 0.0 };
                            let cdf_projects: usize = rows.iter().map(|r| r.cdf_count).sum();
                            let cdf_budget: f64 = rows.iter().map(|r| r.cdf_budget).sum();
                            view! {
                                <div class="stat">
                                    <span class="stat-label">{format!("{} Region", reg)}</span>
                                    <span class="stat-num">{fmt_mwk(alloc)}</span>
                                    <span class="stat-sub">
                                        {format!(
                                            "CDF 2026/27, population {}, {} per person",
                                            if pop > 0 { group_thousands(pop as i64) } else { "-".to_string() },
                                            fmt_per_person(per),
                                        )}
                                    </span>
                                    <span class="stat-sub">
                                        {format!(
                                            "{} CDF projects, {} budget",
                                            cdf_projects,
                                            fmt_mwk(cdf_budget),
                                        )}
                                    </span>
                                </div>
                            }
                        })
                        .collect_view()
                        .into_any()
                }}
            </div>

            <div class="map-layout">
                <div class="map-card">
                    <div class="map-head">
                        <div>
                            <h3>"Map of districts"</h3>
                            <p class="muted small">
                                "Click a district to see its figures and filter the table. Boundaries: HDX COD-AB 2023."
                            </p>
                        </div>
                        <div class="chips">
                            <button
                                class="chip chip-sm"
                                class:active=move || map_metric.get() == "projects"
                                on:click=move |_| set_map_metric.set(String::from("projects"))
                            >
                                "CDF projects"
                            </button>
                            <button
                                class="chip chip-sm"
                                class:active=move || map_metric.get() == "perperson"
                                on:click=move |_| set_map_metric.set(String::from("perperson"))
                            >
                                "Allocation per person"
                            </button>
                        </div>
                    </div>
                    <div class="map-body">
                    <div class="map-box">
                        {move || {
                            if !shapes.get().is_empty() {
                                return ().into_any();
                            }
                            let msg = if loading.get() {
                                "Loading map..."
                            } else {
                                "The map is not available right now. The table below still has all the figures."
                            };
                            view! { <p class="muted map-loading">{msg}</p> }.into_any()
                        }}
                        <svg
                            class="map-svg"
                            class:hidden=move || shapes.get().is_empty()
                            viewBox=move || map_vb.get()
                            role="img"
                            aria-label="Map of Malawi districts and cities"
                        >
                            <For
                                each=move || shapes.get()
                                key=|s| s.name.clone()
                                children=move |s| {
                                    let c_class = s.council.clone();
                                    let c_click = s.council.clone();
                                    let tip_name = s.name.clone();
                                    let d = s.d.clone();
                                    view! {
                                        <path
                                            d=d
                                            class=move || {
                                                let (v, min, max) = value_of(&c_class);
                                                let mut cls = format!("map-path l{}", level_for(v, min, max));
                                                if selected.get().as_deref() == Some(c_class.as_str()) {
                                                    cls.push_str(" sel");
                                                }
                                                cls
                                            }
                                            on:click=move |_| select(c_click.clone())
                                        >
                                            <title>
                                                {move || {
                                                    let (v, _, _) = value_of(&tip_name);
                                                    if map_metric.get() == "perperson" {
                                                        format!("{}: {} per person", tip_name, fmt_per_person(v))
                                                    } else {
                                                        format!(
                                                            "{}: {} CDF dashboard projects",
                                                            tip_name,
                                                            v.round() as i64
                                                        )
                                                    }
                                                }}
                                            </title>
                                        </path>
                                    }
                                }
                            />
                        </svg>
                    </div>
                    <div class="map-side">
                    <div class="map-legend">
                        <span>"Less"</span>
                        <i class="l0"></i>
                        <i class="l1"></i>
                        <i class="l2"></i>
                        <i class="l3"></i>
                        <i class="l4"></i>
                        <i class="l5"></i>
                        <span>"More"</span>
                        <span class="map-legend-sel"><i></i>"Selected"</span>
                    </div>
                    {move || {
                        let Some(sel) = selected.get() else {
                            return view! {
                                <p class="muted small map-hint">
                                    "Click a district on the map to see its figures here."
                                </p>
                            }
                                .into_any();
                        };
                        let Some(r) = base_rows.get().into_iter().find(|r| r.name == sel) else {
                            return ().into_any();
                        };
                        let pop = r
                            .population
                            .map(|p| group_thousands(p as i64))
                            .unwrap_or_else(|| "-".to_string());
                        let per = r
                            .per_person
                            .map(fmt_per_person)
                            .unwrap_or_else(|| "-".to_string());
                        view! {
                            <div class="map-info">
                                <div class="map-info-head">
                                    <strong>{r.name.clone()}</strong>
                                    <span class="muted small">{format!("{} Region", r.region)}</span>
                                    <button class="link-btn" on:click=clear>"Clear"</button>
                                </div>
                                <div class="map-info-grid">
                                    <div><span>"Population 2023"</span><b>{pop}</b></div>
                                    <div><span>"Constituencies"</span><b>{r.constituencies}</b></div>
                                    <div><span>"CDF 2026/27 allocation"</span><b>{fmt_mwk(r.allocation)}</b></div>
                                    <div><span>"Per person"</span><b>{per}</b></div>
                                    <div>
                                        <span>"CDF projects"</span>
                                        <b>{format!("{} ({})", r.cdf_count, fmt_mwk(r.cdf_budget))}</b>
                                    </div>
                                    <div>
                                        <span>"Tracked projects"</span>
                                        <b>{r.tracked_count}</b>
                                    </div>
                                </div>
                            </div>
                        }
                        .into_any()
                    }}
                    </div>
                    </div>
                </div>
                <div class="rank-card">
                    <h3>"Allocation per person"</h3>
                    <p class="muted small">
                        "Top 10 councils, CDF 2026/27. Click a bar to select it on the map."
                    </p>
                    <div class="rank-list">
                        {move || {
                            let mut rows: Vec<DistrictRow> = base_rows.get()
                                .into_iter()
                                .filter(|r| r.per_person.is_some())
                                .collect();
                            rows.sort_by(|a, b| {
                                b.per_person
                                    .partial_cmp(&a.per_person)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            });
                            rows.truncate(10);
                            let max = rows.first().and_then(|r| r.per_person).unwrap_or(1.0).max(1.0);
                            rows.into_iter()
                                .map(|r| {
                                    let sel_c = r.name.clone();
                                    let click_c = r.name.clone();
                                    let pct = (r.per_person.unwrap_or(0.0) / max * 100.0).max(3.0);
                                    let val = r
                                        .per_person
                                        .map(fmt_per_person)
                                        .unwrap_or_else(|| "-".to_string());
                                    view! {
                                        <button
                                            class="bar-row bar-btn"
                                            class:active=move || {
                                                selected.get().as_deref() == Some(sel_c.as_str())
                                            }
                                            on:click=move |_| select(click_c.clone())
                                        >
                                            <span class="bar-name">{r.name.clone()}</span>
                                            <span class="bar-track">
                                                <span style=format!("width:{pct:.0}%")></span>
                                            </span>
                                            <span class="bar-val">{val}</span>
                                        </button>
                                    }
                                })
                                .collect_view()
                        }}
                    </div>
                </div>
            </div>

            <div class="filters">
                <div class="chips">
                    {["All", "Northern", "Central", "Southern"]
                        .iter()
                        .map(|r| {
                            let r_click = r.to_string();
                            let r_active = r.to_string();
                            let r_label = r.to_string();
                            view! {
                                <button
                                    class="chip"
                                    class:active=move || region.get() == r_active.clone()
                                    on:click=move |_| set_region.set(r_click.clone())
                                >
                                    {r_label}
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
                <label class="field grow">
                    <span>"Search"</span>
                    <input
                        type="search"
                        placeholder="Council or region"
                        prop:value=move || search.get()
                        on:input=move |ev| set_search.set(event_target_value(&ev))
                    />
                </label>
            </div>

            {move || {
                if loading.get() && councils.get().is_empty() {
                    return ().into_any();
                }
                let list = filtered();
                if list.is_empty() {
                    return view! { <div class="empty">"No council matches these filters."</div> }.into_any();
                }
                let rows = list
                    .into_iter()
                    .map(|r| {
                        let kind = match r.kind.as_str() {
                            "City" => "City council",
                            "District" => "District council",
                            _ => "Municipal or town council",
                        };
                        let pop = match r.population {
                            Some(p) => group_thousands(p as i64),
                            None => "-".to_string(),
                        };
                        let per = r.per_person.map(fmt_per_person).unwrap_or_else(|| "-".to_string());
                        view! {
                            <tr>
                                <td>
                                    <strong>{r.name.clone()}</strong>
                                    <div class="muted small">{kind}</div>
                                </td>
                                <td>{r.region.clone()}</td>
                                <td class="num">{pop}</td>
                                <td class="num">{r.constituencies}</td>
                                <td class="num">{fmt_mwk(r.allocation)}</td>
                                <td class="num">{per}</td>
                                <td class="num">
                                    {r.cdf_count}
                                    <div class="muted small">{fmt_mwk(r.cdf_budget)}</div>
                                    <div class="muted small">
                                        {format!("{:.1}% avg progress", r.cdf_avg)}
                                    </div>
                                </td>
                                <td class="num">
                                    {r.tracked_count}
                                    <div class="muted small">{fmt_mwk(r.tracked_budget)}</div>
                                </td>
                            </tr>
                        }
                    })
                    .collect_view();
                view! {
                    <div class="table-wrap">
                        <table class="projects-table districts-table">
                            <thead>
                                <tr>
                                    <th>"Council"</th>
                                    <th>"Region"</th>
                                    <th class="num">"Population 2023"</th>
                                    <th class="num">"Constituencies"</th>
                                    <th class="num">"CDF 2026/27 allocation"</th>
                                    <th class="num">"Allocation per person"</th>
                                    <th class="num">"CDF dashboard projects"</th>
                                    <th class="num">"Tracked projects"</th>
                                </tr>
                            </thead>
                            <tbody>{rows}</tbody>
                        </table>
                    </div>
                }
                .into_any()
            }}

            <p class="muted small note">
                "The map and the 2023 population cover the 28 districts and 4 cities. The four municipal and town councils are inside district figures, so they show no separate population. Region population totals cover the 32 districts and cities."
            </p>
        </section>
    }
}