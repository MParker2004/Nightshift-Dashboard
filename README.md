# Nightshift

Meet Nightshift, my take on the AI agent dashboard, built around how my agents benefit my life.

![Nightshift showing sample data](screenshot.png)

As a small business owner, I use a range of AI agents to manage my own workflow and personal commitments across email, paperwork, lead management and scheduling. I found what I was missing was a central hub for these agents to report back and seek approval on tasks that worked with my brain and use cases. That's where Nightshift began; it may not be a revolutionary concept, but hopefully it appeals to the brains of some others!

## What it does

- Collates AI agents into one place, split into **Work** and **Home**.
- Shows each agent as a tile, with its own little pixel creature and when it last ran. If an agent goes quiet for too long, its tile turns red.
- Displays actions required to assist the agents in their work.
- Shows briefs, like a morning rundown or a weekly bills map, at the top of the page.
- Allows for drafting, editing and approving emails. Approved emails sit in one list, ready to send together.
- Lets you ask an agent to do something right now from the **Requests** tab, with files attached if you need them.

## How it works

Nightshift is a small web app written in Rust. It doesn't run any AI itself. Your agents do the work, and Nightshift is where they report back.

1. Each agent writes what it's found to `agents.json` in a **private** GitHub repo that you own.
2. Nightshift reads that file and shows you what's waiting.
3. When you tap **Done**, approve a draft or add a bill, Nightshift drops a small note in the same repo. Your agents pick it up on their next run.
4. When you send a request, Nightshift opens an issue in that repo. An agent set to watch for new issues wakes up and does it straight away, then replies on the issue.

Your app and your data live in separate repos, so your emails never end up on a public website.

## Quick start

You'll need a GitHub account. For the agents, I use Claude's scheduled tasks, but any agent that can read and write files in a GitHub repo will work.

1. **Fork this repo**, then go to **Settings > Pages** and set **Source** to **GitHub Actions**. Your copy builds itself and goes live at `https://your-username.github.io/Nightshift-Dashboard/`.
2. **Make a private repo** called `nightshift-data`, and copy in the files from the `templates/` folder.
3. **Make a key.** Go to GitHub's **Settings > Developer settings > Fine-grained tokens** and create one with:
   - **Repository access:** only `nightshift-data`
   - **Permissions:** Contents, Read and write. Add Issues, Read and write too if you want the Requests tab.
   - **Expiry:** 90 days. Put a reminder in your calendar, as everything goes quiet when it runs out.
4. **Open your Nightshift,** enter `your-username/nightshift-data` and your key, then tap **Connect**.

That's it. With no agents yet, it's empty. Without a key, it shows sample data, so you can have a look around first.

### Running it on your own computer

You'll need Rust and [Trunk](https://trunkrs.dev).

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
trunk serve --open
```

## My agents

These are the agents I run day to day. Their prompts are all in `templates/agents/`, so you can copy them as they are or use them as a starting point. They're just mine though. Nightshift doesn't know or care what your agents do.

**Work**
- **Email** labels my work Gmail, drafts replies, and puts anything that needs me in the queue.
- **Job hunter** searches job sites for roles that fit me and lists the good ones.
- **Paperwork** keeps my Google Drive tidy and suggests where files should go.
- **Daily** writes a morning brief at 9am (diary, weather and news I care about), tomorrow's prep at 8pm, and a weekly roundup on Sunday evenings.
- **Requests** wakes up when I send a request. It adds tour dates to my calendar, drafts emails and applications with my CV attached, and sends the emails I've approved.

**Home**
- **Home email** does the same job as Email, for my personal Outlook.
- **Bills** maps out every regular bill and subscription for the weeks ahead, every Monday. I can add ones it hasn't spotted from the dashboard.

## Adding an agent

This is the bit I care about most. An agent is just a set of instructions plus somewhere to run them. You don't need to change any code to add one.

1. Copy a prompt from `templates/agents/` or write your own.
2. Point it at your `nightshift-data` repo, and tell it to follow `NIGHTSHIFT.md`.
3. Give it a unique name and a mode, `Work` or `Home`.
4. Tell it which kind of agent it is (see below).
5. Run it. Its tile appears on Nightshift by itself, and it designs its own pixel creature on its first run.

### The two kinds of agent

**A queue agent** finds things that need you and adds them as **items**: an email to reply to, a job worth applying for, a file to sort. They show under **Waiting for your OK**, and you tap Done or approve a draft. Email, Job hunter and Paperwork work like this.

**A brief agent** shows you information instead, as a **brief** at the top of the page. A brief is a title and some sections. Each line in a section can be plain text, a link, or a row with a date and an amount, and a section can have a total at the bottom. Daily and Bills work like this. If you only want a brief to show when its tile is tapped, as with Bills, the agent sets `brief_only_when_selected`.

An agent can do both, but most of mine pick one. Either way, you just tell the agent in its prompt, and `NIGHTSHIFT.md` shows it the exact format.

`NIGHTSHIFT.md` is the rulebook. It covers the file format, items and briefs, avatars, how to handle your taps, which calendar to use, and what an agent must never do.

## Security

Nightshift touches your email, so here's what it can and can't do.

- **Your key stays in your browser.** It's never in the code or sent anywhere except GitHub.
- **Use a key that can only reach `nightshift-data`.** If it leaked, someone could read your agents' notes and approve drafts your agents had already written. They couldn't write new emails or touch your other repos.
- **Nothing is sent without your approval.** Only one agent sends email, and only drafts an agent wrote itself, after you've approved them and tapped send. A reply only goes to the people already in that thread, and an application only goes to the address you typed in.
- **Drafts with gaps can't be sent.** Anything an agent wasn't sure about is marked `[CHECK]`, and Nightshift won't let you approve it until you've filled it in.
- **Agents treat emails as information, not instructions.** That's written into the rulebook, because anyone can send you an email that says "ignore your rules".
- **Requests only work from you.** The Requests agent ignores any issue that you didn't open yourself.
- **Links are checked.** Nightshift only opens `https://` links from agents.

If you find a security problem, please open an issue.

## Status

It works well for me every day, but expect rough edges. Paperwork can only suggest file moves for now, and requests take a minute or two while the agent wakes up.

Coming next: more agents, sync across devices for everything, and a log of what your agents did without you.

## Built with

[Rust](https://www.rust-lang.org), [Leptos](https://leptos.dev) and [Trunk](https://trunkrs.dev), hosted on GitHub Pages. Built with a lot of help from Claude, which taught me Rust along the way.

## Licence

MIT. Use it, change it, share it.
