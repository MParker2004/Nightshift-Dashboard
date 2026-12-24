// =====================================================================
// NIGHTSHIFT DASHBOARD
// Reads what your agents write to your private data repo on GitHub,
// shows it as tiles, briefs and a queue, and writes your answers back.
// =====================================================================

use base64::Engine;
use gloo_net::http::{Request as Http, RequestBuilder};
use gloo_storage::{LocalStorage, Storage};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------
// 1. SETTINGS
// ---------------------------------------------------------------------

// Names of the things saved in this browser
const TOKEN_KEY: &str = "nightshift-token";
const REPO_KEY: &str = "nightshift-repo";
const DONE_KEY: &str = "nightshift-done";
const APPROVED_KEY: &str = "nightshift-approved";
const EDITS_KEY: &str = "nightshift-edits";

// Agents with special jobs on the dashboard
const REQUESTS_AGENT: &str = "Requests";
const BILLS_AGENT: &str = "Bills";

// Requests tab: the type buttons, and limits on attached files
const REQUEST_KINDS: [&str; 4] = ["Calendar", "Email", "Application", "Other"];
const MAX_FILES: usize = 6;
const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;

// Add a bill: how often it repeats
const BILL_OFTEN: [&str; 5] = ["Monthly", "Weekly", "Quarterly", "Yearly", "One-off"];

// Biggest avatar an agent can draw, in pixels
const AVATAR_MAX: usize = 16;

// ---------------------------------------------------------------------
// 2. DATA SHAPES
// What agents.json and the other files look like
// ---------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Deserialize)]
enum Mode {
    Work,
    Home,
}

// One agent's entry in agents.json
#[derive(Clone, Deserialize)]
struct Agent {
    name: String,
    mode: Mode,
    updated: Option<String>,
    expect_every_hours: Option<f64>,
    brief: Option<Brief>,
    #[serde(default)]
    brief_only_when_selected: bool,
    avatar: Option<Avatar>,
    #[serde(default)]
    items: Vec<Item>,
}

// One thing waiting for you in the queue
#[derive(Clone, Deserialize)]
struct Item {
    id: Option<String>,
    title: String,
    detail: String,
    tag: Option<String>,
    body: Option<String>,
    link: Option<String>,
    draft: Option<String>,
    draft_id: Option<String>,
}

// A brief panel (Daily, Bills...) made of sections of lines
#[derive(Clone, Deserialize)]
struct Brief {
    title: String,
    #[serde(default)]
    sections: Vec<Section>,
}

#[derive(Clone, Deserialize)]
struct Section {
    heading: String,
    #[serde(default)]
    lines: Vec<Line>,
    total: Option<String>,
}

// A line can be plain text, text with a link, or a row with an amount
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Line {
    Text(String),
    Linked { text: String, link: String },
    Row { text: String, value: String, when: Option<String> },
}

// An agent's pixel creature: up to two frames of rows like "..##o##.."
#[derive(Clone, Deserialize)]
struct Avatar {
    #[serde(default)]
    frames: Vec<Vec<String>>,
}

// A request (a GitHub issue) shown under Recent requests
#[derive(Clone, Deserialize)]
struct Request {
    number: u64,
    title: String,
    state: String,
    html_url: String,
}

// Your answer to an item, saved as a file in actions/
#[derive(Serialize)]
struct Action {
    kind: String,
    agent: String,
    item: String,
    draft_id: Option<String>,
    text: Option<String>,
    at: String,
}

// A draft you've approved, waiting for "Send approved emails now"
#[derive(Clone, Serialize, Deserialize)]
struct Ticked {
    agent: String,
    draft_id: String,
    original: String,
}

// A bill typed into the Add a bill box
#[derive(Serialize)]
struct NewBill {
    name: String,
    amount: f64,
    due: String,
    often: String,
    added: String,
}

// A file picked with Add files
#[derive(Clone)]
struct Attachment {
    name: String,
    bytes: Vec<u8>,
}

// Which data repo to use, and the key to get in
#[derive(Clone, PartialEq)]
struct Connection {
    repo: String,
    token: String,
}

// ---------------------------------------------------------------------
// 3. SMALL HELPERS
// ---------------------------------------------------------------------

// The time right now, e.g. "2026-12-24T01:06:00.000Z"
fn now() -> String {
    String::from(js_sys::Date::new_0().to_iso_string())
}

// A unique name for a new file, e.g. "1766540000000-482913"
fn unique_name() -> String {
    let stamp = js_sys::Date::now() as u64;
    let random = (js_sys::Math::random() * 1_000_000.0) as u64;
    format!("{stamp}-{random}")
}

// Checks a repo name looks like "username/repo"
fn valid_repo(repo: &str) -> bool {
    let parts: Vec<&str> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && part != &"."
                && part != &".."
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        })
}

// Checks an email address looks real enough to send to
fn valid_email(address: &str) -> bool {
    let Some((name, domain)) = address.split_once('@') else { return false };
    !name.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !address.chars().any(|c| c.is_whitespace() || c == ',' || c == ';')
        && address.matches('@').count() == 1
}

// Makes a file name safe to save, e.g. "My CV (2).pdf" becomes "My-CV--2-.pdf"
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let trimmed: String = cleaned.trim_start_matches('.').chars().take(60).collect();
    if trimmed.is_empty() { String::from("file") } else { trimmed }
}

// The key used to remember an item, e.g. "Email|thread123"
fn item_key(agent_name: &str, item: &Item) -> String {
    match &item.id {
        Some(id) => format!("{agent_name}|{id}"),
        None => format!("{agent_name}|{}|{}", item.title, item.detail),
    }
}

fn agent_count(agent: &Agent) -> usize {
    agent.items.len()
}

fn save_done(done: &HashSet<String>) {
    let list: Vec<&String> = done.iter().collect();
    let _ = LocalStorage::set(DONE_KEY, list);
}

// ---------------------------------------------------------------------
// 4. TALKING TO GITHUB
// ---------------------------------------------------------------------

// Adds your key to a request to GitHub
fn github(request: RequestBuilder, token: &str, accept: &str) -> RequestBuilder {
    request
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", accept)
}

const JSON: &str = "application/vnd.github+json";
const RAW: &str = "application/vnd.github.raw+json";

