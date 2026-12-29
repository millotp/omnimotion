# Rules for every project

Copied from `millotdotapp/shared/AGENTS.md` by `mise run shared` there: edit it there, not here. The project's own
`AGENTS.md` or `CLAUDE.md` adds to this, and wins when they disagree.

## The request

- Do what the message asks, and nothing beside it. Ask before a refactor nobody requested.
- The latest message wins. When the same complaint comes back, the last fix missed it: look again before editing.
- When he asks what could be better, answer with a short numbered list and wait.
- Answer briefly, in plain words, with the result first. Say what was not checked.

## Git and files

- Commit, push, deploy or rewrite history only when the message asks for it.
- Other sessions may be editing the same checkout. Read `git status` first, keep to your own changes, and leave the
  others out of a commit. Never stash, reset, restore or clean what you did not write.
- Deleting waits for his approval on this computer, so a command that deletes stops the work. Leave deletions for the
  very end, in one command, and only what the task replaces or created.
- Never print or commit a secret: `.env`, password hashes, tokens, personal data.

## Commands and tools

- Every command goes through [mise](https://mise.jdx.dev): `mise tasks` lists them. The names are the same everywhere:
  `setup`, `dev`, `build`, `test`, `lint`, `fmt`, `check`, `deploy`. A new command is a task in `mise.toml`.
- Run `mise run check`, or the faster check the project names, before saying a change is done. Skip slow builds that
  the change cannot affect.
- JavaScript and TypeScript: the Node and Yarn of `mise.toml`, oxlint with the rules of `oxlint.shared.json`. Python:
  ruff. Shell: shellcheck. Rust: clippy and rustfmt. No other linter or package manager.
- A version changes in every project at once. Yarn refuses packages less than a day old: take the version before.

## Ports

- Every port we choose is between 4000 and 7000 and ends with 0. Each project has a range of 100 and takes its ports only
  there: `x00` the page in development, `x10` its server, then `x20` and up for the rest (tests, tools).
- A new project takes the next free range and adds itself to this list, in `millotdotapp/shared/AGENTS.md`:
  4000 millotdotapp (with bobine, gate and Pi-hole), 4100 inventory, 4200 tdmp, 4300 linart, 4400 metro_lights,
  4500 isokrone, 4600 omnimotion, 4700 doomsday, 4800 splittype, 4900 plonquizz, 5100 cinepascher, 5200 fotilht.
  Next free: 5300. 5000 stays empty: macOS uses it for AirPlay.
- Set the port in the project's config, never leave a tool's default (Vite's 5173). A site on the Pi has the same port in
  `millotdotapp/projects.json`.
- Only a port that something else imposes stays outside: a device's protocol, port 80 of a board, the inside of a container.

## Deploying

- A push to `main` deploys itself to the Raspberry Pi once its checks pass on GitHub (`millotdotapp/deploy`); public
  sites are on Vercel. So a push is a release: check first.
- What runs on the Raspberry Pi is the real thing, with real data. Change it through git, not by hand.
- The login of the private sites is gate (`millotdotapp/gate`). An app has none of its own; its pages use the copied
  `gate.js`.

## Code

- Simple and short: no abstraction with one caller, no option nobody asked for, no compatibility code without a user.
- A comment says what the code cannot: a constraint, a reason. It does not tell what the next line does.
- Documentation holds what is true now, in one place. Update it in the same change.
