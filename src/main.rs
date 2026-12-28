use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use tower_http::services::ServeDir;

const TTL: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Serialize)]
struct Indicator {
    theme: &'static str,
    code: &'static str,
    label: &'static str,
    unit: &'static str,
}

const CATALOG: &[Indicator] = &[
    // GDP
    Indicator { theme: "GDP", code: "NY.GDP.MKTP.CD", label: "GDP, current US$", unit: "US$" },
    Indicator { theme: "GDP", code: "NY.GDP.PCAP.CD", label: "GDP per person, current US$", unit: "US$" },
    Indicator { theme: "GDP", code: "NY.GDP.MKTP.KD.ZG", label: "GDP growth, annual %", unit: "%" },
    // Poverty
    Indicator { theme: "Poverty", code: "SI.POV.DDAY", label: "Poverty headcount, $3.00 a day (2021 PPP)", unit: "%" },
    Indicator { theme: "Poverty", code: "SI.POV.NAHC", label: "Poverty headcount, national poverty line", unit: "%" },
    Indicator { theme: "Poverty", code: "SI.POV.GINI", label: "Gini index", unit: "index" },
    // Health
    Indicator { theme: "Health", code: "SP.DYN.LE00.IN", label: "Life expectancy at birth", unit: "years" },
    Indicator { theme: "Health", code: "SH.DYN.MORT", label: "Under-5 mortality", unit: "per 1,000 live births" },
    Indicator { theme: "Health", code: "SH.MED.PHYS.ZS", label: "Physicians", unit: "per 1,000 people" },
    Indicator { theme: "Health", code: "SH.STA.STNT.ZS", label: "Stunting, children under 5", unit: "%" },
    // Education
    Indicator { theme: "Education", code: "SE.ADT.LITR.ZS", label: "Adult literacy rate", unit: "%" },
    Indicator { theme: "Education", code: "SE.XPD.TOTL.GD.ZS", label: "Government spending on education", unit: "% of GDP" },
    Indicator { theme: "Education", code: "SE.PRM.CUAT.ZS", label: "Adults who completed primary school", unit: "%" },
    Indicator { theme: "Education", code: "SE.SEC.ENRR", label: "Secondary school enrolment", unit: "% gross" },
    // Infrastructure
    Indicator { theme: "Infrastructure", code: "EG.ELC.ACCS.ZS", label: "Access to electricity", unit: "%" },
    Indicator { theme: "Infrastructure", code: "IT.NET.USER.ZS", label: "Internet users", unit: "%" },
    Indicator { theme: "Infrastructure", code: "SH.H2O.SMDW.ZS", label: "Safely managed drinking water", unit: "%" },
    Indicator { theme: "Infrastructure", code: "IT.CEL.SETS.P2", label: "Mobile subscriptions", unit: "per 100 people" },
];

#[derive(Clone, Serialize)]
struct Point {
    year: i32,
    value: f64,
}

#[derive(Clone, Serialize)]
struct Series {
    code: String,
    name: String,
    data: Vec<Point>,
}

struct Cached<T> {
    at: Instant,
    value: T,
}

/// Serve from cache; refresh after TTL; keep old data if the refresh fails.
/// The lock is held during the fetch, so only one refresh runs at a time.
async fn cached<T: Clone>(
    slot: &Mutex<Option<Cached<T>>>,
    what: &str,
    fetch: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let mut slot = slot.lock().await;
    if let Some(hit) = slot.as_ref()
        && hit.at.elapsed() < TTL
    {
        return Ok(hit.value.clone());
    }
    match fetch.await {
        Ok(value) => {
            *slot = Some(Cached { at: Instant::now(), value: value.clone() });
            Ok(value)
        }
        Err(e) => {
            let Some(hit) = slot.as_mut() else {
                return Err(e);
            };
            eprintln!("{what} refresh failed, serving old data: {e}");
            // Try again in 5 minutes.
            let retry = Duration::from_secs(300);
            hit.at = Instant::now().checked_sub(TTL - retry).unwrap_or(hit.at);
            Ok(hit.value.clone())
        }
    }
}

struct AppState {
    client: reqwest::Client,
    series: Mutex<HashMap<String, Cached<Series>>>,
    projects: Mutex<Vec<Project>>,
    data_file: PathBuf,
    /// Needed to add, edit or delete tracker entries.
    admin_token: Option<String>,
    /// True when the server accepts connections from other machines.
    public: bool,
    cdf: Mutex<Option<Cached<CdfSnapshot>>>,
    ppda: Mutex<Option<Cached<PpdaSnapshot>>>,
    population: Mutex<Option<Cached<HashMap<String, u64>>>>,
}

impl AppState {
    fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("malawi-data/0.1")
            .build()
            .expect("http client");
        let data_file = std::env::var("MALAWI_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data")))
            .join("projects.json");
        let projects: Vec<Project> = std::fs::read_to_string(&data_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            client,
            series: Mutex::new(HashMap::new()),
            projects: Mutex::new(projects),
            data_file,
            admin_token: std::env::var("ADMIN_TOKEN").ok().filter(|t| !t.is_empty()),
            public: !host().is_loopback(),
            cdf: Mutex::new(None),
            ppda: Mutex::new(None),
            population: Mutex::new(None),
        }
    }
}

async fn load_series(state: &AppState, code: &str) -> Result<Series, String> {
    if let Some(hit) = state.series.lock().await.get(code) {
        if hit.at.elapsed() < TTL {
            return Ok(hit.value.clone());
        }
    }

    let url = format!(
        "https://api.worldbank.org/v2/country/MWI/indicator/{code}?format=json&per_page=100"
    );
    let body: Value = state
        .client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("World Bank request failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("World Bank returned bad JSON: {e}"))?;

    let rows = body
        .get(1)
        .and_then(|v| v.as_array())
        .ok_or_else(|| "World Bank returned no data rows".to_string())?;

    let mut name = CATALOG
        .iter()
        .find(|i| i.code == code)
        .map(|i| i.label.to_string())
        .unwrap_or_else(|| code.to_string());
    let mut data = Vec::new();
    for row in rows {
        if let Some(n) = row["indicator"]["value"].as_str() {
            if !n.is_empty() {
                name = n.to_string();
            }
        }
        let Some(year) = row["date"].as_str().and_then(|d| d.parse::<i32>().ok()) else {
            continue;
        };
        if let Some(value) = row["value"].as_f64() {
            data.push(Point { year, value });
        }
    }
    data.sort_by_key(|p| p.year);

    let series = Series {
        code: code.to_string(),
        name,
        data,
    };
    state
        .series
        .lock()
        .await
        .insert(code.to_string(), Cached { at: Instant::now(), value: series.clone() });
    Ok(series)
}

/// One request for the page: all World Bank series, in catalog order.
async fn overview(State(state): State<Arc<AppState>>) -> Response {
    let mut set = tokio::task::JoinSet::new();
    for (pos, ind) in CATALOG.iter().copied().enumerate() {
        let state = state.clone();
        set.spawn(async move {
            let series = load_series(&state, ind.code).await?;
            Ok::<_, String>((pos, ind, series))
        });
    }

    let mut items = Vec::new();
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(item)) => items.push(item),
            Ok(Err(e)) => return error(StatusCode::BAD_GATEWAY, &e),
            Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &format!("Task failed: {e}")),
        }
    }
    items.sort_by_key(|(pos, _, _)| *pos);

    let indicators: Vec<Value> = items
        .into_iter()
        .map(|(_, ind, series)| {
            json!({
                "theme": ind.theme,
                "code": ind.code,
                "label": ind.label,
                "unit": ind.unit,
                "name": series.name,
                "data": series.data,
            })
        })
        .collect();

    Json(json!({ "country": "Malawi", "country_code": "MWI", "indicators": indicators }))
        .into_response()
}

