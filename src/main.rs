use leptos::prelude::*;
use serde::Deserialize;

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

async fn load_agents() -> Vec<Agent> {
    let Ok(response) = gloo_net::http::Request::get("agents.json").send().await else {
        return Vec::new();
    };
    response.json().await.unwrap_or_default()
}

#[component]
fn App() -> impl IntoView {
    let agents = LocalResource::new(load_agents);
    let (mode, set_mode) = signal(Mode::Work);

    view! {
        <div class="app" class:home=move || mode.get() == Mode::Home>
            <header>
                <h1>"Nightshift"</h1>
                <h2>"Showing: " {move || if mode.get() == Mode::Work { "Work" } else { "Home" }} " mode"</h2>
                <nav>
                    <button
                        class:active=move || mode.get() == Mode::Work
                        on:click=move |_| set_mode.set(Mode::Work)
                    >"Work"</button>
                    <button
                        class:active=move || mode.get() == Mode::Home
                        on:click=move |_| set_mode.set(Mode::Home)
                    >"Home"</button>
                </nav>
            </header>
            <main class="grid">
                {move || match agents.get() {
                    None => view! { <p>"Loading agents..."</p> }.into_any(),
                    Some(list) => list
                        .into_iter()
                        .filter(|agent| agent.mode == mode.get())
                        .map(|agent| {
                            let count = agent.items.len();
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