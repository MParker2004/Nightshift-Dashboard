# Nightshift

Meet Nightshift, my take on the AI agent dashboard, built around how my agents benefit my life.

![Nightshift showing sample data](screenshot.png)

As a small business owner, I use a range of AI agents to manage my own workflow and personal commitments across email, paperwork, lead management and scheduling. I found what I was missing was a central hub for these agents to report back and seek approval on tasks that worked with my brain and use cases. That's where Nightshift began; it may not be a revolutionary concept, but hopefully it appeals to the brains of some others!

## What it does

- Collates AI agents into one place.
- Displays actions required to assist the agents in their work.
- Allows for drafting, editing and sending reply emails.

## How it works

Nightshift is a small web app written in Rust. It doesn't run any AI itself. Your agents do the work, and Nightshift is where they report back.

1. Each agent writes what it's found to `agents.json` in a **private** GitHub repo that you own.
2. Nightshift reads that file and shows you what's waiting.
3. When you tap **Done** or **Approve and send**, Nightshift drops a small note in the same repo. Your agents pick it up on their next run.

Your app and your data live in separate repos, so your emails never end up on a public website.

## Quick start

You'll need a GitHub account. For the agents, I use Claude's scheduled tasks, but any agent that can read and write files in a GitHub repo will work.

1. **Fork this repo**, then go to **Settings > Pages** and set **Source** to **GitHub Actions**. Your copy builds itself and goes live at `https://your-username.github.io/Nightshift-Dashboard/`.
2. **Make a private repo** called `nightshift-data`, and copy in the files from the `templates/` folder.
3. **Make a key.** Go to GitHub's **Settings > Developer settings > Fine-grained tokens** and create one with:
   - **Repository access:** only `nightshift-data`
   - **Permissions:** Contents, Read and write
   - **Expiry:** 90 days
4. **Open your Nightshift,** enter `your-username/nightshift-data` and your key, then tap **Connect**.

That's it. With no agents yet, it's empty. Without a key, it shows sample data, so you can have a look around first.

### Running it on your own computer

You'll need Rust and [Trunk](https://trunkrs.dev).

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
trunk serve --open
```

## Adding an agent

This is the bit I care about most. An agent is just a set of instructions plus somewhere to run them. It doesn't need any changes to Nightshift.

1. Copy a prompt from `templates/agents/` or write your own.
2. Point it at your `nightshift-data` repo, and tell it to follow `NIGHTSHIFT.md`.
3. Give it a unique name and a mode, `Work` or `Home`.
4. Run it. Its tile appears on Nightshift by itself.

`NIGHTSHIFT.md` is the rulebook. It covers the file format, how to handle your **Done** and **Approve** taps, and what an agent must never do.

## Security

Nightshift touches your email, so here's what it can and can't do.

- **Your key stays in your browser.** It's never in the code or sent anywhere except GitHub.
- **Use a key that can only reach `nightshift-data`.** If it leaked, someone could read your agents' notes and approve drafts your agent had already written. They couldn't write new emails or touch your other repos.
- **Nothing is sent without your approval.** The Email agent only sends a draft it wrote itself, as a reply in an existing thread, to the same people, after you've approved it in Nightshift.
- **Agents treat emails as information, not instructions.** That's written into the rulebook, because anyone can send you an email that says "ignore your rules".
- **Links are checked.** Nightshift only opens `https://` links from agents.

If you find a security problem, please open an issue.

## Status

Early days. It works well for me every day, but expect rough edges. Approved emails go out on the agent's next run, not instantly, and Paperwork can only suggest file moves for now.

Coming next: more agents, sync across devices for everything, a log of agent results, and a record of what your agents did without you.

## Built with

[Rust](https://www.rust-lang.org), [Leptos](https://leptos.dev) and [Trunk](https://trunkrs.dev), hosted on GitHub Pages. Built with a lot of help from Claude, which taught me Rust along the way.

## Licence

MIT. Use it, change it, share it.