// Reads a file from the data repo (or the sample file, if not connected)
async fn load_file<T: serde::de::DeserializeOwned>(connection: Option<Connection>, file: &str) -> Result<T, String> {
    let request = match &connection {
        Some(Connection { repo, token }) => github(
            Http::get(&format!("https://api.github.com/repos/{repo}/contents/{file}")),
            token,
            RAW,
        ),
        None => Http::get(file),
    };
    let response = request
        .send()
        .await
        .map_err(|_| String::from("Couldn't reach GitHub. Check your connection."))?;
    match response.status() {
        200 => {}
        401 => return Err(String::from("Your key was refused. It may have expired, so make a new one.")),
        404 => return Err(format!("Couldn't find {file} in your data repo. Check the repo name, and that your key can read it.")),
        code => return Err(format!("GitHub said no (error {code}).")),
    }
    response
        .json::<T>()
        .await
        .map_err(|error| format!("{file} has a mistake in it, so it couldn't be read: {error}"))
}

// Saves a new file into the data repo (actions, bills, uploads all use this)
async fn put_file(connection: &Connection, path: &str, message: &str, bytes: &[u8]) -> Result<(), String> {
    let Connection { repo, token } = connection;
    let body = serde_json::json!({
        "message": message,
        "content": base64::engine::general_purpose::STANDARD.encode(bytes),
    });
    let response = github(Http::put(&format!("https://api.github.com/repos/{repo}/contents/{path}")), token, JSON)
        .json(&body)
        .map_err(|_| String::from("Couldn't build the request."))?
        .send()
        .await
        .map_err(|_| String::from("Couldn't reach GitHub. Check your connection."))?;
    match response.status() {
        200 | 201 => Ok(()),
        401 => Err(String::from("Your key was refused. It may have expired.")),
        403 | 404 => Err(String::from("Your key can't write to the data repo. Give it Contents: Read and write.")),
        413 | 422 => Err(String::from("A file was too big to upload.")),
        code => Err(format!("GitHub said no (error {code}).")),
    }
}

async fn load_agents(connection: Option<Connection>) -> Result<Vec<Agent>, String> {
    load_file(connection, "agents.json").await
}

async fn load_done(connection: Option<Connection>) -> Vec<String> {
    load_file(connection, "done.json").await.unwrap_or_default()
}

// Writes your answer (done, send...) into actions/
async fn send_action(connection: Connection, action: Action) -> Result<(), String> {
    let json = serde_json::to_string(&action).map_err(|_| String::from("Couldn't build the request."))?;
    let path = format!("actions/{}.json", unique_name());
    let message = format!("Nightshift: {} for {}", action.kind, action.agent);
    put_file(&connection, &path, &message, json.as_bytes()).await
}

// Writes a new bill into bills/ for the Bills agent to pick up
async fn save_bill(connection: Connection, bill: NewBill) -> Result<(), String> {
    let json = serde_json::to_string_pretty(&bill).map_err(|_| String::from("Couldn't build the bill."))?;
    let path = format!("bills/added-{}.json", unique_name());
    put_file(&connection, &path, &format!("Nightshift: add bill {}", bill.name), json.as_bytes()).await
}

// Lists recent requests (GitHub issues whose title starts "Request: ")
async fn load_requests(connection: Option<Connection>) -> Result<Vec<Request>, String> {
    let Some(Connection { repo, token }) = connection else {
        return Ok(Vec::new());
    };
    let url = format!("https://api.github.com/repos/{repo}/issues?state=all&per_page=15");
    let response = github(Http::get(&url), &token, JSON)
        .send()
        .await
        .map_err(|_| String::from("Couldn't reach GitHub. Check your connection."))?;
    match response.status() {
        200 => {}
        401 => return Err(String::from("Your key was refused. It may have expired.")),
        403 | 404 => return Err(String::from("Your key can't see requests. Give it Issues: Read and write.")),
        code => return Err(format!("GitHub said no (error {code}).")),
    }
    let all = response
        .json::<Vec<Request>>()
        .await
        .map_err(|_| String::from("Couldn't read the list of requests."))?;
    Ok(all.into_iter().filter(|request| request.title.starts_with("Request: ")).collect())
}

// Uploads any attached files, then opens a request (an issue), which wakes the Requests agent
async fn send_request(connection: Connection, kind: String, text: String, files: Vec<Attachment>) -> Result<(), String> {
    let stamp = js_sys::Date::now() as u64;
    let mut paths = Vec::new();
    for (number, file) in files.iter().enumerate() {
        let path = format!("uploads/{stamp}-{number}-{}", safe_name(&file.name));
        put_file(&connection, &path, "Nightshift: file for a request", &file.bytes).await?;
        paths.push(path);
    }

    let first_line: String = text.lines().next().unwrap_or("").chars().take(60).collect();
    let mut full_text = text;
    if !paths.is_empty() {
        full_text.push_str("\n\nAttached files (in this repo):");
        for path in &paths {
            full_text.push_str(&format!("\n- {path}"));
        }
    }

    let Connection { repo, token } = connection;
    let body = serde_json::json!({
        "title": format!("Request: {kind}: {first_line}"),
        "body": full_text,
    });
    let response = github(Http::post(&format!("https://api.github.com/repos/{repo}/issues")), &token, JSON)
        .json(&body)
        .map_err(|_| String::from("Couldn't build the request."))?
        .send()
        .await
        .map_err(|_| String::from("Couldn't reach GitHub. Check your connection."))?;
    match response.status() {
        201 => Ok(()),
        401 => Err(String::from("Your key was refused. It may have expired.")),
        403 | 404 | 410 => Err(String::from("Your key can't open requests. Give it Issues: Read and write.")),
        code => Err(format!("GitHub said no (error {code}).")),
    }
}

// Writes a "send" action for each approved draft, then opens a Send request
async fn send_batch(connection: Connection, batch: Vec<(String, Ticked, String)>) -> Result<usize, String> {
    let mut sent = 0;
    for (key, ticked, text) in batch {
        let action = Action {
            kind: String::from("send"),
            agent: ticked.agent,
            item: key,
            draft_id: Some(ticked.draft_id),
            text: Some(text),
            at: now(),
        };
        send_action(connection.clone(), action).await?;
        sent += 1;
    }
    let plural = if sent == 1 { "email" } else { "emails" };
    send_request(connection, String::from("Send"), format!("Send {sent} approved {plural}"), Vec::new()).await?;
    Ok(sent)
}