#[derive(Deserialize)]
struct ExportQuery {
    indicators: Option<String>,
}

fn csv_response(filename: &str, bytes: Vec<u8>) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "text/csv; charset=utf-8".parse().unwrap());
    headers.insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"{filename}\"").parse().unwrap(),
    );
    (headers, bytes).into_response()
}

/// CSV download. `?indicators=CODE,CODE` picks series; no value exports all.
async fn export_csv(State(state): State<Arc<AppState>>, Query(q): Query<ExportQuery>) -> Response {
    let requested: Vec<String> = q
        .indicators
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let chosen: Vec<Indicator> = if requested.is_empty() {
        CATALOG.to_vec()
    } else {
        if let Some(bad) = requested.iter().find(|c| !CATALOG.iter().any(|i| i.code == *c)) {
            return error(StatusCode::BAD_REQUEST, &format!("Unknown indicator code: {bad}"));
        }
        CATALOG
            .iter()
            .copied()
            .filter(|i| requested.contains(&i.code.to_string()))
            .collect()
    };

    let mut wtr = csv::Writer::from_writer(Vec::new());
    if wtr
        .write_record(["theme", "indicator_code", "indicator_name", "year", "value"])
        .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file.");
    }
    for ind in &chosen {
        let series = match load_series(&state, ind.code).await {
            Ok(s) => s,
            Err(e) => return error(StatusCode::BAD_GATEWAY, &e),
        };
        for p in &series.data {
            if wtr
                .write_record([
                    ind.theme,
                    ind.code,
                    series.name.as_str(),
                    &p.year.to_string(),
                    &p.value.to_string(),
                ])
                .is_err()
            {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file.");
            }
        }
    }
    match wtr.into_inner() {
        Ok(bytes) => csv_response("malawi-world-bank-data.csv", bytes),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file."),
    }
}

fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

// ---------------------------------------------------------------------------
// District and ward project tracker
// ---------------------------------------------------------------------------

const CDF_PER_CONSTITUENCY_MWK: f64 = 5_000_000_000.0;
const CDF_TOTAL_MWK: f64 = 1_145_000_000_000.0;
const STATUSES: &[&str] = &["Planned", "Tendering", "In progress", "Completed", "Stalled"];

/// Councils and their number of constituencies. Source: Annex 5, 2026/27 Approved
/// Financial Statement. The CDF gives K5 billion to each of the 229 constituencies.
const COUNCILS: &[(&str, &str, &str, u32)] = &[
    // Cities
    ("Lilongwe City", "Central", "City", 12),
    ("Blantyre City", "Southern", "City", 10),
    ("Mzuzu City", "Northern", "City", 3),
    ("Zomba City", "Southern", "City", 2),
    // Municipal and town councils
    ("Kasungu Municipal", "Central", "Municipal/Town", 1),
    ("Luchenza Municipal", "Southern", "Municipal/Town", 1),
    ("Mangochi Municipal", "Southern", "Municipal/Town", 1),
    ("Karonga Town", "Northern", "Municipal/Town", 1),
    // Northern Region districts
    ("M'mbelwa (Mzimba)", "Northern", "District", 13),
    ("Nkhata Bay", "Northern", "District", 6),
    ("Chitipa", "Northern", "District", 5),
    ("Karonga", "Northern", "District", 5),
    ("Rumphi", "Northern", "District", 4),
    ("Likoma", "Northern", "District", 1),
    // Central Region districts
    ("Lilongwe", "Central", "District", 19),
    ("Dedza", "Central", "District", 10),
    ("Dowa", "Central", "District", 10),
    ("Kasungu", "Central", "District", 10),
    ("Ntcheu", "Central", "District", 8),
    ("Mchinji", "Central", "District", 7),
    ("Salima", "Central", "District", 6),
    ("Nkhotakota", "Central", "District", 5),
    ("Ntchisi", "Central", "District", 5),
    // Southern Region districts
    ("Mangochi", "Southern", "District", 12),
    ("Mulanje", "Southern", "District", 9),
    ("Zomba", "Southern", "District", 9),
    ("Machinga", "Southern", "District", 8),
    ("Thyolo", "Southern", "District", 8),
    ("Chikwawa", "Southern", "District", 7),
    ("Blantyre", "Southern", "District", 6),
    ("Balaka", "Southern", "District", 5),
    ("Chiradzulu", "Southern", "District", 5),
    ("Nsanje", "Southern", "District", 5),
    ("Phalombe", "Southern", "District", 5),
    ("Neno", "Southern", "District", 3),
    ("Mwanza", "Southern", "District", 2),
];

/// How one constituency's K5 billion is meant to be used in 2026/27.
const CDF_LINES: &[(&str, f64)] = &[
    ("Buildings and repairs (community projects)", 3.6e9),
    ("District-wide projects", 0.5e9),
    ("Project management", 0.25e9),
    ("Disaster repairs", 0.25e9),
    ("School bursaries", 0.15e9),
    ("Women empowerment", 0.1e9),
    ("Youth empowerment", 0.1e9),
    ("Sports and creative arts", 0.05e9),
];

// District population, loaded from HDX (COD-PS).
const HDX_PACKAGE: &str = "https://data.humdata.org/api/3/action/package_show?id=cod-ps-mwi";

/// Lowercase letters and digits only, so "Nkhatabay" matches "Nkhata Bay".
fn name_key(name: &str) -> String {
    let key: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    match key.as_str() {
        "mzimba" | "mmbelwa" => "mmbelwamzimba".to_string(),
        _ => key,
    }
}

async fn get_ok(client: &reqwest::Client, url: &str) -> Result<reqwest::Response, String> {
    client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Request to {url} failed: {e}"))
}

