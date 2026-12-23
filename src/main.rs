use leptos::prelude::*;
use gloo_storage::{LocalStorage, Storage};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const TOKEN_KEY: &str = "nightshift-token";
const REPO_KEY: &str = "nightshift-repo";
const DONE_KEY: &str = "nightshift-done";

#[derive(Clone, Copy, PartialEq, Deserialize)]
enum Mode {
    Work,
    Home,
}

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

#[derive(Serialize)]
struct Action {
    kind: String,
    agent: String,
    item: String,
    draft_id: Option<String>,
    text: Option<String>,
    at: String,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Line {
    Text(String),
    Linked { text: String, link: String },
}

#[derive(Clone, Deserialize)]
struct Section {
    heading: String,
    #[serde(default)]
    lines: Vec<Line>,
}

#[derive(Clone, Deserialize)]
struct Brief {
    title: String,
    #[serde(default)]
    sections: Vec<Section>,
}

#[derive(Clone, Deserialize)]
struct Agent {
    name: String,
    mode: Mode,
    updated: Option<String>,
    expect_every_hours: Option<f64>,
    brief: Option<Brief>,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Clone, Deserialize)]
struct Request {
    number: u64,
    title: String,
    state: String,
    html_url: String,
}

const REQUEST_KINDS: [&str; 3] = ["Calendar", "Email", "Other"];
const MAX_IMAGES: usize = 5;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

#[derive(Clone)]
struct Attachment {
    name: String,
    bytes: Vec<u8>,
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let trimmed = cleaned.trim_start_matches('.').chars().take(60).collect::<String>();
    if trimmed.is_empty() { String::from("image") } else { trimmed }
}

#[derive(Clone, PartialEq)]
struct Connection {
    repo: String,
    token: String,
}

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