// ---------------------------------------------------------------------
// 5. DISPLAY HELPERS
// ---------------------------------------------------------------------

// "Ran 3 h ago", plus true if the agent is overdue
fn last_ran(agent: &Agent) -> (String, bool) {
    let expect_hours = agent.expect_every_hours.unwrap_or(26.0);
    let Some(updated) = &agent.updated else {
        return (String::from("Hasn't reported yet"), true);
    };
    let then = js_sys::Date::parse(updated);
    if then.is_nan() {
        return (String::from("Last run unknown"), true);
    }
    let minutes = ((js_sys::Date::now() - then) / 60_000.0).max(0.0);
    let text = if minutes < 2.0 {
        String::from("Ran just now")
    } else if minutes < 60.0 {
        format!("Ran {} min ago", minutes as u64)
    } else if minutes < 48.0 * 60.0 {
        format!("Ran {} h ago", (minutes / 60.0) as u64)
    } else {
        format!("Ran {} days ago", (minutes / 1440.0) as u64)
    };
    (text, minutes > expect_hours * 60.0)
}

// Draws an agent's pixel creature as little squares
fn avatar_view(avatar: Avatar, name: &str) -> Option<impl IntoView + use<>> {
    let frames: Vec<Vec<String>> = avatar
        .frames
        .into_iter()
        .take(2)
        .map(|frame| frame.into_iter().take(AVATAR_MAX).collect::<Vec<String>>())
        .filter(|frame| !frame.is_empty())
        .collect();
    let height = frames.iter().map(|frame| frame.len()).max()?;
    let width = frames
        .iter()
        .flat_map(|frame| frame.iter().map(|row| row.chars().count().min(AVATAR_MAX)))
        .max()
        .filter(|width| *width > 0)?;

    // Each agent waves at a slightly different moment
    let delay = name.bytes().fold(0u32, |total, byte| total.wrapping_mul(31).wrapping_add(byte as u32)) % 900;
    let animated = frames.len() == 2;

    let groups = frames
        .into_iter()
        .enumerate()
        .map(|(index, frame)| {
            let pixels = frame
                .into_iter()
                .enumerate()
                .flat_map(|(y, row)| {
                    row.chars()
                        .take(AVATAR_MAX)
                        .enumerate()
                        .filter_map(move |(x, c)| match c {
                            '#' => Some((x, y, "px")),
                            'o' => Some((x, y, "px eye")),
                            '+' => Some((x, y, "px light")),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                })
                .map(|(x, y, class)| view! { <rect x=x y=y width="1" height="1" class=class /> })
                .collect_view();
            let class = if index == 0 { "frame frame-one" } else { "frame frame-two" };
            view! { <g class=class>{pixels}</g> }
        })
        .collect_view();

    Some(view! {
        <svg
            class="avatar"
            class:animated=animated
            viewBox=format!("0 0 {width} {height}")
            style=format!("--delay: -{delay}ms")
            aria-hidden="true"
        >
            {groups}
        </svg>
    })
}

// Draws one brief panel: title, then a card per section
fn brief_view(name: String, ran: String, brief: Brief) -> impl IntoView {
    view! {
        <section class="brief">
            <p class="brief-meta">{name} ", " {ran.to_lowercase()}</p>
            <h2 class="brief-title">{brief.title}</h2>
            <div class="brief-grid">
                {brief.sections.into_iter().map(|section| view! {
                    <div class="brief-section">
                        <h3>{section.heading}</h3>
                        <ul>
                            {section.lines.into_iter().map(|line| match line {
                                Line::Text(text) => view! { <li>{text}</li> }.into_any(),
                                Line::Linked { text, link } if link.starts_with("https://") => view! {
                                    <li><a href=link target="_blank" rel="noopener noreferrer">{text}</a></li>
                                }.into_any(),
                                Line::Linked { text, .. } => view! { <li>{text}</li> }.into_any(),
                                Line::Row { text, value, when } => view! {
                                    <li class="row">
                                        {when.map(|when| view! { <span class="row-when">{when}</span> })}
                                        <span class="row-text">{text}</span>
                                        <span class="row-value">{value}</span>
                                    </li>
                                }.into_any(),
                            }).collect_view()}
                        </ul>
                        {section.total.map(|total| view! {
                            <p class="brief-total"><span>"Total"</span><span>{total}</span></p>
                        })}
                    </div>
                }).collect_view()}
            </div>
        </section>
    }
}

// Draws the Recent requests list
fn requests_view(result: Option<Result<Vec<Request>, String>>) -> AnyView {
    match result {
        None => view! { <p class="all-clear">"Loading..."</p> }.into_any(),
        Some(Err(message)) => view! { <p class="load-error">{message}</p> }.into_any(),
        Some(Ok(list)) if list.is_empty() => view! { <p class="all-clear">"No requests yet."</p> }.into_any(),
        Some(Ok(list)) => view! {
            <ul class="queue">
                {list.into_iter().map(|request| {
                    let finished = request.state == "closed";
                    let title = request.title.trim_start_matches("Request: ").to_string();
                    let link = Some(request.html_url).filter(|url| url.starts_with("https://"));
                    view! {
                        <li class="queue-item request-item">
                            <span class="queue-text">
                                <strong>{title}</strong>
                                <span>"#" {request.number}</span>
                            </span>
                            <span class="tag" class:finished=finished>
                                {if finished { "Done" } else { "Waiting" }}
                            </span>
                            {link.map(|url| view! {
                                <a href=url target="_blank" rel="noopener noreferrer">"See reply"</a>
                            })}
                        </li>
                    }
                }).collect_view()}
            </ul>
        }.into_any(),
    }
}

// ---------------------------------------------------------------------
// 6. THE APP
// ---------------------------------------------------------------------

#[component]
fn App() -> impl IntoView {
    // ----- 6a. Connection: your repo and key, saved in this browser -----
    let (token, set_token) = signal(LocalStorage::get::<String>(TOKEN_KEY).ok());
    let (repo, set_repo) = signal(LocalStorage::get::<String>(REPO_KEY).ok());
    let (draft, set_draft) = signal(String::new());
    let (repo_draft, set_repo_draft) = signal(String::new());
    let (connect_error, set_connect_error) = signal(None::<String>);

    // The connection, tracked: anything using this reloads when you connect
    let connection = move || match (repo.get(), token.get()) {
        (Some(repo), Some(token)) => Some(Connection { repo, token }),
        _ => None,
    };
    // The connection, untracked: for buttons that just need it once
    let current = move || match (repo.get_untracked(), token.get_untracked()) {
        (Some(repo), Some(token)) => Some(Connection { repo, token }),
        _ => None,
    };

    // ----- 6b. Loading data from GitHub -----
    let (refresh, set_refresh) = signal(0u32);
    let agents = LocalResource::new(move || {
        refresh.track();
        load_agents(connection())
    });
    let done_remote = LocalResource::new(move || {
        refresh.track();
        load_done(connection())
    });
    // Refresh by itself every 5 minutes
    set_interval(move || set_refresh.update(|n| *n += 1), std::time::Duration::from_secs(300));
    let requests = LocalResource::new(move || {
        refresh.track();
        load_requests(connection())
    });

    // ----- 6c. What's on screen -----
    let (mode, set_mode) = signal(Mode::Work);
    let (on_requests, set_on_requests) = signal(false);
    let (selected, set_selected) = signal(None::<String>);
    let (open, set_open) = signal(None::<String>);
    let (open_draft, set_open_draft) = signal(None::<String>);
    let (notice, set_notice) = signal(None::<String>);

    // ----- 6d. Things remembered in this browser -----
    // Items you've ticked off
    let (done, set_done) = signal(
        LocalStorage::get::<Vec<String>>(DONE_KEY)
            .unwrap_or_default()
            .into_iter()
            .collect::<HashSet<String>>(),
    );
    // Your edits to drafts
    let (edits, set_edits) = signal(LocalStorage::get::<HashMap<String, String>>(EDITS_KEY).unwrap_or_default());
    Effect::new(move |_| {
        let _ = LocalStorage::set(EDITS_KEY, edits.get());
    });
    // Drafts you've approved
    let (ticked, set_ticked) = signal(LocalStorage::get::<HashMap<String, Ticked>>(APPROVED_KEY).unwrap_or_default());
    Effect::new(move |_| {
        let _ = LocalStorage::set(APPROVED_KEY, ticked.get());
    });

    // ----- 6e. Requests tab form -----
    let (request_kind, set_request_kind) = signal(String::from(REQUEST_KINDS[0]));
    let (request_text, set_request_text) = signal(String::new());
    let (to_address, set_to_address) = signal(String::new());
    let (files, set_files) = signal(Vec::<Attachment>::new());
    let (request_note, set_request_note) = signal(None::<String>);
    let (sending, set_sending) = signal(false);
    let (batch_sending, set_batch_sending) = signal(false);

    // ----- 6f. Add a bill form -----
    let (bill_open, set_bill_open) = signal(false);
    let (bill_name, set_bill_name) = signal(String::new());
    let (bill_amount, set_bill_amount) = signal(String::new());
    let (bill_due, set_bill_due) = signal(String::new());
    let (bill_often, set_bill_often) = signal(String::from(BILL_OFTEN[0]));
    let (bill_note, set_bill_note) = signal(None::<String>);
    let (bill_saving, set_bill_saving) = signal(false);

    // ----- 6g. Working out what to show -----

    // Every agent, minus items you've ticked off
    let every_agent = move || {
        let mut done = done.get();
        done.extend(done_remote.get().unwrap_or_default());
        agents
            .get()
            .and_then(|result| result.ok())
            .unwrap_or_default()
            .into_iter()
            .map(|mut agent| {
                agent.items.retain(|item| !done.contains(&item_key(&agent.name, item)));
                agent
            })
            .collect::<Vec<Agent>>()
    };

    // Agents for the tiles and queue: no Requests, and approved drafts moved out
    let all_agents = move || {
        let approved = ticked.get();
        every_agent()
            .into_iter()
            .filter(|agent| agent.name != REQUESTS_AGENT)
            .map(|mut agent| {
                agent.items.retain(|item| !approved.contains_key(&item_key(&agent.name, item)));
                agent
            })
            .collect::<Vec<Agent>>()
    };

    // Drafts for Requests > Email: Requests drafts plus anything you approved
    let request_drafts = move || {
        let approved = ticked.get();
        every_agent()
            .into_iter()
            .flat_map(|agent| {
                let name = agent.name.clone();
                agent.items.into_iter().map(move |item| (name.clone(), item))
            })
            .filter(|(_, item)| item.draft.is_some() && item.draft_id.is_some())
            .filter(|(name, item)| name == REQUESTS_AGENT || approved.contains_key(&item_key(name, item)))
            .collect::<Vec<(String, Item)>>()
    };

    let load_error = move || match agents.get() {
        Some(Err(message)) => Some(message),
        _ => None,
    };

    // How many things are waiting in Work or Home
    let total = move |for_mode: Mode| {
        all_agents()
            .iter()
            .filter(|agent| agent.mode == for_mode)
            .map(agent_count)
            .sum::<usize>()
    };

    let headline = move || match total(mode.get()) {
        0 => String::from("You're all caught up"),
        1 => String::from("1 thing needs you"),
        n => format!("{n} things need you"),
    };

    // ----- 6h. Actions: what the buttons do -----

    // Connect and Disconnect
    let save_connection = move |_| {
        let new_repo = repo_draft.get().trim().to_string();
        let new_token = draft.get().trim().to_string();
        if !valid_repo(&new_repo) {
            set_connect_error.set(Some(String::from("The repo should look like your-username/nightshift-data.")));
            return;
        }
        if new_token.is_empty() {
            set_connect_error.set(Some(String::from("Paste your key too.")));
            return;
        }
        let _ = LocalStorage::set(REPO_KEY, &new_repo);
        let _ = LocalStorage::set(TOKEN_KEY, &new_token);
        set_repo.set(Some(new_repo));
        set_token.set(Some(new_token));
        set_draft.set(String::new());
        set_repo_draft.set(String::new());
        set_connect_error.set(None);
    };

    let disconnect = move |_| {
        LocalStorage::delete(TOKEN_KEY);
        LocalStorage::delete(REPO_KEY);
        set_token.set(None);
        set_repo.set(None);
    };

    // Work / Home buttons
    let pick_mode = move |new_mode: Mode| {
        set_on_requests.set(false);
        set_mode.set(new_mode);
        set_selected.set(None);
        set_open.set(None);
    };

    // Hides an item on this device
    let hide = move |key: String| {
        set_done.update(|done| {
            done.insert(key);
            save_done(done);
        });
        set_open.set(None);
    };

    // Done / Remove: hides the item and tells the agent
    let act = move |kind: &'static str, agent: String, key: String| {
        hide(key.clone());
        let Some(current) = current() else {
            set_notice.set(Some(String::from("Ticked off on this device only, as you're on sample data.")));
            return;
        };
        let action = Action { kind: String::from(kind), agent, item: key, draft_id: None, text: None, at: now() };
        leptos::task::spawn_local(async move {
            if let Err(message) = send_action(current, action).await {
                set_notice.set(Some(message));
            }
        });
    };

    // "Show them again"
    let clear_done = move |_| {
        set_done.set(HashSet::new());
        LocalStorage::delete(DONE_KEY);
    };

    // Approve / un-approve a draft
    let toggle_approved = move |key: String, entry: Ticked| {
        set_ticked.update(|list| {
            if list.remove(&key).is_none() {
                list.insert(key, entry);
            }
        });
    };

    // Add files: reads each picked file into memory
    let pick_files = move |ev: leptos::ev::Event| {
        use leptos::wasm_bindgen::JsCast;
        let Some(input) = ev.target().and_then(|target| target.dyn_into::<web_sys::HtmlInputElement>().ok()) else {
            return;
        };
        let Some(picked) = input.files() else { return };
        for index in 0..picked.length() {
            let Some(file) = picked.get(index) else { continue };
            if files.get_untracked().len() + (index as usize) >= MAX_FILES {
                set_request_note.set(Some(format!("Up to {MAX_FILES} files per request.")));
                break;
            }
            if file.size() as usize > MAX_FILE_BYTES {
                set_request_note.set(Some(format!("{} is over 10 MB, so it was left out.", file.name())));
                continue;
            }
            let name = file.name();
            leptos::task::spawn_local(async move {
                let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await else {
                    set_request_note.set(Some(String::from("Couldn't read that file.")));
                    return;
                };
                let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
                set_files.update(|list| {
                    if list.len() < MAX_FILES {
                        list.push(Attachment { name, bytes });
                    }
                });
            });
        }
        input.set_value("");
    };

    // Send request
    let submit_request = move |_| {
        let kind = request_kind.get_untracked();
        let notes = request_text.get().trim().to_string();
        let text = if kind == "Application" {
            let address = to_address.get().trim().to_string();
            if !valid_email(&address) {
                set_request_note.set(Some(String::from("Add the email address to send the application to.")));
                return;
            }
            let notes = if notes.is_empty() { String::from("(No notes.)") } else { notes };
            format!("To: {address}\n\n{notes}")
        } else if notes.is_empty() {
            set_request_note.set(Some(String::from("Write what you'd like done first.")));
            return;
        } else {
            notes
        };
        let Some(current) = current() else {
            set_request_note.set(Some(String::from("Connect your data repo to send requests.")));
            return;
        };
        let attached = files.get_untracked();
        set_sending.set(true);
        leptos::task::spawn_local(async move {
            match send_request(current, kind, text, attached).await {
                Ok(()) => {
                    set_request_text.set(String::new());
                    set_files.set(Vec::new());
                    set_to_address.set(String::new());
                    set_request_note.set(Some(String::from("Sent. The agent will pick it up in a minute or two.")));
                    set_refresh.update(|n| *n += 1);
                }
                Err(message) => set_request_note.set(Some(message)),
            }
            set_sending.set(false);
        });
    };

    // Send approved emails now
    let send_all = move |_| {
        let Some(current) = current() else {
            set_request_note.set(Some(String::from("Connect your data repo to send emails.")));
            return;
        };
        let current_edits = edits.get_untracked();
        let mut batch = Vec::new();
        let mut skipped = 0;
        for (key, entry) in ticked.get_untracked() {
            let text = current_edits.get(&key).cloned().unwrap_or_else(|| entry.original.clone());
            if text.contains("[CHECK") {
                skipped += 1;
                continue;
            }
            batch.push((key, entry, text));
        }
        if batch.is_empty() {
            set_request_note.set(Some(String::from("Fill in the [CHECK] bits first.")));
            return;
        }
        set_batch_sending.set(true);
        leptos::task::spawn_local(async move {
            let keys: Vec<String> = batch.iter().map(|(key, _, _)| key.clone()).collect();
            match send_batch(current, batch).await {
                Ok(sent) => {
                    for key in keys {
                        hide(key.clone());
                        set_ticked.update(|list| {
                            list.remove(&key);
                        });
                        set_edits.update(|list| {
                            list.remove(&key);
                        });
                    }
                    let plural = if sent == 1 { "email" } else { "emails" };
                    let extra = if skipped > 0 { format!(" {skipped} still had [CHECK] bits, so they're waiting.") } else { String::new() };
                    set_request_note.set(Some(format!("Sending {sent} {plural} now. Watch Recent requests for the reply.{extra}")));
                    set_refresh.update(|n| *n += 1);
                }
                Err(message) => set_request_note.set(Some(message)),
            }
            set_batch_sending.set(false);
        });
    };

    // Save bill
    let submit_bill = move |_| {
        let name = bill_name.get().trim().to_string();
        let amount_text = bill_amount.get().trim().trim_start_matches('£').replace(',', "");
        let due = bill_due.get().trim().to_string();
        if name.is_empty() || name.chars().count() > 60 {
            set_bill_note.set(Some(String::from("Give the bill a name (up to 60 letters).")));
            return;
        }
        let Some(amount) = amount_text.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0 && *n < 1_000_000.0) else {
            set_bill_note.set(Some(String::from("Put the amount as a number, e.g. 12.99")));
            return;
        };
        if due.is_empty() {
            set_bill_note.set(Some(String::from("Pick the next date it's due.")));
            return;
        }
        let Some(current) = current() else {
            set_bill_note.set(Some(String::from("Connect your data repo to save bills.")));
            return;
        };
        let bill = NewBill {
            name,
            amount: (amount * 100.0).round() / 100.0,
            due,
            often: bill_often.get_untracked(),
            added: now(),
        };
        set_bill_saving.set(true);
        leptos::task::spawn_local(async move {
            match save_bill(current, bill).await {
                Ok(()) => {
                    set_bill_name.set(String::new());
                    set_bill_amount.set(String::new());
                    set_bill_due.set(String::new());
                    set_bill_note.set(Some(String::from("Saved. Bills will add it on its next run.")));
                }
                Err(message) => set_bill_note.set(Some(message)),
            }
            set_bill_saving.set(false);
        });
    };

    // ---------------------------------------------------------------------
    // 7. THE PAGE
    // ---------------------------------------------------------------------
    view! {
        <div class="app" class:home=move || mode.get() == Mode::Home>

            // ===== HEADER: nav, headline, tiles, connect box =====
            <header>
                <nav>
                    <button
                        class:active=move || !on_requests.get() && mode.get() == Mode::Work
                        on:click=move |_| pick_mode(Mode::Work)
                    >"Work " <span>{move || total(Mode::Work)}</span></button>
                    <button
                        class:active=move || !on_requests.get() && mode.get() == Mode::Home
                        on:click=move |_| pick_mode(Mode::Home)
                    >"Home " <span>{move || total(Mode::Home)}</span></button>
                    <button
                        class:active=move || on_requests.get()
                        on:click=move |_| set_on_requests.set(true)
                    >"Requests"</button>
                    // Reloads everything from GitHub
                    <button class="refresh" on:click=move |_| set_refresh.update(|n| *n += 1)>"↻ Refresh"</button>
                </nav>
                <p class="brand">"Nightshift"</p>
                <h1>{headline}</h1>

                // Agent tiles
                <div class="tiles">
                    {move || all_agents()
                        .into_iter()
                        .filter(|agent| agent.mode == mode.get())
                        .map(|agent| {
                            let count = agent_count(&agent);
                            let avatar = agent.avatar.clone().and_then(|avatar| avatar_view(avatar, &agent.name));
                            let (ran, stale) = last_ran(&agent);
                            let name = agent.name.clone();
                            let check_name = agent.name.clone();
                            view! {
                                <button
                                    class="tile"
                                    class:active=move || selected.get() == Some(check_name.clone())
                                    on:click=move |_| set_selected.update(|current| {
                                        *current = if current.as_ref() == Some(&name) { None } else { Some(name.clone()) };
                                    })
                                >
                                    {avatar}
                                    <span class="tile-count">{count}</span>
                                    <span class="tile-name">{agent.name}</span>
                                    <span class="tile-ran" class:stale=stale>{ran}</span>
                                </button>
                            }
                        })
                        .collect_view()}
                </div>

                // Connected line, or the connect box
                {move || match repo.get().filter(|_| token.get().is_some()) {
                    Some(name) => view! {
                        <p class="status">
                            "Connected to " {name} " "
                            <button on:click=disconnect>"Disconnect"</button>
                        </p>
                    }.into_any(),
                    None => view! {
                        <div class="connect">
                            <p>"Showing sample data. Connect your own data repo:"</p>
                            <input
                                type="text"
                                placeholder="your-username/nightshift-data"
                                autocomplete="off"
                                autocapitalize="off"
                                spellcheck="false"
                                prop:value=move || repo_draft.get()
                                on:input=move |ev| set_repo_draft.set(event_target_value(&ev))
                            />
                            <input
                                type="password"
                                placeholder="Paste your Nightshift key"
                                prop:value=move || draft.get()
                                on:input=move |ev| set_draft.set(event_target_value(&ev))
                            />
                            {move || connect_error.get().map(|message| view! { <p class="connect-error">{message}</p> })}
                            <button on:click=save_connection>"Connect"</button>
                        </div>
                    }.into_any(),
                }}
            </header>

            <main>
                // ===== REQUESTS TAB =====
                {move || on_requests.get().then(|| view! {
                    <section class="requests">
                        <h2 class="queue-title">"Ask an agent"</h2>

                        // Calendar / Email / Application / Other
                        <div class="kinds">
                            {REQUEST_KINDS.iter().map(|kind| {
                                let kind = *kind;
                                view! {
                                    <button
                                        class:active=move || request_kind.get() == kind
                                        on:click=move |_| set_request_kind.set(String::from(kind))
                                    >{kind}</button>
                                }
                            }).collect_view()}
                        </div>

                        // Email address box (Application only)
                        {move || (request_kind.get() == "Application").then(|| view! {
                            <input
                                class="to-address"
                                type="email"
                                placeholder="Send it to, e.g. jobs@theatre.co.uk"
                                autocomplete="off"
                                autocapitalize="off"
                                spellcheck="false"
                                prop:value=move || to_address.get()
                                on:input=move |ev| set_to_address.set(event_target_value(&ev))
                            />
                        })}

                        // What you want done
                        <textarea
                            rows="6"
                            placeholder=move || match request_kind.get().as_str() {
                                "Calendar" => "e.g. Add the tour dates from the photo to my calendar",
                                "Email" => "e.g. Email Sam at the Rep asking for the tech spec, and attach my CV",
                                "Application" => "Your thoughts: the role, the link to the ad, what to mention, which CV to use",
                                _ => "What would you like done?",
                            }
                            prop:value=move || request_text.get()
                            on:input=move |ev| set_request_text.set(event_target_value(&ev))
                        ></textarea>

                        // Add files, and a chip for each one picked
                        <div class="attach-row">
                            <label class="attach">
                                "Add files"
                                <input type="file" accept="image/*,.pdf,.doc,.docx" multiple on:change=pick_files />
                            </label>
                            {move || files.get().into_iter().enumerate().map(|(index, file)| view! {
                                <span class="chip">
                                    {file.name}
                                    <button
                                        aria-label="Remove file"
                                        on:click=move |_| set_files.update(|list| {
                                            if index < list.len() {
                                                list.remove(index);
                                            }
                                        })
                                    >"×"</button>
                                </span>
                            }).collect_view()}
                        </div>

                        <button class="send" disabled=move || sending.get() on:click=submit_request>
                            {move || if sending.get() { "Sending..." } else { "Send request" }}
                        </button>
                        {move || request_note.get().map(|message| view! { <p class="notice">{message}</p> })}

                        // Drafted emails (Email and Application only)
                        {move || matches!(request_kind.get().as_str(), "Email" | "Application").then(|| {
                            let drafts = request_drafts();
                            let ready = move || ticked.get().len();
                            view! {
                                <h2 class="queue-title">"Drafted emails"</h2>
                                {if drafts.is_empty() {
                                    view! { <p class="all-clear">"No drafts yet. Approved replies from your queue and drafts from requests appear here."</p> }.into_any()
                                } else {
                                    view! {
                                        <ul class="queue drafts">
                                            {drafts.into_iter().map(|(agent_name, item)| {
                                                let key = item_key(&agent_name, &item);
                                                let from_requests = agent_name == REQUESTS_AGENT;
                                                let original = item.draft.clone().unwrap_or_default();
                                                let draft_id = item.draft_id.clone().unwrap_or_default();
                                                let open_key = key.clone();
                                                let click_key = key.clone();
                                                let tag_key = key.clone();
                                                let body = item.body.clone();
                                                let link = item.link.clone().filter(|url| url.starts_with("https://"));
                                                let is_open = move || open_draft.get() == Some(open_key.clone());
                                                let is_open_class = is_open.clone();
                                                view! {
                                                    <li class="queue-item" class:open=is_open_class>
                                                        // The row you tap to open a draft
                                                        <button
                                                            class="queue-head"
                                                            on:click=move |_| set_open_draft.update(|current| {
                                                                *current = if current.as_ref() == Some(&click_key) { None } else { Some(click_key.clone()) };
                                                            })
                                                        >
                                                            <span class="queue-text">
                                                                <strong>{item.title}</strong>
                                                                <span>{if from_requests { String::new() } else { format!("{agent_name}, ") }}{item.detail}</span>
                                                            </span>
                                                            {move || if ticked.get().contains_key(&tag_key) {
                                                                view! { <span class="tag ready">"✓ Approved"</span> }.into_any()
                                                            } else {
                                                                view! { <span class="tag">"Draft"</span> }.into_any()
                                                            }}
                                                        </button>

                                                        // The opened draft: edit, approve, remove
                                                        {move || is_open().then(|| {
                                                            let read_key = key.clone();
                                                            let edit_key = key.clone();
                                                            let toggle_key = key.clone();
                                                            let show_key = key.clone();
                                                            let done_key = key.clone();
                                                            let start = original.clone();
                                                            let entry = Ticked {
                                                                agent: agent_name.clone(),
                                                                draft_id: draft_id.clone(),
                                                                original: original.clone(),
                                                            };
                                                            let current_text = move || edits.get().get(&read_key).cloned().unwrap_or_else(|| start.clone());
                                                            let current_check = current_text.clone();
                                                            let has_gaps = move || current_check().contains("[CHECK");
                                                            let has_gaps_note = has_gaps.clone();
                                                            let is_ticked = move || ticked.get().contains_key(&show_key);
                                                            let is_ticked_label = is_ticked.clone();
                                                            view! {
                                                                <div class="more">
                                                                    {body.clone().map(|text| view! { <p>{text}</p> })}
                                                                    <label class="draft">
                                                                        <span class="draft-label">"Edit it here if you like."</span>
                                                                        <textarea
                                                                            rows="10"
                                                                            prop:value=current_text
                                                                            on:input=move |ev| {
                                                                                let value = event_target_value(&ev);
                                                                                set_edits.update(|edits| {
                                                                                    edits.insert(edit_key.clone(), value);
                                                                                });
                                                                            }
                                                                        ></textarea>
                                                                    </label>
                                                                    {move || has_gaps_note().then(|| view! {
                                                                        <p class="gap-note">"Fill in the [CHECK] bits before it can be approved."</p>
                                                                    })}
                                                                    <button
                                                                        class="send"
                                                                        class:ticked=is_ticked
                                                                        disabled=has_gaps
                                                                        on:click=move |_| toggle_approved(toggle_key.clone(), entry.clone())
                                                                    >{move || if is_ticked_label() { "✓ Approved" } else { "Approve" }}</button>
                                                                    {link.clone().map(|url| view! {
                                                                        <a href=url target="_blank" rel="noopener noreferrer">"Open in Gmail"</a>
                                                                    })}
                                                                    <button
                                                                        class="done"
                                                                        on:click=move |_| {
                                                                            set_ticked.update(|list| {
                                                                                list.remove(&done_key);
                                                                            });
                                                                            if from_requests {
                                                                                act("done", String::from(REQUESTS_AGENT), done_key.clone());
                                                                            }
                                                                        }
                                                                    >{if from_requests { "Remove" } else { "Back to queue" }}</button>
                                                                </div>
                                                            }
                                                        })}
                                                    </li>
                                                }
                                            }).collect_view()}
                                        </ul>

                                        // The big send button
                                        <button
                                            class="send send-all"
                                            disabled=move || ready() == 0 || batch_sending.get()
                                            on:click=send_all
                                        >
                                            {move || match (batch_sending.get(), ready()) {
                                                (true, _) => String::from("Sending..."),
                                                (false, 0) => String::from("Approve a draft to send it"),
                                                (false, 1) => String::from("Send 1 approved email now"),
                                                (false, n) => format!("Send {n} approved emails now"),
                                            }}
                                        </button>
                                    }.into_any()
                                }}
                            }
                        })}

                        <h2 class="queue-title">"Recent requests"</h2>
                        {move || requests_view(requests.get())}
                    </section>
                })}

                // ===== WORK / HOME PAGE =====
                <div class="queue-page" class:hidden=move || on_requests.get()>
                    {move || load_error().map(|message| view! { <p class="load-error">{message}</p> })}

                    // Briefs: all of them, or just the tapped agent's
                    {move || all_agents()
                        .into_iter()
                        .filter(|agent| agent.mode == mode.get())
                        .filter(|agent| match selected.get() {
                            Some(name) => agent.name == name,
                            None => !agent.brief_only_when_selected,
                        })
                        .filter_map(|agent| {
                            let (ran, _) = last_ran(&agent);
                            agent.brief.map(|brief| brief_view(agent.name, ran, brief))
                        })
                        .collect_view()}

                    // Add a bill (only when the Bills tile is tapped)
                    {move || (mode.get() == Mode::Home && selected.get().as_deref() == Some(BILLS_AGENT)).then(|| view! {
                        <section class="add-bill" class:open=move || bill_open.get()>
                            <button class="add-bill-toggle" on:click=move |_| set_bill_open.update(|open| *open = !*open)>
                                {move || if bill_open.get() { "Close" } else { "+ Add a bill" }}
                            </button>
                            {move || bill_open.get().then(|| view! {
                                <div class="bill-form">
                                    <input
                                        type="text"
                                        placeholder="Name, e.g. Spotify"
                                        prop:value=move || bill_name.get()
                                        on:input=move |ev| set_bill_name.set(event_target_value(&ev))
                                    />
                                    <input
                                        type="text"
                                        inputmode="decimal"
                                        placeholder="Amount, e.g. 11.99"
                                        prop:value=move || bill_amount.get()
                                        on:input=move |ev| set_bill_amount.set(event_target_value(&ev))
                                    />
                                    <input
                                        type="date"
                                        prop:value=move || bill_due.get()
                                        on:input=move |ev| set_bill_due.set(event_target_value(&ev))
                                    />
                                    <div class="kinds">
                                        {BILL_OFTEN.iter().map(|often| {
                                            let often = *often;
                                            view! {
                                                <button
                                                    class:active=move || bill_often.get() == often
                                                    on:click=move |_| set_bill_often.set(String::from(often))
                                                >{often}</button>
                                            }
                                        }).collect_view()}
                                    </div>
                                    <button class="send" disabled=move || bill_saving.get() on:click=submit_bill>
                                        {move || if bill_saving.get() { "Saving..." } else { "Save bill" }}
                                    </button>
                                    {move || bill_note.get().map(|message| view! { <p class="notice">{message}</p> })}
                                </div>
                            })}
                        </section>
                    })}

                    {move || notice.get().map(|message| view! { <p class="notice">{message}</p> })}

                    // Waiting for your OK
                    <h2 class="queue-title">"Waiting for your OK"</h2>
                    {move || {
                        let waiting: Vec<(String, String, Item)> = all_agents()
                            .into_iter()
                            .filter(|agent| agent.mode == mode.get())
                            .filter(|agent| selected.get().is_none_or(|name| agent.name == name))
                            .flat_map(|agent| {
                                let name = agent.name.clone();
                                agent.items.into_iter().map(move |item| (item_key(&name, &item), name.clone(), item))
                            })
                            .collect();

                        if waiting.is_empty() {
                            return view! { <p class="all-clear">"All clear. Nothing here needs you."</p> }.into_any();
                        }

                        view! {
                            <ul class="queue">
                                {waiting.into_iter().map(|(key, agent_name, item)| {
                                    let click_key = key.clone();
                                    let open_key = key.clone();
                                    let body = item.body.clone();
                                    let link = item.link.clone().filter(|url| url.starts_with("https://"));
                                    let draft = item.draft.clone().zip(item.draft_id.clone());
                                    let is_open = move || open.get() == Some(open_key.clone());
                                    let is_open_class = is_open.clone();
                                    view! {
                                        <li class="queue-item" class:open=is_open_class>
                                            // The row you tap to open an item
                                            <button
                                                class="queue-head"
                                                on:click=move |_| set_open.update(|current| {
                                                    *current = if current.as_ref() == Some(&click_key) { None } else { Some(click_key.clone()) };
                                                })
                                            >
                                                <span class="queue-text">
                                                    <strong>{item.title}</strong>
                                                    <span>{agent_name.clone()} ", " {item.detail}</span>
                                                </span>
                                                {item.tag.map(|tag| view! { <span class="tag">{tag}</span> })}
                                            </button>

                                            // The opened item: details, draft, Approve, Open it, Done
                                            {move || is_open().then(|| {
                                                let done_key = key.clone();
                                                let done_agent = agent_name.clone();
                                                view! {
                                                    <div class="more">
                                                        {body.clone().map(|text| view! { <p>{text}</p> })}
                                                        {draft.clone().map(|(original, draft_id)| {
                                                            let read_key = key.clone();
                                                            let edit_key = key.clone();
                                                            let approve_key = key.clone();
                                                            let start = original.clone();
                                                            let entry = Ticked { agent: agent_name.clone(), draft_id, original };
                                                            let current_text = move || edits.get().get(&read_key).cloned().unwrap_or_else(|| start.clone());
                                                            let current_check = current_text.clone();
                                                            let has_gaps = move || current_check().contains("[CHECK");
                                                            let has_gaps_note = has_gaps.clone();
                                                            view! {
                                                                <label class="draft">
                                                                    <span class="draft-label">"Draft reply. Edit it here if you like."</span>
                                                                    <textarea
                                                                        rows="7"
                                                                        prop:value=current_text
                                                                        on:input=move |ev| {
                                                                            let value = event_target_value(&ev);
                                                                            set_edits.update(|edits| {
                                                                                edits.insert(edit_key.clone(), value);
                                                                            });
                                                                        }
                                                                    ></textarea>
                                                                </label>
                                                                {move || has_gaps_note().then(|| view! {
                                                                    <p class="gap-note">"Fill in the [CHECK] bits before it can be sent."</p>
                                                                })}
                                                                <button
                                                                    class="send"
                                                                    disabled=has_gaps
                                                                    on:click=move |_| {
                                                                        set_ticked.update(|list| {
                                                                            list.insert(approve_key.clone(), entry.clone());
                                                                        });
                                                                        set_open.set(None);
                                                                        set_notice.set(Some(String::from("Approved. Send it from Requests, under Email.")));
                                                                    }
                                                                >"Approve"</button>
                                                            }
                                                        })}
                                                        {link.clone().map(|url| view! {
                                                            <a href=url target="_blank" rel="noopener noreferrer">"Open it"</a>
                                                        })}
                                                        <button class="done" on:click=move |_| act("done", done_agent.clone(), done_key.clone())>"Done"</button>
                                                    </div>
                                                }
                                            })}
                                        </li>
                                    }
                                }).collect_view()}
                            </ul>
                        }.into_any()
                    }}

                    // "17 marked done on this device. Show them again"
                    {move || (!done.get().is_empty()).then(|| view! {
                        <p class="done-note">
                            {move || done.get().len()} " marked done on this device. "
                            <button on:click=clear_done>"Show them again"</button>
                        </p>
                    })}
                </div>
            </main>
        </div>
    }
}

// ---------------------------------------------------------------------
// 8. START
// ---------------------------------------------------------------------
fn main() {
    leptos::mount::mount_to_body(App);
}