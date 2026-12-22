use leptos::prelude::*;
use gloo_storage::{LocalStorage, Storage};
use serde::Deserialize;

const DATA_REPO: &str = "MParker2004/nightshift-data";
const TOKEN_KEY: &str = "nightshift-token";

#[derive(Clone, Copy, PartialEq, Deserialize)]
enum Mode {
    Work,
    Home,
}

#[derive(Clone, Deserialize)]
struct Item {
    title: String,
    detail: String,
}

#[derive(Clone, Deserialize)]
struct Agent {
    name: String,
    mode: Mode,
    #[serde(default)]
    items: Vec<Item>,
}

async fn load_agents(token: Option<String>) -> Vec<Agent> {
    let request = match token {
        Some(token) => gloo_net::http::Request::get(&format!(
            "https://api.github.com/repos/{DATA_REPO}/contents/agents.json"
        ))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github.raw+json"),
        None => gloo_net::http::Request::get("agents.json"),
    };
    let Ok(response) = request.send().await else {
        return Vec::new();
    };
    if !response.ok() {
        return Vec::new();
    }
    response.json().await.unwrap_or_default()
}

fn agent_count(agent: &Agent) -> usize {
    agent.items.len()
}

#[component]
fn App() -> impl IntoView {
    let (token, set_token) = signal(LocalStorage::get::<String>(TOKEN_KEY).ok());
    let (draft, set_draft) = signal(String::new());
    let agents = LocalResource::new(move || load_agents(token.get()));
    let (mode, set_mode) = signal(Mode::Work);
    let (selected, set_selected) = signal(None::<String>);

    let all_agents = move || agents.get().unwrap_or_default();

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
            <main class="grid">
                {move || match agents.get() {
                    None => view! { <p>"Loading agents..."</p> }.into_any(),
                    Some(list) => list
                        .into_iter()
                        .filter(|agent| agent.mode == mode.get())
                        .filter(|agent| match selected.get() {
                            Some(name) => agent.name == name,
                            None => true,
                        })
                        .map(|agent| {
                            let count = agent_count(&agent);
                            let word = if count == 1 { "thing" } else { "things" };
                            view! {
                                <div class="card">
                                    <span class="count">{count}</span>
                                    <h3>{agent.name}</h3>
                                    <p>{word} " waiting"</p>
                                    {if count == 0 {
                                        view! { <p class="clear">"All clear"</p> }.into_any()
                                    } else {
                                        view! {
                                            <ul class="items">
                                                {agent
                                                    .items
                                                    .into_iter()
                                                    .map(|item| view! {
                                                        <li>
                                                            <strong>{item.title}</strong>
                                                            <span>{item.detail}</span>
                                                        </li>
                                                    })
                                                    .collect_view()}
                                            </ul>
                                        }
                                        .into_any()
                                    }}
                                </div>
                            }
                        })
                        .collect_view()
                        .into_any(),
                }}
            </main>
        </div>
    }
}

fn main() {
    leptos::mount::mount_to_body(App);
}