async fn load_file<T: serde::de::DeserializeOwned>(connection: Option<Connection>, file: &str) -> Result<T, String> {
    let request = match &connection {
        Some(Connection { repo, token }) => gloo_net::http::Request::get(&format!(
            "https://api.github.com/repos/{repo}/contents/{file}"
        ))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github.raw+json"),
        None => gloo_net::http::Request::get(file),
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

async fn load_agents(connection: Option<Connection>) -> Result<Vec<Agent>, String> {
    load_file(connection, "agents.json").await
}

async fn load_done(connection: Option<Connection>) -> Vec<String> {
    load_file(connection, "done.json").await.unwrap_or_default()
}

async fn send_action(connection: Connection, action: Action) -> Result<(), String> {
    let Connection { repo, token } = connection;
    let json = serde_json::to_string(&action).map_err(|_| String::from("Couldn't build the request."))?;
    let content = base64::engine::general_purpose::STANDARD.encode(json);
    let stamp = js_sys::Date::now() as u64;
    let suffix = (js_sys::Math::random() * 1_000_000.0) as u64;
    let url = format!("https://api.github.com/repos/{repo}/contents/actions/{stamp}-{suffix}.json");
    let body = serde_json::json!({
        "message": format!("Nightshift: {} for {}", action.kind, action.agent),
        "content": content,
    });
    let response = gloo_net::http::Request::put(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .json(&body)
        .map_err(|_| String::from("Couldn't build the request."))?
        .send()
        .await
        .map_err(|_| String::from("Couldn't reach GitHub. Check your connection."))?;
    match response.status() {
        200 | 201 => Ok(()),
        401 => Err(String::from("Your key was refused. It may have expired.")),
        403 | 404 => Err(String::from("Your key can't write to the data repo. Make a key with Contents: Read and write.")),
        code => Err(format!("GitHub said no (error {code}).")),
    }
}

async fn load_requests(connection: Option<Connection>) -> Result<Vec<Request>, String> {
    let Some(Connection { repo, token }) = connection else {
        return Ok(Vec::new());
    };
    let response = gloo_net::http::Request::get(&format!(
        "https://api.github.com/repos/{repo}/issues?state=all&per_page=15"
    ))
    .header("Authorization", &format!("Bearer {token}"))
    .header("Accept", "application/vnd.github+json")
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

async fn upload_image(connection: &Connection, path: &str, bytes: &[u8]) -> Result<(), String> {
    let Connection { repo, token } = connection;
    let content = base64::engine::general_purpose::STANDARD.encode(bytes);
    let body = serde_json::json!({
        "message": "Nightshift: image for a request",
        "content": content,
    });
    let response = gloo_net::http::Request::put(&format!("https://api.github.com/repos/{repo}/contents/{path}"))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .json(&body)
        .map_err(|_| String::from("Couldn't build the upload."))?
        .send()
        .await
        .map_err(|_| String::from("Couldn't upload an image. Check your connection."))?;
    match response.status() {
        200 | 201 => Ok(()),
        413 | 422 => Err(String::from("An image was too big to upload.")),
        code => Err(format!("An image couldn't be uploaded (error {code}).")),
    }
}

async fn send_request(connection: Connection, kind: String, text: String, images: Vec<Attachment>) -> Result<(), String> {
    let stamp = js_sys::Date::now() as u64;
    let mut paths = Vec::new();
    for (number, image) in images.iter().enumerate() {
        let path = format!("uploads/{stamp}-{number}-{}", safe_name(&image.name));
        upload_image(&connection, &path, &image.bytes).await?;
        paths.push(path);
    }
    let Connection { repo, token } = connection;
    let first_line: String = text.lines().next().unwrap_or("").chars().take(60).collect();
    let mut full_text = text;
    if !paths.is_empty() {
        full_text.push_str("\n\nAttached images (in this repo):");
        for path in &paths {
            full_text.push_str(&format!("\n- {path}"));
        }
    }
    let body = serde_json::json!({
        "title": format!("Request: {kind}: {first_line}"),
        "body": full_text,
    });
    let response = gloo_net::http::Request::post(&format!("https://api.github.com/repos/{repo}/issues"))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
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

fn agent_count(agent: &Agent) -> usize {
    agent.items.len()
}

fn item_key(agent_name: &str, item: &Item) -> String {
    match &item.id {
        Some(id) => format!("{agent_name}|{id}"),
        None => format!("{agent_name}|{}|{}", item.title, item.detail),
    }
}

fn save_done(done: &HashSet<String>) {
    let list: Vec<&String> = done.iter().collect();
    let _ = LocalStorage::set(DONE_KEY, list);
}

#[component]
fn App() -> impl IntoView {
    let (token, set_token) = signal(LocalStorage::get::<String>(TOKEN_KEY).ok());
    let (repo, set_repo) = signal(LocalStorage::get::<String>(REPO_KEY).ok());
    let (draft, set_draft) = signal(String::new());
    let (repo_draft, set_repo_draft) = signal(String::new());
    let (connect_error, set_connect_error) = signal(None::<String>);

    let connection = move || match (repo.get(), token.get()) {
        (Some(repo), Some(token)) => Some(Connection { repo, token }),
        _ => None,
    };

    let agents = LocalResource::new(move || load_agents(connection()));
    let (mode, set_mode) = signal(Mode::Work);
    let (selected, set_selected) = signal(None::<String>);
    let (open, set_open) = signal(None::<String>);

    let (done, set_done) = signal(
        LocalStorage::get::<Vec<String>>(DONE_KEY)
            .unwrap_or_default()
            .into_iter()
            .collect::<HashSet<String>>(),
    );

    let done_remote = LocalResource::new(move || load_done(connection()));
    let (notice, set_notice) = signal(None::<String>);
    let (edits, set_edits) = signal(HashMap::<String, String>::new());

    let (on_requests, set_on_requests) = signal(false);
    let (request_kind, set_request_kind) = signal(String::from(REQUEST_KINDS[0]));
    let (request_text, set_request_text) = signal(String::new());
    let (request_note, set_request_note) = signal(None::<String>);
    let (sending, set_sending) = signal(false);
    let (refresh, set_refresh) = signal(0u32);
    let (images, set_images) = signal(Vec::<Attachment>::new());

    let pick_images = move |ev: leptos::ev::Event| {
        use leptos::wasm_bindgen::JsCast;
        let Some(input) = ev.target().and_then(|target| target.dyn_into::<web_sys::HtmlInputElement>().ok()) else {
            return;
        };
        let Some(files) = input.files() else { return };
        for index in 0..files.length() {
            let Some(file) = files.get(index) else { continue };
            if images.get_untracked().len() + (index as usize) >= MAX_IMAGES {
                set_request_note.set(Some(format!("Up to {MAX_IMAGES} images per request.")));
                break;
            }
            if file.size() as usize > MAX_IMAGE_BYTES {
                set_request_note.set(Some(format!("{} is over 10 MB, so it was left out.", file.name())));
                continue;
            }
            let name = file.name();
            leptos::task::spawn_local(async move {
                let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await else {
                    set_request_note.set(Some(String::from("Couldn't read that image.")));
                    return;
                };
                let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
                set_images.update(|list| {
                    if list.len() < MAX_IMAGES {
                        list.push(Attachment { name, bytes });
                    }
                });
            });
        }
        input.set_value("");
    };
    let requests = LocalResource::new(move || {
        refresh.track();
        load_requests(connection())
    });

    let submit_request = move |_| {
        let text = request_text.get().trim().to_string();
        if text.is_empty() {
            set_request_note.set(Some(String::from("Write what you'd like done first.")));
            return;
        }
        let current = match (repo.get_untracked(), token.get_untracked()) {
            (Some(repo), Some(token)) => Connection { repo, token },
            _ => {
                set_request_note.set(Some(String::from("Connect your data repo to send requests.")));
                return;
            }
        };
        let kind = request_kind.get_untracked();
        let attached = images.get_untracked();
        set_sending.set(true);
        leptos::task::spawn_local(async move {
            match send_request(current, kind, text, attached).await {
                Ok(()) => {
                    set_request_text.set(String::new());
                    set_images.set(Vec::new());
                    set_request_note.set(Some(String::from("Sent. The agent will pick it up in a minute or two.")));
                    set_refresh.update(|n| *n += 1);
                }
                Err(message) => set_request_note.set(Some(message)),
            }
            set_sending.set(false);
        });
    };

    let load_error = move || match agents.get() {
        Some(Err(message)) => Some(message),
        _ => None,
    };

    let all_agents = move || {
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

    let hide = move |key: String| {
        set_done.update(|done| {
            done.insert(key);
            save_done(done);
        });
        set_open.set(None);
    };

    let act = move |kind: &'static str, agent: String, key: String, draft_id: Option<String>, text: Option<String>| {
        hide(key.clone());
        let current = match (repo.get_untracked(), token.get_untracked()) {
            (Some(repo), Some(token)) => Some(Connection { repo, token }),
            _ => None,
        };
        let Some(current) = current else {
            set_notice.set(Some(String::from("Ticked off on this device only, as you're on sample data.")));
            return;
        };
        let action = Action {
            kind: String::from(kind),
            agent,
            item: key,
            draft_id,
            text,
            at: String::from(js_sys::Date::new_0().to_iso_string()),
        };
        leptos::task::spawn_local(async move {
            match send_action(current, action).await {
                Ok(()) if kind == "send" => set_notice.set(Some(String::from("Approved. It'll be sent on the agent's next run."))),
                Ok(()) => set_notice.set(None),
                Err(message) => set_notice.set(Some(message)),
            }
        });
    };

    let clear_done = move |_| {
        set_done.set(HashSet::new());
        LocalStorage::delete(DONE_KEY);
    };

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

    let pick_mode = move |new_mode: Mode| {
        set_on_requests.set(false);
        set_mode.set(new_mode);
        set_selected.set(None);
        set_open.set(None);
    };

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

    view! {
        <div class="app" class:home=move || mode.get() == Mode::Home>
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
                </nav>
                <p class="brand">"Nightshift"</p>
                <h1>{headline}</h1>
                <div class="tiles">
                    {move || {
                        all_agents()
                            .into_iter()
                            .filter(|agent| agent.mode == mode.get())
                            .map(|agent| {
                                let count = agent_count(&agent);
                                let (ran, stale) = last_ran(&agent);
                                let name = agent.name.clone();
                                let check_name = agent.name.clone();
                                let is_selected = move || selected.get() == Some(check_name.clone());
                                view! {
                                    <button
                                        class="tile"
                                        class:active=is_selected
                                        on:click=move |_| {
                                            if selected.get() == Some(name.clone()) {
                                                set_selected.set(None);
                                            } else {
                                                set_selected.set(Some(name.clone()));
                                            }
                                        }
                                    >
                                        <span class="tile-count">{count}</span>
                                        <span class="tile-name">{agent.name}</span>
                                        <span class="tile-ran" class:stale=stale>{ran}</span>
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                </div>
                {move || match repo.get().filter(|_| token.get().is_some()) {
                    Some(name) => view! {
                        <p class="status">
                            "Connected to " {name} " "
                            <button on:click=disconnect>"Disconnect"</button>
                        </p>
                    }
                    .into_any(),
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
                    }
                    .into_any(),
                }}
            </header>
            <main>
                {move || on_requests.get().then(|| view! {
                    <section class="requests">
                        <h2 class="queue-title">"Ask an agent"</h2>
                        <div class="kinds">
                            {REQUEST_KINDS
                                .iter()
                                .map(|kind| {
                                    let kind = *kind;
                                    view! {
                                        <button
                                            class:active=move || request_kind.get() == kind
                                            on:click=move |_| set_request_kind.set(String::from(kind))
                                        >{kind}</button>
                                    }
                                })
                                .collect_view()}
                        </div>
                        <textarea
                            rows="6"
                            placeholder="e.g. Add the QUEENZ tour dates from the schedule in my Drive to my Work calendar"
                            prop:value=move || request_text.get()
                            on:input=move |ev| set_request_text.set(event_target_value(&ev))
                        ></textarea>
                        <div class="attach-row">
                            <label class="attach">
                                "Add images"
                                <input type="file" accept="image/*" multiple on:change=pick_images />
                            </label>
                            {move || images.get().into_iter().enumerate().map(|(index, image)| view! {
                                <span class="chip">
                                    {image.name}
                                    <button
                                        aria-label="Remove image"
                                        on:click=move |_| set_images.update(|list| {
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
                        <h2 class="queue-title">"Recent requests"</h2>
                        {move || match requests.get() {
                            None => view! { <p class="all-clear">"Loading..."</p> }.into_any(),
                            Some(Err(message)) => view! { <p class="load-error">{message}</p> }.into_any(),
                            Some(Ok(list)) if list.is_empty() => view! { <p class="all-clear">"No requests yet."</p> }.into_any(),
                            Some(Ok(list)) => view! {
                                <ul class="queue">
                                    {list
                                        .into_iter()
                                        .map(|request| {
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
                                        })
                                        .collect_view()}
                                </ul>
                            }
                            .into_any(),
                        }}
                    </section>
                })}
                <div class="queue-page" class:hidden=move || on_requests.get()>
                {move || load_error().map(|message| view! { <p class="load-error">{message}</p> })}
                {move || {
                    all_agents()
                        .into_iter()
                        .filter(|agent| agent.mode == mode.get())
                        .filter_map(|agent| {
                            let (ran, _) = last_ran(&agent);
                            agent.brief.map(|brief| (agent.name, ran, brief))
                        })
                        .map(|(name, ran, brief)| view! {
                            <section class="brief">
                                <p class="brief-meta">{name} ", " {ran.to_lowercase()}</p>
                                <h2 class="brief-title">{brief.title}</h2>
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
                                            }).collect_view()}
                                        </ul>
                                    </div>
                                }).collect_view()}
                            </section>
                        })
                        .collect_view()
                }}
                {move || notice.get().map(|message| view! { <p class="notice">{message}</p> })}
                <h2 class="queue-title">"Waiting for your OK"</h2>
                {move || {
                    let waiting: Vec<(String, String, Item)> = all_agents()
                        .into_iter()
                        .filter(|agent| agent.mode == mode.get())
                        .filter(|agent| match selected.get() {
                            Some(name) => agent.name == name,
                            None => true,
                        })
                        .flat_map(|agent| {
                            let name = agent.name.clone();
                            agent
                                .items
                                .into_iter()
                                .enumerate()
                                .map(move |(_, item)| (item_key(&name, &item), name.clone(), item))
                        })
                        .collect();

                    if waiting.is_empty() {
                        return view! { <p class="all-clear">"All clear. Nothing here needs you."</p> }.into_any();
                    }

                    view! {
                        <ul class="queue">
                            {waiting
                                .into_iter()
                                .map(|(id, agent_name, item)| {
                                    let click_id = id.clone();
                                    let done_id = id.clone();
                                    let item_agent = agent_name.clone();
                                    let draft = item.draft.clone();
                                    let draft_id = item.draft_id.clone();
                                    let is_open = move || open.get() == Some(id.clone());
                                    let is_open_too = is_open.clone();
                                    let body = item.body.clone();
                                    let link = item.link.clone().filter(|url| url.starts_with("https://"));
                                    view! {
                                        <li class="queue-item" class:open=is_open>
                                            <button
                                                class="queue-head"
                                                on:click=move |_| {
                                                    if open.get() == Some(click_id.clone()) {
                                                        set_open.set(None);
                                                    } else {
                                                        set_open.set(Some(click_id.clone()));
                                                    }
                                                }
                                            >
                                                <span class="queue-text">
                                                    <strong>{item.title}</strong>
                                                    <span>{agent_name} ", " {item.detail}</span>
                                                </span>
                                                {item.tag.map(|tag| view! { <span class="tag">{tag}</span> })}
                                            </button>
                                            {move || is_open_too().then(|| {
                                                let body = body.clone();
                                                let link = link.clone();
                                                let done_id = done_id.clone();
                                                let send_key = done_id.clone();
                                                let done_agent = item_agent.clone();
                                                let send_agent = item_agent.clone();
                                                let draft = draft.clone();
                                                let draft_id = draft_id.clone();
                                                view! {
                                                    <div class="more">
                                                        {body.map(|text| view! { <p>{text}</p> })}
                                                        {draft.map(|original| {
                                                            let edit_key = send_key.clone();
                                                            let read_key = send_key.clone();
                                                            let check_key = send_key.clone();
                                                            let start = original.clone();
                                                            let current = move || {
                                                                edits.get().get(&read_key).cloned().unwrap_or_else(|| start.clone())
                                                            };
                                                            let current_for_check = current.clone();
                                                            let current_for_send = current.clone();
                                                            let has_gaps = move || current_for_check().contains("[CHECK");
                                                            let has_gaps_note = has_gaps.clone();
                                                            let draft_id = draft_id.clone();
                                                            let send_agent = send_agent.clone();
                                                            let send_key = send_key.clone();
                                                            view! {
                                                                <label class="draft">
                                                                    <span class="draft-label">"Draft reply. Edit it here if you like."</span>
                                                                    <textarea
                                                                        rows="7"
                                                                        prop:value=current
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
                                                                {draft_id.map(|draft_id| view! {
                                                                    <button
                                                                        class="send"
                                                                        disabled=has_gaps
                                                                        on:click=move |_| {
                                                                            let text = current_for_send();
                                                                            set_edits.update(|edits| {
                                                                                edits.remove(&check_key);
                                                                            });
                                                                            act("send", send_agent.clone(), send_key.clone(), Some(draft_id.clone()), Some(text));
                                                                        }
                                                                    >"Approve and send"</button>
                                                                })}
                                                            }
                                                        })}
                                                        {link.map(|url| view! {
                                                            <a href=url target="_blank" rel="noopener noreferrer">"Open it"</a>
                                                        })}
                                                        <button class="done" on:click=move |_| act("done", done_agent.clone(), done_id.clone(), None, None)>"Done"</button>
                                                    </div>
                                                }
                                            })}
                                        </li>
                                    }
                                })
                                .collect_view()}
                        </ul>
                    }
                    .into_any()
                }}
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

fn main() {
    leptos::mount::mount_to_body(App);
}