async fn fetch_population(client: &reqwest::Client) -> Result<HashMap<String, u64>, String> {
    // Ask HDX where the current district (admin 2) CSV is.
    let package: Value = get_ok(client, HDX_PACKAGE)
        .await?
        .json()
        .await
        .map_err(|e| format!("HDX returned bad JSON: {e}"))?;
    let url = package
        .pointer("/result/resources")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|r| r["url"].as_str())
        .find(|u| u.to_lowercase().contains("adm2") && u.to_lowercase().ends_with(".csv"))
        .ok_or("HDX lists no district population CSV")?;
    let text = get_ok(client, url)
        .await?
        .text()
        .await
        .map_err(|e| format!("HDX CSV could not be read: {e}"))?;
    parse_population(&text)
}

fn parse_population(text: &str) -> Result<HashMap<String, u64>, String> {
    let mut reader = csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    let find = |names: &[&str]| names.iter().find_map(|n| headers.iter().position(|h| h == n));
    let (Some(name), Some(total)) = (
        // The HDX file labels its district names "adm2_fr".
        find(&["adm2_fr", "adm2_en", "adm2_name", "admin2name_en"]),
        find(&["t_tl", "total"]),
    ) else {
        return Err(format!("Unexpected HDX columns: {headers:?}"));
    };

    let mut out = HashMap::new();
    for row in reader.records() {
        let row = row.map_err(|e| e.to_string())?;
        let digits = row.get(total).unwrap_or_default().replace(',', "");
        if let Ok(pop) = digits.trim().parse::<u64>() {
            out.insert(name_key(row.get(name).unwrap_or_default()), pop);
        }
    }
    if out.is_empty() {
        return Err("HDX CSV had no population rows".into());
    }
    Ok(out)
}

#[derive(Clone, Serialize, Deserialize)]
struct Project {
    id: u64,
    name: String,
    district: String,
    ward: String,
    constituency: String,
    sector: String,
    status: String,
    budget_mwk: f64,
    progress: u8,
    contractor: String,
    funding_source: String,
    source: String,
    notes: String,
    updated_at: String,
}

#[derive(Deserialize)]
struct ProjectInput {
    name: String,
    district: String,
    ward: String,
    constituency: String,
    sector: String,
    status: String,
    #[serde(default)]
    budget_mwk: f64,
    #[serde(default)]
    progress: u8,
    #[serde(default)]
    contractor: String,
    #[serde(default)]
    funding_source: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    notes: String,
}

fn validate_project(input: ProjectInput) -> Result<ProjectInput, String> {
    let input = ProjectInput {
        name: input.name.trim().to_string(),
        district: input.district.trim().to_string(),
        ward: input.ward.trim().to_string(),
        constituency: input.constituency.trim().to_string(),
        sector: input.sector.trim().to_string(),
        status: input.status.trim().to_string(),
        contractor: input.contractor.trim().to_string(),
        funding_source: input.funding_source.trim().to_string(),
        source: input.source.trim().to_string(),
        notes: input.notes.trim().to_string(),
        ..input
    };
    if input.name.is_empty() || input.name.len() > 160 {
        return Err("Project name is required (160 characters at most).".into());
    }
    if !COUNCILS.iter().any(|c| c.0 == input.district) {
        return Err("Pick a district or city council from the list.".into());
    }
    if input.ward.is_empty() {
        return Err("Ward is required. Use the ward name from the MEC boundary map.".into());
    }
    if input.constituency.is_empty() {
        return Err("Constituency is required.".into());
    }
    if input.sector.is_empty() {
        return Err("Sector is required.".into());
    }
    if !STATUSES.contains(&input.status.as_str()) {
        return Err("Status must be Planned, Tendering, In progress, Completed or Stalled.".into());
    }
    if !input.budget_mwk.is_finite() || input.budget_mwk < 0.0 {
        return Err("Budget must be a number of 0 or more, in kwacha.".into());
    }
    if input.progress > 100 {
        return Err("Progress must be between 0 and 100.".into());
    }
    if input.source.is_empty() {
        return Err("Source is required: say where the information comes from.".into());
    }
    if input.notes.len() > 2000 || input.source.len() > 500 || input.contractor.len() > 160 {
        return Err("One field is too long.".into());
    }
    Ok(input)
}

/// Today as YYYY-MM-DD (UTC).
fn today_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 };
    format!("{y:04}-{m:02}-{d:02}")
}

async fn save_projects(state: &AppState, projects: &[Project]) -> Result<(), String> {
    if let Some(dir) = state.data_file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create the data folder: {e}"))?;
    }
    let body = serde_json::to_string_pretty(projects).map_err(|e| e.to_string())?;
    let tmp = state.data_file.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|e| format!("Could not write the project file: {e}"))?;
    std::fs::rename(&tmp, &state.data_file)
        .map_err(|e| format!("Could not replace the project file: {e}"))?;
    Ok(())
}

/// Reference data for the tracker: CDF rules and councils from Annex 5.
async fn reference(State(state): State<Arc<AppState>>) -> Json<Value> {
    let populations = cached(&state.population, "Population", fetch_population(&state.client))
        .await
        .unwrap_or_else(|e| {
            eprintln!("{e}");
            HashMap::new()
        });
    let councils: Vec<Value> = COUNCILS
        .iter()
        .map(|(name, region, kind, n)| {
            let population = populations.get(&name_key(name)).copied();
            let allocation = CDF_PER_CONSTITUENCY_MWK * *n as f64;
            json!({
                "name": name,
                "region": region,
                "kind": kind,
                "constituencies": n,
                "allocation_mwk": allocation,
                "population": population,
                "allocation_per_person_mwk": population
                    .map(|pop| allocation / pop as f64),
            })
        })
        .collect();
    let lines: Vec<Value> = CDF_LINES
        .iter()
        .map(|(label, amount)| {
            json!({
                "label": label,
                "amount_mwk": amount,
                "share_pct": amount / CDF_PER_CONSTITUENCY_MWK * 100.0,
            })
        })
        .collect();
    Json(json!({
        "cdf": {
            "per_constituency_mwk": CDF_PER_CONSTITUENCY_MWK,
            "total_mwk": CDF_TOTAL_MWK,
            "constituencies": 229,
            "wards": 509,
            "lines": lines,
            "source": "Annex 5, 2026/27 Approved Financial Statement (Ministry of Finance)",
            "source_url": "https://finance.gov.mw/documents/uploads/2026-06/Doc%203_%202026-27%20Approved%20Financial%20Statement.pdf",
        },
        "councils": councils,
    }))
}

async fn list_projects(State(state): State<Arc<AppState>>) -> Response {
    let projects = state.projects.lock().await.clone();
    Json(json!({ "projects": projects })).into_response()
}

