use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};

const STATUSES: &[&str] = &[
    "Planned",
    "Tendering",
    "In progress",
    "Completed",
    "Stalled",
];
const SECTORS: &[&str] = &[
    "Education",
    "Health",
    "Water",
    "Roads",
    "Electricity",
    "Agriculture",
    "Markets",
    "Sports and creative arts",
    "Bursaries",
    "Women empowerment",
    "Youth empowerment",
    "Disaster repairs",
    "Project management",
    "Other",
];
const FUNDING: &[&str] = &[
    "CDF community projects",
    "CDF district-wide projects",
    "CDF disaster repairs",
    "CDF school bursaries",
    "CDF women empowerment",
    "CDF youth empowerment",
    "CDF sports and creative arts",
    "CDF project management",
    "Other (not CDF)",
];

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

#[derive(Clone, Debug, Deserialize, PartialEq)]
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

#[derive(Clone, Debug, Serialize)]
struct ProjectInput {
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
}

#[derive(Clone, PartialEq)]
struct FormState {
    id: Option<u64>,
    name: String,
    district: String,
    ward: String,
    constituency: String,
    sector: String,
    status: String,
    budget: String,
    progress: String,
    contractor: String,
    funding_source: String,
    source: String,
    notes: String,
}

/// Cut to at most `max` bytes without splitting a character.
/// The server checks field lengths in bytes.
fn truncate_bytes(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

impl FormState {
    fn empty(district: String) -> Self {
        Self {
            id: None,
            name: String::new(),
            district,
            ward: String::new(),
            constituency: String::new(),
            sector: "Other".to_string(),
            status: "Planned".to_string(),
            budget: String::new(),
            progress: "0".to_string(),
            contractor: String::new(),
            funding_source: "CDF community projects".to_string(),
            source: String::new(),
            notes: String::new(),
        }
    }

    fn from_project(p: &Project) -> Self {
        Self {
            id: Some(p.id),
            name: p.name.clone(),
            district: p.district.clone(),
            ward: p.ward.clone(),
            constituency: p.constituency.clone(),
            sector: if SECTORS.contains(&p.sector.as_str()) {
                p.sector.clone()
            } else {
                "Other".to_string()
            },
            status: p.status.clone(),
            budget: format!("{:.0}", p.budget_mwk),
            progress: p.progress.to_string(),
            contractor: p.contractor.clone(),
            funding_source: if FUNDING.contains(&p.funding_source.as_str()) {
                p.funding_source.clone()
            } else {
                "Other (not CDF)".to_string()
            },
            source: p.source.clone(),
            notes: p.notes.clone(),
        }
    }

    /// Start a tracker entry from a project on the CDF dashboard.
    fn from_cdf(p: &CdfProject) -> Self {
        let name = truncate_bytes(&p.name, 160);
        let mut notes = String::new();
        if !p.description.is_empty() {
            notes.push_str(&p.description.chars().take(400).collect::<String>());
            if p.description.chars().count() > 400 {
                notes.push_str("...");
            }
        }
        if !p.location.is_empty() {
            if !notes.is_empty() {
                notes.push(' ');
            }
            notes.push_str(&format!("Location: {}.", p.location));
        }
        Self {
            id: None,
            name,
            district: p.district.clone(),
            // The dashboard gives a location, not a ward. It goes in the notes.
            ward: String::new(),
            constituency: if p.constituency.is_empty() {
                "District-wide".to_string()
            } else {
                p.constituency.clone()
            },
            sector: tracker_sector_from_site(&p.sector),
            status: tracker_status_from_site(&p.status).to_string(),
            budget: format!("{:.0}", p.budget_mwk),
            progress: p.progress.min(100).to_string(),
            contractor: String::new(),
            funding_source: if p.coverage == "district" {
                "CDF district-wide projects".to_string()
            } else {
                "CDF community projects".to_string()
            },
            source: format!("CDF dashboard project #{} ({})", p.id, p.url),
            notes,
        }
    }

    /// Start a tracker entry from a PPDA procurement notice.
    fn from_notice(n: &Notice) -> Self {
        let name = truncate_bytes(&n.title, 160);
        let mut notes = format!("{} - {}.", n.kind_label, n.institution);
        if !n.closing_date.is_empty() {
            notes.push_str(&format!(" Closing date: {}.", n.closing_date));
        }
        if !n.financial_year.is_empty() {
            notes.push_str(&format!(" Financial year: {}.", n.financial_year));
        }
        let reference = if n.reference.is_empty() {
            "no reference".to_string()
        } else {
            n.reference.clone()
        };
        let source = if n.url.is_empty() {
            format!(
                "PPDA {} {} (https://ppda.mw/tenders)",
                n.kind_label.to_lowercase(),
                reference
            )
        } else {
            format!(
                "PPDA {} {} ({})",
                n.kind_label.to_lowercase(),
                reference,
                n.url
            )
        };
        let upper = n.reference.to_uppercase();
        Self {
            id: None,
            name,
            district: n.district.clone(),
            ward: String::new(),
            constituency: String::new(),
            sector: "Other".to_string(),
            status: match n.kind.as_str() {
                "award" => "In progress",
                _ => "Tendering",
            }
            .to_string(),
            budget: "0".to_string(),
            progress: "0".to_string(),
            contractor: String::new(),
            funding_source: if upper.contains("CDF") {
                "CDF community projects".to_string()
            } else {
                "Other (not CDF)".to_string()
            },
            source,
            notes,
        }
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

fn tracker_status_from_site(status: &str) -> &'static str {
    match status {
        "procurement_stage" | "procurement_tendering" => "Tendering",
        "contractor_awarded" | "mobilization" | "implementation_ongoing" | "under_construction"
        | "commissioning" | "delayed" => "In progress",
        "completed_practical_completion" | "closed_fully_completed" | "operational_in_use"
        | "under_defects_liability" => "Completed",
        "stalled_suspended" | "abandoned" => "Stalled",
        _ => "Planned",
    }
}

fn tracker_sector_from_site(sector: &str) -> String {
    let mapped = match sector {
        "Education" => "Education",
        "Health" | "Nutrition" => "Health",
        "Water and Sanitation" => "Water",
        "Transport" => "Roads",
        "Energy" => "Electricity",
        "Agriculture" | "Fisheries" | "Forestry" | "Irrigation" => "Agriculture",
        "Trade" => "Markets",
        "Youth and Sports" | "Culture" => "Sports and creative arts",
        "Gender" => "Women empowerment",
        "Disaster Management" => "Disaster repairs",
        _ => "Other",
    };
    mapped.to_string()
}

/// Read the CDF dashboard project number from a tracker entry's source text.
fn tracked_cdf_id(p: &Project) -> Option<u64> {
    let rest = p.source.split("CDF dashboard project #").nth(1)?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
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

fn status_class(status: &str) -> &'static str {
    match status {
        "Completed" => "badge-done",
        "In progress" => "badge-active",
        "Tendering" => "badge-tender",
        "Stalled" => "badge-stalled",
        _ => "badge-planned",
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

#[derive(Deserialize)]
struct ProjectsWrap {
    projects: Vec<Project>,
}

async fn fetch_projects() -> Result<Vec<Project>, String> {
    let resp = Request::get("/api/projects")
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if !resp.ok() {
        return Err(server_error(resp).await);
    }
    resp.json::<ProjectsWrap>()
        .await
        .map(|w| w.projects)
        .map_err(|e| format!("Bad project data from the server: {e}"))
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

fn on_edit(
    form: WriteSignal<Option<FormState>>,
    set: fn(&mut FormState, String),
) -> impl FnMut(web_sys::Event) + Copy {
    move |ev| {
        let value = event_target_value(&ev);
        form.update(|f| {
            if let Some(s) = f {
                set(s, value);
            }
        });
    }
}

#[component]
pub fn ProjectsTracker() -> impl IntoView {
    let (projects, set_projects) = signal(Vec::<Project>::new());
    let (reference, set_reference) = signal(None::<Reference>);
    let (error, set_error) = signal(None::<String>);
    let (ref_error, set_ref_error) = signal(None::<String>);
    let (loading, set_loading) = signal(true);
    let (section, set_section) = signal(String::from("tracker"));
    let (district, set_district) = signal(String::from("All"));
    let (status, set_status) = signal(String::from("All"));
    let (sector, set_sector) = signal(String::from("All"));
    let (search, set_search) = signal(String::new());
    let (form, set_form) = signal(None::<FormState>);
    let (form_error, set_form_error) = signal(None::<String>);
    let (saving, set_saving) = signal(false);
    let (admin_key, set_admin_key) = signal(String::new());
    let (notice, set_notice) = signal(None::<String>);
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

    let reload = move || {
        spawn_local(async move {
            match fetch_projects().await {
                Ok(list) => {
                    set_projects.set(list);
                    set_error.set(None);
                }
                Err(e) => set_error.set(Some(e)),
            }
            set_loading.set(false);
        });
    };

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
    reload();

    let filtered = move || -> Vec<Project> {
        let f_district = district.get();
        let f_status = status.get();
        let f_sector = sector.get();
        let q = search.get().trim().to_lowercase();
        projects
            .get()
            .into_iter()
            .filter(|p| {
                (f_district == "All" || p.district == f_district)
                    && (f_status == "All" || p.status == f_status)
                    && (f_sector == "All" || p.sector == f_sector)
                    && (q.is_empty()
                        || p.name.to_lowercase().contains(&q)
                        || p.ward.to_lowercase().contains(&q)
                        || p.constituency.to_lowercase().contains(&q)
                        || p.contractor.to_lowercase().contains(&q)
                        || p.district.to_lowercase().contains(&q))
            })
            .collect()
    };

    let text = move |getter: fn(&FormState) -> String| {
        move || form.get().map(|s| getter(&s)).unwrap_or_default()
    };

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

    let track = move |p: CdfProject| {
        set_form.set(Some(FormState::from_cdf(&p)));
        set_form_error.set(None);
        set_notice.set(Some(
            "Copied into your tracker. Add the ward, then save.".to_string(),
        ));
        set_section.set(String::from("tracker"));
        request_animation_frame(move || {
            if let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(".form-panel").ok().flatten())
            {
                el.scroll_into_view();
            }
        });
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

    let track_notice = move |n: Notice| {
        set_form.set(Some(FormState::from_notice(&n)));
        set_form_error.set(None);
        set_notice.set(Some(
            "Copied into your tracker. Add the ward and constituency, then save.".to_string(),
        ));
        set_section.set(String::from("tracker"));
        request_animation_frame(move || {
            if let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(".form-panel").ok().flatten())
            {
                el.scroll_into_view();
            }
        });
    };

    let open_new = move |_| {
        let d = district.get_untracked();
        set_form.set(Some(FormState::empty(if d == "All" { String::new() } else { d })));
        set_form_error.set(None);
        set_notice.set(None);
        set_section.set(String::from("tracker"));
        request_animation_frame(move || {
            if let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(".form-panel").ok().flatten())
            {
                el.scroll_into_view();
            }
        });
    };

    let save = move |_| {
        let Some(f) = form.get() else { return };
        let budget_text = f.budget.trim().replace([',', ' '], "");
        let budget_text = if budget_text.is_empty() { "0" } else { budget_text.as_str() };
        let budget = match budget_text.parse::<f64>() {
            Ok(b) if b.is_finite() && b >= 0.0 => b,
            _ => {
                set_form_error.set(Some(
                    "Budget must be a number of 0 or more, in kwacha.".to_string(),
                ));
                return;
            }
        };
        let progress = match f.progress.trim().parse::<u32>() {
            Ok(p) if p <= 100 => p as u8,
            _ => {
                set_form_error.set(Some(
                    "Progress must be a whole number from 0 to 100.".to_string(),
                ));
                return;
            }
        };
        if f.name.trim().is_empty()
            || f.district.is_empty()
            || f.ward.trim().is_empty()
            || f.constituency.trim().is_empty()
            || f.source.trim().is_empty()
        {
            set_form_error.set(Some(
                "Fill in the project name, council, ward, constituency and source.".to_string(),
            ));
            return;
        }
        let input = ProjectInput {
            name: f.name.trim().to_string(),
            district: f.district.clone(),
            ward: f.ward.trim().to_string(),
            constituency: f.constituency.trim().to_string(),
            sector: f.sector.clone(),
            status: f.status.clone(),
            budget_mwk: budget,
            progress,
            contractor: f.contractor.trim().to_string(),
            funding_source: f.funding_source.clone(),
            source: f.source.trim().to_string(),
            notes: f.notes.trim().to_string(),
        };
        let editing = f.id;
        set_form_error.set(None);
        set_saving.set(true);
        let key = admin_key.get_untracked();
        spawn_local(async move {
            let sent = match editing {
                Some(id) => match Request::put(&format!("/api/projects/{id}"))
                    .header("x-admin-token", &key)
                    .json(&input) {
                    Ok(req) => req.send().await,
                    Err(e) => {
                        set_saving.set(false);
                        set_form_error.set(Some(format!("Could not build the request: {e}")));
                        return;
                    }
                },
                None => match Request::post("/api/projects")
                    .header("x-admin-token", &key)
                    .json(&input)
                {
                    Ok(req) => req.send().await,
                    Err(e) => {
                        set_saving.set(false);
                        set_form_error.set(Some(format!("Could not build the request: {e}")));
                        return;
                    }
                },
            };
            let resp = match sent {
                Ok(r) => r,
                Err(e) => {
                    set_saving.set(false);
                    set_form_error.set(Some(format!("Could not reach the server: {e}")));
                    return;
                }
            };
            set_saving.set(false);
            if resp.ok() {
                set_form.set(None);
                set_notice.set(Some(
                    if editing.is_some() {
                        "Project updated."
                    } else {
                        "Added to your tracker."
                    }
                    .to_string(),
                ));
                reload();
            } else {
                set_form_error.set(Some(server_error(resp).await));
            }
        });
    };

    let delete = move |id: u64| {
        let ok = web_sys::window()
            .and_then(|w| {
                w.confirm_with_message("Delete this project? This cannot be undone.")
                    .ok()
            })
            .unwrap_or(false);
        if !ok {
            return;
        }
        let key = admin_key.get_untracked();
        spawn_local(async move {
            match Request::delete(&format!("/api/projects/{id}"))
                .header("x-admin-token", &key)
                .send()
                .await
            {
                Ok(r) if r.ok() || r.status() == 404 => {
                    set_notice.set(Some("Project deleted.".to_string()));
                    reload();
                }
                Ok(r) => set_error.set(Some(server_error(r).await)),
                Err(e) => set_error.set(Some(format!("Could not reach the server: {e}"))),
            }
        });
    };

    view! {
        <section class="panel">
            <div class="page-hero">
                <img class="page-hero-img" src="/assets/photos/projects.jpg" alt="" />
                <div class="page-hero-body">
                    <span class="eyebrow">"Accountability"</span>
                    <h2>"Projects tracker"</h2>
                    <p>
                        "Track council and CDF projects, and follow tenders. Entries are saved on this server only: always give the source."
                    </p>
                </div>
                <div class="page-hero-tools">
                    <button class="btn" on:click=open_new>"Add to tracker"</button>
                    <a class="btn btn-quiet" href="/api/projects.csv" download>"Download CSV"</a>
                </div>
            </div>

            {move || error.get().map(|e| view! { <div class="error">{e}</div> })}
            {move || ref_error.get().map(|e| view! { <div class="error">{e}</div> })}
            {move || notice.get().map(|n| view! { <div class="notice">{n}</div> })}

            {move || {
                reference
                    .get()
                    .map(|r| {
                        let cdf = r.cdf.clone();
                        let selected = {
                            let c = cdf_district.get();
                            if c != "All" { c } else { district.get() }
                        };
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
                    {move || format!("My tracker ({})", projects.get().len())}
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
            <div class="filters">
                <label class="field">
                    <span>"Admin key (to save or delete)"</span>
                    <input
                        type="password"
                        autocomplete="off"
                        prop:value=move || admin_key.get()
                        on:input=move |ev| set_admin_key.set(event_target_value(&ev))
                    />
                </label>
            </div>
            <div class="status-wrap">
                {move || {
                    let list = filtered();
                    if list.is_empty() {
                        return ().into_any();
                    }
                    let total = list.len();
                    let count = |s: &str| list.iter().filter(|p| p.status == s).count();
                    let parts = [
                        ("Planned", "badge-planned", "#a7b0aa"),
                        ("Tendering", "badge-tender", "#d99a1e"),
                        ("In progress", "badge-active", "#3b82c4"),
                        ("Completed", "badge-done", "#14683f"),
                        ("Stalled", "badge-stalled", "#d21f3c"),
                    ];
                    let segs = parts
                        .iter()
                        .map(|(label, _, color)| {
                            let n = count(label);
                            let width = n as f64 / total as f64 * 100.0;
                            (n > 0).then(|| {
                                view! {
                                    <span
                                        class="status-seg"
                                        style=format!("width:{width:.1}%;background:{color}")
                                        title=format!("{}: {}", label, n)
                                    ></span>
                                }
                            })
                        })
                        .collect_view();
                    let keys = parts
                        .iter()
                        .map(|(label, cls, _)| {
                            let n = count(label);
                            view! {
                                <span class="status-key">
                                    <i class=format!("status-dot {cls}")></i>
                                    {format!("{} ({})", label, n)}
                                </span>
                            }
                        })
                        .collect_view();
                    view! {
                        <div class="status-card">
                            <div class="status-bar" role="img" aria-label="Projects by status">
                                {segs}
                            </div>
                            <div class="status-legend">{keys}</div>
                        </div>
                    }
                    .into_any()
                }}
            </div>

            <div class="stats">
                {move || {
                    let list = filtered();
                    let total: f64 = list.iter().map(|p| p.budget_mwk).sum();
                    let active = list
                        .iter()
                        .filter(|p| p.status == "In progress" || p.status == "Tendering")
                        .count();
                    let done = list.iter().filter(|p| p.status == "Completed").count();
                    let stalled = list.iter().filter(|p| p.status == "Stalled").count();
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
                            <span class="stat-num">{active}</span>
                            <span class="stat-label">"tendering or in progress"</span>
                        </div>
                        <div class="stat">
                            <span class="stat-num">{done}</span>
                            <span class="stat-label">"completed"</span>
                        </div>
                        <div class="stat">
                            <span class="stat-num">{stalled}</span>
                            <span class="stat-label">"stalled"</span>
                        </div>
                    }
                }}
            </div>

            <Show when=move || form.get().is_some()>
                <div class="form-panel">
                    <div class="panel-head">
                        <h3>
                            {move || match form.get().and_then(|f| f.id) {
                                Some(id) => format!("Edit project #{id}"),
                                None => "Add to tracker".to_string(),
                            }}
                        </h3>
                        <button
                            class="btn btn-quiet"
                            on:click=move |_| {
                                set_form.set(None);
                                set_form_error.set(None);
                            }
                        >
                            "Cancel"
                        </button>
                    </div>
                    {move || form_error.get().map(|e| view! { <div class="error">{e}</div> })}
                    <div class="form-grid">
                        <label class="field wide">
                            <span>"Project name"</span>
                            <input
                                type="text"
                                placeholder="e.g. Construction of a 1x3 classroom block"
                                prop:value=text(|s| s.name.clone())
                                on:input=on_edit(set_form, |s, v| s.name = v)
                            />
                        </label>
                        <label class="field">
                            <span>"District or city council"</span>
                            <select
                                prop:value=text(|s| s.district.clone())
                                on:change=on_edit(set_form, |s, v| s.district = v)
                            >
                                <option value="">"Select council"</option>
                                {move || {
                                    reference
                                        .get()
                                        .map(|r| {
                                            r.councils
                                                .into_iter()
                                                .map(|c| {
                                                    view! {
                                                        <option value=c.name.clone()>
                                                            {format!("{} ({})", c.name, c.region)}
                                                        </option>
                                                    }
                                                })
                                                .collect_view()
                                        })
                                }}
                            </select>
                        </label>
                        <label class="field">
                            <span>"Constituency"</span>
                            <input
                                type="text"
                                placeholder="Name or number from MEC"
                                prop:value=text(|s| s.constituency.clone())
                                on:input=on_edit(set_form, |s, v| s.constituency = v)
                            />
                        </label>
                        <label class="field">
                            <span>"Ward"</span>
                            <input
                                type="text"
                                placeholder="Ward name or code from MEC"
                                prop:value=text(|s| s.ward.clone())
                                on:input=on_edit(set_form, |s, v| s.ward = v)
                            />
                        </label>
                        <label class="field">
                            <span>"Status"</span>
                            <select
                                prop:value=text(|s| s.status.clone())
                                on:change=on_edit(set_form, |s, v| s.status = v)
                            >
                                {STATUSES
                                    .iter()
                                    .map(|s| view! { <option value=*s>{*s}</option> })
                                    .collect_view()}
                            </select>
                        </label>
                        <label class="field wide">
                            <span>"Source (required): document, page, URL, newspaper or person"</span>
                            <input
                                type="text"
                                placeholder="e.g. Council CDF list 2026/27, page 3; or https://..."
                                prop:value=text(|s| s.source.clone())
                                on:input=on_edit(set_form, |s, v| s.source = v)
                            />
                        </label>
                    </div>
                    <details class="inline-details">
                        <summary>"More details (optional): budget, progress, contractor, notes"</summary>
                        <div class="form-grid">
                            <label class="field">
                                <span>"Sector"</span>
                                <select
                                    prop:value=text(|s| s.sector.clone())
                                    on:change=on_edit(set_form, |s, v| s.sector = v)
                                >
                                    {SECTORS
                                        .iter()
                                        .map(|s| view! { <option value=*s>{*s}</option> })
                                        .collect_view()}
                                </select>
                            </label>
                            <label class="field">
                                <span>"Budget (MWK)"</span>
                                <input
                                    type="number"
                                    min="0"
                                    step="any"
                                    placeholder="e.g. 250000000"
                                    prop:value=text(|s| s.budget.clone())
                                    on:input=on_edit(set_form, |s, v| s.budget = v)
                                />
                            </label>
                            <label class="field">
                                <span>"Progress (%)"</span>
                                <input
                                    type="number"
                                    min="0"
                                    max="100"
                                    step="1"
                                    prop:value=text(|s| s.progress.clone())
                                    on:input=on_edit(set_form, |s, v| s.progress = v)
                                />
                            </label>
                            <label class="field">
                                <span>"Contractor or supplier"</span>
                                <input
                                    type="text"
                                    placeholder="Leave empty if not known or not awarded"
                                    prop:value=text(|s| s.contractor.clone())
                                    on:input=on_edit(set_form, |s, v| s.contractor = v)
                                />
                            </label>
                            <label class="field">
                                <span>"CDF line or fund"</span>
                                <select
                                    prop:value=text(|s| s.funding_source.clone())
                                    on:change=on_edit(set_form, |s, v| s.funding_source = v)
                                >
                                    {FUNDING
                                        .iter()
                                        .map(|s| view! { <option value=*s>{*s}</option> })
                                        .collect_view()}
                                </select>
                            </label>
                            <label class="field wide">
                                <span>"Notes: scope, contract, problems, next step"</span>
                                <textarea
                                    rows="2"
                                    prop:value=text(|s| s.notes.clone())
                                    on:input=on_edit(set_form, |s, v| s.notes = v)
                                ></textarea>
                            </label>
                        </div>
                    </details>
                    <div class="form-actions">
                        <button class="btn" disabled=move || saving.get() on:click=save>
                            {move || if saving.get() { "Saving..." } else { "Save to tracker" }}
                        </button>
                    </div>
                </div>
            </Show>

            <div class="filters">
                <label class="field">
                    <span>"Council"</span>
                    <select
                        prop:value=move || district.get()
                        on:change=move |ev| set_district.set(event_target_value(&ev))
                    >
                        <option value="All">"All councils"</option>
                        {move || {
                            reference
                                .get()
                                .map(|r| {
                                    r.councils
                                        .into_iter()
                                        .map(|c| {
                                            view! {
                                                <option value=c.name.clone()>
                                                    {format!("{} ({})", c.name, c.region)}
                                                </option>
                                            }
                                        })
                                        .collect_view()
                                })
                        }}
                    </select>
                </label>
                <label class="field">
                    <span>"Status"</span>
                    <select
                        prop:value=move || status.get()
                        on:change=move |ev| set_status.set(event_target_value(&ev))
                    >
                        <option value="All">"All statuses"</option>
                        {STATUSES
                            .iter()
                            .map(|s| view! { <option value=*s>{*s}</option> })
                            .collect_view()}
                    </select>
                </label>
                <label class="field">
                    <span>"Sector"</span>
                    <select
                        prop:value=move || sector.get()
                        on:change=move |ev| set_sector.set(event_target_value(&ev))
                    >
                        <option value="All">"All sectors"</option>
                        {SECTORS
                            .iter()
                            .map(|s| view! { <option value=*s>{*s}</option> })
                            .collect_view()}
                    </select>
                </label>
                <label class="field grow">
                    <span>"Search"</span>
                    <input
                        type="search"
                        placeholder="Project, ward, constituency or contractor"
                        prop:value=move || search.get()
                        on:input=move |ev| set_search.set(event_target_value(&ev))
                    />
                </label>
            </div>

            {move || {
                let list = filtered();
                if loading.get() && projects.get().is_empty() {
                    return view! { <p class="muted">"Loading projects..."</p> }.into_any();
                }
                if list.is_empty() {
                    let msg = if projects.get().is_empty() {
                        "Your tracker is empty. Use Add to tracker here, or on a CDF dashboard project or PPDA notice."
                    } else {
                        "No project matches these filters."
                    };
                    return view! { <div class="empty">{msg}</div> }.into_any();
                }
                let rows = list
                    .iter()
                    .map(|p| {
                        let p = p.clone();
                        let edit_p = p.clone();
                        let source_cell = if p.source.starts_with("http://")
                            || p.source.starts_with("https://")
                        {
                            view! {
                                <a href=p.source.clone() target="_blank" rel="noopener">
                                    {p.source.clone()}
                                </a>
                            }
                            .into_any()
                        } else {
                            view! { <span>{p.source.clone()}</span> }.into_any()
                        };
                        view! {
                            <tr>
                                <td>
                                    <strong>{p.name.clone()}</strong>
                                    {(!p.contractor.is_empty())
                                        .then(|| {
                                            view! {
                                                <div class="muted small">
                                                    {format!("Contractor: {}", p.contractor)}
                                                </div>
                                            }
                                        })}
                                    {(!p.notes.is_empty())
                                        .then(|| {
                                            view! { <div class="muted small">{p.notes.clone()}</div> }
                                        })}
                                </td>
                                <td>
                                    {p.district.clone()}
                                    <div class="muted small">
                                        {format!("{}, {}", p.constituency, p.ward)}
                                    </div>
                                </td>
                                <td>
                                    {p.sector.clone()}
                                    <div class="muted small">{p.funding_source.clone()}</div>
                                </td>
                                <td>
                                    <span class=format!("badge {}", status_class(&p.status))>
                                        {p.status.clone()}
                                    </span>
                                </td>
                                <td class="num">{fmt_mwk(p.budget_mwk)}</td>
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
                                <td class="source-cell">
                                    {source_cell}
                                    <div class="muted small">
                                        {format!("Updated {}", p.updated_at)}
                                    </div>
                                </td>
                                <td class="actions">
                                    <button
                                        class="link-btn"
                                        on:click=move |_| {
                                            set_form.set(Some(FormState::from_project(&edit_p)));
                                            set_form_error.set(None);
                                            set_notice.set(None);
                                        }
                                    >
                                        "Edit"
                                    </button>
                                    <button
                                        class="link-btn danger"
                                        on:click=move |_| delete(p.id)
                                    >
                                        "Delete"
                                    </button>
                                </td>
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
                                    <th>"Council, constituency, ward"</th>
                                    <th>"Sector / fund"</th>
                                    <th>"Status"</th>
                                    <th class="num">"Budget"</th>
                                    <th>"Progress"</th>
                                    <th>"Source"</th>
                                    <th></th>
                                </tr>
                            </thead>
                            <tbody>{rows}</tbody>
                        </table>
                    </div>
                }
                .into_any()
            }}
            </div>

            <div class="cdf-live" class:hidden=move || section.get() != "cdf">
                <div class="panel-head">
                    <div>
                        <h3>"CDF dashboard projects"</h3>
                        <p class="muted">
                            "Published projects from the Ministry of Local Government CDF dashboard (cdf.local.gov.mw), kept for one hour. Use Add to tracker to copy a project into My tracker, add the ward, and then follow its progress. "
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
                    let tracked: Vec<u64> = projects
                        .get()
                        .iter()
                        .filter_map(|p| tracked_cdf_id(p))
                        .collect();
                    let rows = list
                        .into_iter()
                        .take(limit)
                        .map(|p| {
                            let p_track = p.clone();
                            let is_tracked = tracked.contains(&p.id);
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
                                    <button class="link-btn" on:click=move |_| track(p_track.clone())>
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
                            "Tenders, award notices and intentions to award from ppda.mw. Council notices are marked. Use Add to tracker to copy a notice into My tracker, then add the ward and constituency. "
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
                    let tracked_sources: Vec<String> = projects
                        .get()
                        .iter()
                        .map(|p| p.source.clone())
                        .collect();
                    let rows = list
                        .into_iter()
                        .take(limit)
                        .map(|n| {
                            let n_track = n.clone();
                            let is_tracked = !n.reference.is_empty()
                                && {
                                    let marker = format!(" {} (", n.reference);
                                    tracked_sources.iter().any(|s| s.contains(&marker))
                                };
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
                                        on:click=move |_| track_notice(n_track.clone())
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
