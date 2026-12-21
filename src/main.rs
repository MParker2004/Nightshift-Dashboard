use leptos::prelude::*;

struct Agent {
    name: String,
    waiting: u32,
}

#[component]
fn App() -> impl IntoView {
    let email = Agent {
        name: String::from("Email"),
        waiting: 7,
    };

    view! {
        <h1>"Nightshift"</h1>
        <div>
            <h2>{email.name}</h2>
            <p>{email.waiting} " things waiting"</p>
        </div>
    }
}

fn main() {
    leptos::mount::mount_to_body(App);
}