/// Address to listen on. Local only unless HOST says otherwise.
fn host() -> std::net::IpAddr {
    std::env::var("HOST")
        .ok()
        .and_then(|h| h.parse().ok())
        .unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]))
}

/// Compare without stopping at the first different byte.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// With no token set, writes are allowed only on a local-only server.
fn may_write(token: Option<&str>, public: bool, sent: &str) -> bool {
    match token {
        Some(token) => same_secret(token, sent),
        None => !public,
    }
}

fn authorized(state: &AppState, headers: &HeaderMap) -> bool {
    let sent = headers
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    may_write(state.admin_token.as_deref(), state.public, sent)
}

const DENIED: &str = "Wrong or missing admin key.";

async fn create_project(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(input): Json<ProjectInput>,
) -> Response {
    if !authorized(&state, &headers) {
        return error(StatusCode::UNAUTHORIZED, DENIED);
    }
    let input = match validate_project(input) {
        Ok(i) => i,
        Err(e) => return error(StatusCode::BAD_REQUEST, &e),
    };
    let mut projects = state.projects.lock().await;
    let id = projects.iter().map(|p| p.id).max().unwrap_or(0) + 1;
    let project = Project {
        id,
        name: input.name,
        district: input.district,
        ward: input.ward,
        constituency: input.constituency,
        sector: input.sector,
        status: input.status,
        budget_mwk: input.budget_mwk,
        progress: input.progress,
        contractor: input.contractor,
        funding_source: input.funding_source,
        source: input.source,
        notes: input.notes,
        updated_at: today_iso(),
    };
    projects.push(project.clone());
    if let Err(e) = save_projects(&state, &projects).await {
        projects.pop();
        return error(StatusCode::INTERNAL_SERVER_ERROR, &e);
    }
    (StatusCode::CREATED, Json(json!(project))).into_response()
}

async fn update_project(
    State(state): State<Arc<AppState>>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    Json(input): Json<ProjectInput>,
) -> Response {
    if !authorized(&state, &headers) {
        return error(StatusCode::UNAUTHORIZED, DENIED);
    }
    let input = match validate_project(input) {
        Ok(i) => i,
        Err(e) => return error(StatusCode::BAD_REQUEST, &e),
    };
    let mut projects = state.projects.lock().await;
    let Some(pos) = projects.iter().position(|p| p.id == id) else {
        return error(StatusCode::NOT_FOUND, &format!("No project with id {id}"));
    };
    let old = projects[pos].clone();
    projects[pos] = Project {
        id,
        name: input.name,
        district: input.district,
        ward: input.ward,
        constituency: input.constituency,
        sector: input.sector,
        status: input.status,
        budget_mwk: input.budget_mwk,
        progress: input.progress,
        contractor: input.contractor,
        funding_source: input.funding_source,
        source: input.source,
        notes: input.notes,
        updated_at: today_iso(),
    };
    if let Err(e) = save_projects(&state, &projects).await {
        projects[pos] = old;
        return error(StatusCode::INTERNAL_SERVER_ERROR, &e);
    }
    let updated = projects[pos].clone();
    Json(json!(updated)).into_response()
}

async fn delete_project(
    State(state): State<Arc<AppState>>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&state, &headers) {
        return error(StatusCode::UNAUTHORIZED, DENIED);
    }
    let mut projects = state.projects.lock().await;
    let Some(pos) = projects.iter().position(|p| p.id == id) else {
        return error(StatusCode::NOT_FOUND, &format!("No project with id {id}"));
    };
    let removed = projects.remove(pos);
    if let Err(e) = save_projects(&state, &projects).await {
        projects.insert(pos, removed);
        return error(StatusCode::INTERNAL_SERVER_ERROR, &e);
    }
    StatusCode::NO_CONTENT.into_response()
}

/// CSV download of all tracked projects.
async fn export_projects_csv(State(state): State<Arc<AppState>>) -> Response {
    let projects = state.projects.lock().await.clone();
    let mut wtr = csv::Writer::from_writer(Vec::new());
    if wtr
        .write_record([
            "district",
            "ward",
            "constituency",
            "project",
            "sector",
            "status",
            "budget_mwk",
            "progress_pct",
            "contractor",
            "funding_source",
            "source",
            "notes",
            "updated_at",
        ])
        .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file.");
    }
    for p in &projects {
        if wtr
            .write_record([
                p.district.as_str(),
                p.ward.as_str(),
                p.constituency.as_str(),
                p.name.as_str(),
                p.sector.as_str(),
                p.status.as_str(),
                &p.budget_mwk.to_string(),
                &p.progress.to_string(),
                p.contractor.as_str(),
                p.funding_source.as_str(),
                p.source.as_str(),
                p.notes.as_str(),
                p.updated_at.as_str(),
            ])
            .is_err()
        {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file.");
        }
    }
    match wtr.into_inner() {
        Ok(bytes) => csv_response("malawi-projects.csv", bytes),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file."),
    }
}

// ---------------------------------------------------------------------------
// CDF dashboard (cdf.local.gov.mw): public list of council CDF projects
// ---------------------------------------------------------------------------

const CDF_SITE: &str = "https://cdf.local.gov.mw";
const CDF_REGIONS: &[&str] = &["southern", "central", "northern"];

#[derive(Clone, Serialize)]
struct CdfProject {
    id: u64,
    name: String,
    description: String,
    district: String,
    site_district: String,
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
    /// Things in the published figures that are worth checking.
    flags: Vec<String>,
}

#[derive(Clone, Serialize)]
struct CdfSnapshot {
    projects: Vec<CdfProject>,
    count: usize,
    fetched_at: String,
    source: String,
    source_url: String,
}

fn cdf_status_label(status: &str) -> &'static str {
    match status {
        "draft_identified" | "reserved" => "Draft / Identified",
        "submitted_to_adc_cdc" => "Submitted (to ADC/CDC)",
        "under_review_appraisal" => "Under Review (Appraisal stage)",
        "approved_by_cdc_local_authority" => "Approved (by CDC / Local Authority)",
        "designed_and_costed" => "Designed & Costed",
        "procurement_stage" | "procurement_tendering" => "Procurement Stage",
        "contractor_awarded" | "mobilization" => "Contractor Awarded",
        "implementation_ongoing" | "under_construction" => "Implementation Ongoing",
        "commissioning" => "Commissioning",
        "completed_practical_completion" => "Completed (Practical Completion)",
        "under_defects_liability" => "Under Defects Liability",
        "closed_fully_completed" | "operational_in_use" => "Closed / Fully Completed",
        "delayed" => "Delayed",
        "stalled_suspended" => "Stalled / Suspended",
        "abandoned" => "Abandoned",
        "ministry_vetting_submitted" => "Submitted to Ministry DoP",
        "ministry_vetting_reverted" => "Ministry Vetting Reverted",
        "vetted_awaiting_prioritisation" => "Vetted Awaiting Prioritisation",
        "prioritised_in_aip" => "Prioritised in AIP",
        _ => "Unknown status",
    }
}

