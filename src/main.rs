use leptos::prelude::*;
use gloo_storage::{LocalStorage, Storage};
use serde::Deserialize;
use std::collections::HashSet;

const DATA_REPO: &str = "YOUR-USERNAME/nightshift-data";
const TOKEN_KEY: &str = "nightshift-token";
const DONE_KEY: &str = "nightshift-done";

#[derive(Clone, Copy, PartialEq, Deserialize)]
enum Mode {
    Work,
    Home,
}

#[derive(Clone, Deserialize)]
struct Item {
    title: String,
    detail: String,
    tag: Option<String>,
    body: Option<String>,
    link: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Agent {
    name: String,
    mode: Mode,
    #[serde(default)]
    items: Vec<Item>,
}

async fn load_agents(token: Option<String>) -> Result<Vec<Agent>, String> {
    let request = match token {
        Some(token) => gloo_net::http::Request::get(&format!(
            "https://api.github.com/repos/{DATA_REPO}/contents/agents.json"
        ))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github.raw+json"),
        None => gloo_net::http::Request::get("agents.json"),
    };
    let response = request
        .send()
        .await
        .map_err(|_| String::from("Couldn't reach GitHub. Check your connection."))?;
    match response.status() {
        200 => {}
        401 => return Err(String::from("Your key was refused. It may have expired, so make a new one.")),
        404 => return Err(format!("Couldn't find agents.json in {DATA_REPO}. Check the repo name, and that your key can read it.")),
        code => return Err(format!("GitHub said no (error {code}).")),
    }
    response
        .json::<Vec<Agent>>()
        .await
        .map_err(|error| format!("agents.json has a mistake in it, so it couldn't be read: {error}"))
}

fn agent_count(agent: &Agent) -> usize {
    agent.items.len()
}

fn item_key(agent_name: &str, item: &Item) -> String {
    format!("{agent_name}|{}|{}", item.title, item.detail)
}

fn save_done(done: &HashSet<String>) {
    let list: Vec<&String> = done.iter().collect();
    let _ = LocalStorage::set(DONE_KEY, list);
}

#[component]
fn App() -> impl IntoView {
    let (token, set_token) = signal(LocalStorage::get::<String>(TOKEN_KEY).ok());
    let (draft, set_draft) = signal(String::new());
    let agents = LocalResource::new(move || load_agents(token.get()));
    let (mode, set_mode) = signal(Mode::Work);
    let (selected, set_selected) = signal(None::<String>);
    let (open, set_open) = signal(None::<String>);

    let (done, set_done) = signal(
        LocalStorage::get::<Vec<String>>(DONE_KEY)
            .unwrap_or_default()
            .into_iter()
            .collect::<HashSet<String>>(),
    );

    let load_error = move || match agents.get() {
        Some(Err(message)) => Some(message),
        _ => None,
    };

    let all_agents = move || {
        let done = done.get();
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

    let mark_done = move |key: String| {
        set_done.update(|done| {
            done.insert(key);
            save_done(done);
        });
        set_open.set(None);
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
        set_mode.set(new_mode);
        set_selected.set(None);
        set_open.set(None);
    };

    let save_token = move |_| {
        let value = draft.get().trim().to_string();
        if value.is_empty() {
            return;
        }
        let _ = LocalStorage::set(TOKEN_KEY, &value);
        set_token.set(Some(value));
        set_draft.set(String::new());
    };

    let forget_token = move |_| {
        LocalStorage::delete(TOKEN_KEY);
        set_token.set(None);
    };

    view! {
        <div class="app" class:home=move || mode.get() == Mode::Home>
            <header>
                <nav>
                    <button
                        class:active=move || mode.get() == Mode::Work
                        on:click=move |_| pick_mode(Mode::Work)
                    >"Work " <span>{move || total(Mode::Work)}</span></button>
                    <button
                        class:active=move || mode.get() == Mode::Home
                        on:click=move |_| pick_mode(Mode::Home)
                    >"Home " <span>{move || total(Mode::Home)}</span></button>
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
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                </div>
                {move || if token.get().is_some() {
                    view! {
                        <p class="status">
                            "Private data connected "
                            <button on:click=forget_token>"Forget key"</button>
                        </p>
                    }
                    .into_any()
                } else {
                    view! {
                        <div class="connect">
                            <p>"Showing sample data."</p>
                            <input
                                type="password"
                                placeholder="Paste your read-only key"
                                prop:value=move || draft.get()
                                on:input=move |ev| set_draft.set(event_target_value(&ev))
                            />
                            <button on:click=save_token>"Connect"</button>
                        </div>
                    }
                    .into_any()
                }}
            </header>
            <main>
                {move || load_error().map(|message| view! { <p class="load-error">{message}</p> })}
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
                                                view! {
                                                    <div class="more">
                                                        {body.map(|text| view! { <p>{text}</p> })}
                                                        {link.map(|url| view! {
                                                            <a href=url target="_blank" rel="noopener noreferrer">"Open it"</a>
                                                        })}
                                                        <button class="done" on:click=move |_| mark_done(done_id.clone())>"Done"</button>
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
            </main>
        </div>
    }
}

fn main() {
    leptos::mount::mount_to_body(App);
}