/// Map a CDF dashboard council name to the council names used by this app.
fn map_site_council(site: &str) -> String {
    let normalized = site.replace('\u{2019}', "'").replace('\u{2018}', "'");
    let name = normalized.trim();
    let mapped = match name {
        "Blantyre City Council" => "Blantyre City",
        "Lilongwe City Council" => "Lilongwe City",
        "Mzuzu City Council" => "Mzuzu City",
        "Zomba City Council" => "Zomba City",
        "Kasungu Town Council" => "Kasungu Municipal",
        "Karonga Town Council" => "Karonga Town",
        "Luchenza Municipality" => "Luchenza Municipal",
        "Mangochi Municipal Council" => "Mangochi Municipal",
        "Nkhatabay District Council" => "Nkhata Bay",
        "M'mbelwa District Council" => "M'mbelwa (Mzimba)",
        other => other.strip_suffix(" District Council").unwrap_or(other),
    };
    match COUNCILS.iter().find(|c| c.0 == mapped) {
        Some(_) => mapped.to_string(),
        None => name.to_string(),
    }
}

fn clean_text(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .trim()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn value_str(v: Option<&Value>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

fn value_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn date_part(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 10 { t[..10].to_string() } else { t.to_string() }
}

fn parse_cdf_project(p: &Value) -> Option<CdfProject> {
    let id = p.get("id")?.as_u64()?;
    let site_district = clean_text(&value_str(p.get("district_name")));
    let district = map_site_council(&site_district);
    let status = clean_text(&value_str(p.get("status")));
    let progress = value_f64(p.get("progress_percentage")).round().clamp(0.0, 100.0) as u8;
    let mut project = CdfProject {
        id,
        name: clean_text(&value_str(p.get("name"))),
        description: clean_text(&value_str(p.get("description"))),
        district,
        site_district,
        region: clean_text(&value_str(p.get("region_name"))),
        constituency: clean_text(&value_str(p.get("constituency_name"))),
        location: clean_text(&value_str(p.get("location"))),
        coverage: clean_text(&value_str(p.get("coverage"))),
        sector: clean_text(&value_str(p.get("sector_name"))),
        category: clean_text(&value_str(p.get("category_name"))),
        status_label: cdf_status_label(&status).to_string(),
        status,
        budget_mwk: value_f64(p.get("budget")),
        spent_mwk: value_f64(p.get("spent")),
        progress,
        financial_year: clean_text(&value_str(p.get("financial_year"))),
        start_date: date_part(&value_str(p.get("start_date"))),
        end_date: date_part(&value_str(p.get("end_date"))),
        url: format!("{CDF_SITE}/projects"),
        flags: Vec::new(),
    };
    project.flags = project_flags(&project, &today_iso());
    Some(project)
}

fn project_flags(p: &CdfProject, today: &str) -> Vec<String> {
    let done = matches!(
        p.status.as_str(),
        "completed_practical_completion"
            | "closed_fully_completed"
            | "operational_in_use"
            | "under_defects_liability"
    );
    let mut flags = Vec::new();
    if p.budget_mwk <= 0.0 {
        flags.push("No budget recorded");
    }
    if p.budget_mwk > 0.0 && p.spent_mwk > p.budget_mwk {
        flags.push("Spent more than the budget");
    }
    if p.spent_mwk > 0.0 && p.progress == 0 {
        flags.push("Money spent but 0% progress");
    }
    // ISO dates sort correctly as text.
    if !done && p.end_date.len() == 10 && p.end_date.as_str() < today {
        flags.push("Past end date, not marked complete");
    }
    if !done && p.progress == 100 {
        flags.push("100% progress, not marked complete");
    }
    flags.into_iter().map(String::from).collect()
}

// Change history: compare each download with the one before it.

/// The figures we watch, as last seen.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Seen {
    status: String,
    progress: u8,
    budget_mwk: f64,
    spent_mwk: f64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Change {
    id: u64,
    date: String,
    field: String,
    from: String,
    to: String,
}

#[derive(Default, Serialize, Deserialize)]
struct History {
    seen: HashMap<u64, Seen>,
    changes: Vec<Change>,
}

fn record_changes(history: &mut History, projects: &[CdfProject], date: &str) {
    for p in projects {
        let now = Seen {
            status: p.status_label.clone(),
            progress: p.progress,
            budget_mwk: p.budget_mwk,
            spent_mwk: p.spent_mwk,
        };
        // A project seen for the first time has no change to report.
        let Some(old) = history.seen.insert(p.id, now.clone()) else {
            continue;
        };
        let pairs = [
            ("Status", old.status.clone(), now.status.clone()),
            ("Progress", format!("{}%", old.progress), format!("{}%", now.progress)),
            ("Budget (MWK)", format!("{:.0}", old.budget_mwk), format!("{:.0}", now.budget_mwk)),
            ("Spent (MWK)", format!("{:.0}", old.spent_mwk), format!("{:.0}", now.spent_mwk)),
        ];
        for (field, from, to) in pairs {
            if from != to {
                history.changes.push(Change {
                    id: p.id,
                    date: date.to_string(),
                    field: field.to_string(),
                    from,
                    to,
                });
            }
        }
    }
}

fn history_file(state: &AppState) -> PathBuf {
    state.data_file.with_file_name("cdf_history.json")
}

/// A missing file means no history yet. A damaged file is an error, so it is not overwritten.
fn read_history(state: &AppState) -> Result<History, String> {
    match std::fs::read_to_string(history_file(state)) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("History file is damaged: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(History::default()),
        Err(e) => Err(format!("Could not read the history file: {e}")),
    }
}

fn update_history(state: &AppState, projects: &[CdfProject], date: &str) -> Result<(), String> {
    let mut history = read_history(state)?;
    record_changes(&mut history, projects, date);
    let path = history_file(state);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string(&history).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// One project with its recorded changes, newest first.
async fn cdf_project(State(state): State<Arc<AppState>>, Path(id): Path<u64>) -> Response {
    let snapshot = match load_cdf(&state).await {
        Ok(s) => s,
        Err(e) => return error(StatusCode::BAD_GATEWAY, &e),
    };
    let Some(project) = snapshot.projects.into_iter().find(|p| p.id == id) else {
        return error(StatusCode::NOT_FOUND, "That project is not on the CDF dashboard list.");
    };
    let mut changes = match read_history(&state) {
        Ok(h) => h.changes,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    changes.retain(|c| c.id == id);
    changes.reverse();
    Json(json!({ "project": project, "changes": changes, "fetched_at": snapshot.fetched_at }))
        .into_response()
}

async fn fetch_cdf_page(
    client: &reqwest::Client,
    region: &str,
    page: u32,
) -> Result<Value, String> {
    let url = format!(
        "{CDF_SITE}/region/{region}/projects/data?per_page=50&page={page}"
    );
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .header("X-Requested-With", "XMLHttpRequest")
        .send()
        .await
        .map_err(|e| format!("CDF dashboard request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("CDF dashboard returned HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("CDF dashboard returned bad JSON: {e}"))
}

async fn load_cdf(state: &AppState) -> Result<CdfSnapshot, String> {
    cached(&state.cdf, "CDF", fetch_cdf(state)).await
}

/// Fetch every project from the public CDF dashboard.
async fn fetch_cdf(state: &AppState) -> Result<CdfSnapshot, String> {
    // Page 1 of each region, in parallel. It gives the number of pages.
    let mut set = tokio::task::JoinSet::new();
    for region in CDF_REGIONS {
        let client = state.client.clone();
        let region = region.to_string();
        set.spawn(async move {
            let body = fetch_cdf_page(&client, &region, 1).await?;
            Ok::<_, String>((region, body))
        });
    }
    let mut pages: Vec<Value> = Vec::new();
    let mut more: Vec<(String, u32)> = Vec::new();
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok((region, body))) => {
                let last = body
                    .pointer("/pagination/last_page")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1)
                    .min(40) as u32;
                for page in 2..=last {
                    more.push((region.clone(), page));
                }
                pages.push(body);
            }
            Ok(Err(e)) => return Err(e),
            Err(e) => return Err(format!("CDF fetch task failed: {e}")),
        }
    }

    // Remaining pages, in parallel.
    let mut set = tokio::task::JoinSet::new();
    for (region, page) in more {
        let client = state.client.clone();
        set.spawn(async move { fetch_cdf_page(&client, &region, page).await });
    }
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(body)) => pages.push(body),
            Ok(Err(e)) => return Err(e),
            Err(e) => return Err(format!("CDF fetch task failed: {e}")),
        }
    }

    let mut seen = std::collections::HashSet::new();
    let mut projects = Vec::new();
    for body in &pages {
        if let Some(rows) = body.get("projects").and_then(|r| r.as_array()) {
            for row in rows {
                if let Some(p) = parse_cdf_project(row) {
                    if seen.insert(p.id) {
                        projects.push(p);
                    }
                }
            }
        }
    }
    if projects.is_empty() {
        return Err("CDF dashboard returned no projects.".into());
    }
    projects.sort_by(|a, b| {
        a.region
            .cmp(&b.region)
            .then_with(|| a.district.cmp(&b.district))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let snapshot = CdfSnapshot {
        count: projects.len(),
        projects,
        fetched_at: today_iso(),
        source: "CDF dashboard, Ministry of Local Government and Rural Development".to_string(),
        source_url: format!("{CDF_SITE}/projects"),
    };
    if let Err(e) = update_history(state, &snapshot.projects, &snapshot.fetched_at) {
        eprintln!("CDF history not saved: {e}");
    }
    Ok(snapshot)
}

async fn cdf_projects(State(state): State<Arc<AppState>>) -> Response {
    match load_cdf(&state).await {
        Ok(snapshot) => Json(json!(snapshot)).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, &e),
    }
}

/// CSV download of the projects listed on the CDF dashboard.
async fn cdf_projects_csv(State(state): State<Arc<AppState>>) -> Response {
    let snapshot = match load_cdf(&state).await {
        Ok(s) => s,
        Err(e) => return error(StatusCode::BAD_GATEWAY, &e),
    };
    let mut wtr = csv::Writer::from_writer(Vec::new());
    if wtr
        .write_record([
            "region",
            "district",
            "constituency",
            "location",
            "project",
            "coverage",
            "sector",
            "category",
            "status",
            "status_label",
            "budget_mwk",
            "spent_mwk",
            "progress_pct",
            "financial_year",
            "start_date",
            "end_date",
            "source_url",
        ])
        .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file.");
    }
    for p in &snapshot.projects {
        if wtr
            .write_record([
                p.region.as_str(),
                p.district.as_str(),
                p.constituency.as_str(),
                p.location.as_str(),
                p.name.as_str(),
                p.coverage.as_str(),
                p.sector.as_str(),
                p.category.as_str(),
                p.status.as_str(),
                p.status_label.as_str(),
                &p.budget_mwk.to_string(),
                &p.spent_mwk.to_string(),
                &p.progress.to_string(),
                p.financial_year.as_str(),
                p.start_date.as_str(),
                p.end_date.as_str(),
                p.url.as_str(),
            ])
            .is_err()
        {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file.");
        }
    }
    match wtr.into_inner() {
        Ok(bytes) => csv_response("malawi-cdf-dashboard-projects.csv", bytes),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "Could not build the CSV file."),
    }
}

// ---------------------------------------------------------------------------
// PPDA procurement notices: tenders, award notices and intentions to award
// ---------------------------------------------------------------------------

const PPDA_SITE: &str = "https://ppda.mw";

#[derive(Clone, Serialize)]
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

#[derive(Clone, Serialize)]
struct PpdaSnapshot {
    notices: Vec<Notice>,
    fetched_at: String,
    source: String,
    source_url: String,
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        if end > 12 {
            out.push('&');
            rest = &rest[1..];
            continue;
        }
        let entity = &rest[1..end];
        let replacement = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" | "#039" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('-'),
            "mdash" => Some('-'),
            "rsquo" => Some('\u{2019}'),
            "lsquo" => Some('\u{2018}'),
            "ldquo" => Some('\u{201c}'),
            "rdquo" => Some('\u{201d}'),
            "hellip" => Some('\u{2026}'),
            _ => None,
        };
        match replacement {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn clean_html(s: &str) -> String {
    decode_entities(&strip_tags(s))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Read every table row from the first tbody of a PPDA notices page.
/// Each cell is returned as (text, link).
fn parse_ppda_rows(html: &str) -> Vec<Vec<(String, String)>> {
    let mut rows = Vec::new();
    let Some(tbody_pos) = html.find("<tbody>") else {
        return rows;
    };
    let rest = &html[tbody_pos + 7..];
    let end = rest.find("</tbody>").unwrap_or(rest.len());
    let body = &rest[..end];
    let mut cursor = body;
    while let Some(tr_pos) = cursor.find("<tr") {
        let after = &cursor[tr_pos..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let row_rest = &after[gt + 1..];
        let Some(tr_end) = row_rest.find("</tr>") else {
            break;
        };
        let row = &row_rest[..tr_end];
        cursor = &row_rest[tr_end + 5..];
        let mut cells = Vec::new();
        let mut cc = row;
        while let Some(td_pos) = cc.find("<td") {
            let c_after = &cc[td_pos..];
            let Some(c_gt) = c_after.find('>') else {
                break;
            };
            let c_rest = &c_after[c_gt + 1..];
            let Some(c_end) = c_rest.find("</td>") else {
                break;
            };
            let cell = &c_rest[..c_end];
            cc = &c_rest[c_end + 5..];
            let text = clean_html(cell);
            let href = cell
                .find("href=\"")
                .and_then(|i| {
                    let h = &cell[i + 6..];
                    h.find('"').map(|j| decode_entities(&h[..j]).trim().to_string())
                })
                .unwrap_or_default();
            cells.push((text, href));
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    rows
}

/// Map a PPDA institution name to a council name used by this app.
/// Returns an empty string when the institution is not a local council.
fn map_ppda_institution(institution: &str) -> String {
    let inst = institution.trim();
    let looks_council =
        inst.contains("Council") || inst.contains("Municipality") || inst.contains("Municipal");
    if !looks_council {
        return String::new();
    }
    let normalized = match inst {
        "Luchenza Town Council" => "Luchenza Municipality",
        "Kasungu Municipal Council" => "Kasungu Town Council",
        "Mangochi Town Council" => "Mangochi Municipal Council",
        "Karonga Municipal Council" => "Karonga Town Council",
        other => other,
    };
    let mapped = map_site_council(normalized);
    if COUNCILS.iter().any(|c| c.0 == mapped) {
        mapped
    } else {
        String::new()
    }
}

fn parse_ppda_notice(kind: &str, cells: &[(String, String)]) -> Option<Notice> {
    let cell = |i: usize| cells.get(i).map(|(t, _)| t.clone()).unwrap_or_default();
    let url = cells
        .iter()
        .rev()
        .find(|(_, h)| !h.is_empty())
        .map(|(_, h)| h.clone())
        .unwrap_or_default();
    let (title, institution, reference, publish_date, closing_date, financial_year) = match kind {
        "tender" => (cell(0), cell(1), cell(2), cell(3), cell(4), String::new()),
        "award" => (cell(0), cell(1), cell(2), cell(3), String::new(), String::new()),
        _ => (cell(0), cell(1), cell(2), cell(4), String::new(), cell(3)),
    };
    if title.is_empty() {
        return None;
    }
    let district = map_ppda_institution(&institution);
    let kind_label = match kind {
        "tender" => "Tender",
        "award" => "Award notice",
        _ => "Intention to award",
    };
    Some(Notice {
        kind: kind.to_string(),
        kind_label: kind_label.to_string(),
        title,
        institution,
        reference,
        publish_date,
        closing_date,
        financial_year,
        url,
        council: !district.is_empty(),
        district,
    })
}

async fn fetch_ppda_table(
    client: &reqwest::Client,
    path: &str,
    kind: &'static str,
) -> Result<Vec<Notice>, String> {
    let url = format!("{PPDA_SITE}/{path}");
    let resp = client
        .get(&url)
        .header("Accept", "text/html")
        .send()
        .await
        .map_err(|e| format!("PPDA request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("PPDA returned HTTP {}", resp.status()));
    }
    let html = resp
        .text()
        .await
        .map_err(|e| format!("PPDA returned bad text: {e}"))?;
    let rows = parse_ppda_rows(&html);
    let notices: Vec<Notice> = rows
        .iter()
        .filter_map(|cells| parse_ppda_notice(kind, cells))
        .collect();
    if notices.is_empty() {
        return Err(format!("No notices found on PPDA page /{path}"));
    }
    Ok(notices)
}

async fn load_ppda(state: &AppState) -> Result<PpdaSnapshot, String> {
    cached(&state.ppda, "PPDA", fetch_ppda(state)).await
}

/// Fetch the PPDA notice tables.
async fn fetch_ppda(state: &AppState) -> Result<PpdaSnapshot, String> {
    let mut set = tokio::task::JoinSet::new();
    for (path, kind) in [
        ("tenders", "tender"),
        ("award-notices", "award"),
        ("intentions-to-award", "intention"),
    ] {
        let client = state.client.clone();
        set.spawn(async move { fetch_ppda_table(&client, path, kind).await });
    }
    let mut notices = Vec::new();
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(mut list)) => notices.append(&mut list),
            Ok(Err(e)) => return Err(e),
            Err(e) => return Err(format!("PPDA fetch task failed: {e}")),
        }
    }
    notices.sort_by(|a, b| b.publish_date.cmp(&a.publish_date));
    let snapshot = PpdaSnapshot {
        notices,
        fetched_at: today_iso(),
        source: "Public Procurement and Disposal of Assets Authority (PPDA)".to_string(),
        source_url: format!("{PPDA_SITE}/tenders"),
    };
    Ok(snapshot)
}

async fn ppda_notices(State(state): State<Arc<AppState>>) -> Response {
    match load_ppda(&state).await {
        Ok(snapshot) => Json(json!(snapshot)).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, &e),
    }
}

// ---------------------------------------------------------------------------
// Sources directory
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Serialize)]
struct SourceInfo {
    category: &'static str,
    name: &'static str,
    url: &'static str,
    description: &'static str,
    status: &'static str,
    status_label: &'static str,
}

const SOURCES: &[SourceInfo] = &[
    // Projects and money
    SourceInfo { category: "Projects and money", name: "CDF dashboard", url: "https://cdf.local.gov.mw/projects", description: "Published CDF projects by council and constituency: title, budget, amount spent, progress and status. The app loads the list live in the Projects tracker.", status: "live", status_label: "Live in this app" },
    SourceInfo { category: "Projects and money", name: "Ministry of Finance", url: "https://finance.gov.mw/", description: "National budget and the 2026/27 Approved Financial Statement. Annex 5 gives CDF allocations for each of the 36 councils. These figures are built into this app.", status: "included", status_label: "Figures included" },
    SourceInfo { category: "Projects and money", name: "PPDA", url: "https://ppda.mw/", description: "Public procurement notices, award notices and intentions to award from all public institutions, including council CDF tenders. The app loads the three notice lists live in the Projects tracker.", status: "live", status_label: "Live in this app" },
    SourceInfo { category: "Projects and money", name: "National Planning Commission", url: "https://npc.mw/", description: "Malawi 2063 (MW2063) vision, pillars, flagship projects and implementation plans.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Projects and money", name: "Reserve Bank of Malawi", url: "https://www.rbm.mw/", description: "Inflation, exchange rates, interest rates, monetary policy statements and financial statistics.", status: "link", status_label: "Reference link" },
    // Local government
    SourceInfo { category: "Local government", name: "Ministry of Local Government", url: "https://localgovt.gov.mw/", description: "CDF guidelines, council oversight and local government policy. The ministry runs the CDF dashboard.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Local government", name: "NLGFC", url: "https://www.nlgfc.gov.mw/nlgfc-website/", description: "National Local Government Finance Committee: CDF transfers and disbursements, financial reports, audit reports and project documents.", status: "link", status_label: "Reference link" },
    // Statistics, maps and elections
    SourceInfo { category: "Statistics, maps and elections", name: "National Statistical Office", url: "https://nsomalawi.mw/", description: "2018 census reports by district and Traditional Authority, household surveys and statistical releases. Ask NSO for ward-level tables.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Statistics, maps and elections", name: "HDX population data", url: "https://data.humdata.org/dataset/cod-ps-mwi", description: "2023 district and city population projections from the HDX Common Operational Dataset, based on the NSO 2018 census. The Districts tab uses these figures with CDF allocations.", status: "live", status_label: "Live in this app" },
    SourceInfo { category: "Statistics, maps and elections", name: "MASDAP", url: "https://www.masdap.mw/", description: "Malawi Spatial Data Platform: maps and spatial data such as boundaries, facilities, roads and hazards.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Statistics, maps and elections", name: "Malawi Electoral Commission", url: "https://mec.org.mw/", description: "Ward and constituency boundaries, councillors, MPs and election results. The app uses the 2025 boundary counts: 229 constituencies and 509 wards.", status: "included", status_label: "Figures included" },
    // Sectors and general
    SourceInfo { category: "Sectors and general", name: "Malawi Government portal", url: "https://malawi.gov.mw/", description: "Entry point to ministries, departments and agencies, and official news and documents.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Sectors and general", name: "Ministry of Health", url: "https://health.gov.mw/", description: "Health policy, service data and reports that help check health projects.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Sectors and general", name: "Ministry of Education", url: "https://education.gov.mw/", description: "Education policy, school data and reports that help check education projects.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Sectors and general", name: "Roads Authority", url: "https://ra.org.mw/", description: "Road network information, road projects and maintenance plans.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Sectors and general", name: "Parliament of Malawi", url: "https://parliament.gov.mw/", description: "MPs by constituency, bills, committee reports and questions. Use it to check who represents a constituency.", status: "link", status_label: "Reference link" },
    SourceInfo { category: "Sectors and general", name: "World Bank Open Data", url: "https://data.worldbank.org/country/malawi", description: "National time series for Malawi: GDP, poverty, health, education and infrastructure. The National indicators tab uses these data.", status: "live", status_label: "Live in this app" },
];

/// Simplified district and city boundaries (HDX COD-AB, 2023), embedded so the map works without extra downloads.
const MAP_GEOJSON: &str = include_str!("../assets/malawi_districts.geojson");

async fn map_districts() -> Response {
    ([("content-type", "application/json")], MAP_GEOJSON).into_response()
}

async fn sources() -> Json<Value> {
    Json(json!({
        "sources": SOURCES,
        "note": "Figures included: the app holds a copy of this data. Live in this app: the app loads this data from the source. Reference link: open the site to check details."
    }))
}

#[tokio::main]
async fn main() {
    let state = Arc::new(AppState::new());
    {
        // Warm the CDF dashboard cache so the first page view is fast.
        let warm = state.clone();
        tokio::spawn(async move {
            // Also runs on a timer, so history builds up without visitors.
            let mut timer = tokio::time::interval(TTL + Duration::from_secs(60));
            loop {
                timer.tick().await;
                if let Err(e) = load_cdf(&warm).await {
                    eprintln!("CDF dashboard refresh failed: {e}");
                }
            }
        });
        let warm = state.clone();
        tokio::spawn(async move {
            if let Err(e) = load_ppda(&warm).await {
                eprintln!("PPDA warm-up failed: {e}");
            }
        });
    }
    let dist = concat!(env!("CARGO_MANIFEST_DIR"), "/frontend/dist");

    let app = Router::new()
        .route("/api/overview", get(overview))
        .route("/api/export.csv", get(export_csv))
        .route("/api/reference", get(reference))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects.csv", get(export_projects_csv))
        .route("/api/projects/{id}", put(update_project).delete(delete_project))
        .route("/api/cdf/projects", get(cdf_projects))
        .route("/api/cdf/projects/{id}", get(cdf_project))
        .route("/api/cdf/projects.csv", get(cdf_projects_csv))
        .route("/api/ppda/notices", get(ppda_notices))
        .route("/api/sources", get(sources))
        .route("/api/map/districts", get(map_districts))
        .fallback_service(ServeDir::new(dist))
        .with_state(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .filter(|p: &u16| *p != 0)
        .unwrap_or(8080);
    let addr = std::net::SocketAddr::new(host(), port);
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind port");
    println!("Chitukuko: http://{addr}");
    axum::serve(listener, app).await.expect("server");
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_population() {
        let m = super::parse_population("ADM2_EN,T_TL\nMzimba,10\nNkhatabay,\"1,200\"\n").unwrap();
        assert_eq!(m[&super::name_key("M'mbelwa (Mzimba)")], 10);
        assert_eq!(m[&super::name_key("Nkhata Bay")], 1200);
    }

    #[test]
    fn write_access() {
        assert!(super::may_write(None, false, ""));
        assert!(!super::may_write(None, true, ""));
        assert!(super::may_write(Some("k3y"), true, "k3y"));
        assert!(!super::may_write(Some("k3y"), false, "nope"));
    }

    #[test]
    fn flags_and_history() {
        let row = serde_json::json!({
            "id": 1, "status": "implementation_ongoing", "budget": 100, "spent": 10,
            "progress_percentage": 0, "end_date": "2020-01-01"
        });
        let mut p = super::parse_cdf_project(&row).unwrap();
        assert_eq!(p.flags.len(), 2);

        let mut h = super::History::default();
        super::record_changes(&mut h, &[p.clone()], "2026-01-01");
        assert!(h.changes.is_empty());
        p.progress = 40;
        super::record_changes(&mut h, &[p], "2026-02-01");
        assert_eq!(h.changes.len(), 1);
        assert_eq!(h.changes[0].to, "40%");
    }

    #[test]
    fn parses_hdx_headers() {
        let csv = "year,iso3,adm0_fr,adm0_pcode,adm1_fr,adm1_pcode,adm2_fr,adm2_pcode,f_tl,m_tl,t_tl\n\
                   2023,MWI,Malawi,MW,Central,MW2,Dedza,MW201,2,1,3\n";
        let m = super::parse_population(csv).unwrap();
        assert_eq!(m[&super::name_key("Dedza")], 3);
    }
}
