---
name: tt-pane-tasks
description: The tt-pane task list lives in tt-kanban project TP (not Notion), and each task's notes hold its plan, progress, decisions and follow-ups. Use this skill to list, find, create, update or close tt-pane tasks, and whenever you plan, start, continue or finish a piece of tt-pane work, so the plan and record live on the task instead of in local files. Each user request, including follow-up requests mid-task, goes on the task's checklist before you work on it. Triggers on "create the task", "task list", "tasks", "todo", "add a task", "mark done", "what's in progress", "plan", "make a plan", "pick up", "continue", task ids like TP-12, or any mention of the tt-kanban board or the TP board. Applies to tt-pane, the native window-positioning project, not other projects' boards.
---

# tt-pane tasks in tt-kanban

The task list for this project is project **TP** (tt-pane) in tt-kanban, the local kanban app.
Its tasks are `TP-1`, `TP-2`, …; an id never changes. Read and change them with the
**`tt-kanban` MCP server**'s tools (`list_tasks`, `get_task`, `create_task`, `update_task`, …).
Every change shows in the app within a second and lands in the task's History.

If the `tt-kanban` tools aren't available, say so and stop; don't fall back to Notion (the board
there is retired) or to local files. The server is `tt-kanban-cli mcp`, installed and kept up to date
by `tools/install-cli.ps1` (or `.sh`) in the tt-kanban repository.

The project was formerly named sTile, and its checkout folder keeps that name; use tt-pane in task
titles and prose.

## Lanes

A task's lane is its stage. Move it with `update_task` `{ "id": "TP-12", "status": "Implementing" }`
and check the `lane` the result reports.

| Lane | Means |
|---|---|
| `Backlog` | On the list, no work yet. |
| `Planning` | Exploring the code and writing the plan; no code edits yet. |
| `Implementing` | Editing code and tests only. Docs (`docs-site/`, `README.md`, `CHANGELOG.md`) wait for `Update Docs`. Ends with the code committed. |
| `Update Docs` | Code committed and tests pass; updating the docs and the changelog. Ends with the docs committed. |
| `Review` | Finished, verified and committed, waiting for the user. |
| `Done` | The user accepted it, or it's merged into `main`. |

## Finding tasks

- `list_tasks` `{ "project": "TP" }`: the open tasks in board order; `"status": "Review"` for one
  lane, `"include_done": true` for finished ones too.
- `search_tasks` `{ "query": "resize window" }`: every word must match; searches every project, so
  keep the `TP-` results.
- `get_task` `{ "id": "TP-12" }`: notes, history and sub-tasks.

Search before creating a task, so you don't add one that is already on the list.

## Creating a task

`create_task` with `project` `"TP"`, a short `title`, a `type` (`task`, `bug`, `feature`,
`improvement`), one fitting `icon` emoji, and `status` `"Backlog"` (or `"Planning"` when work starts
now). Put a one or two sentence description, plus any detail the user gave, in `notes`. Emoji only
in `icon`, never at the start of the title. `parent` `"TP-3"` makes it a sub-task.

Icons: 🐛 bug fix, 🪟 layout/windows, 🖥️ monitors, 🎯 focus, ⌨️ shortcuts, ⚙️ settings, 🧩 plugin, 💻 CLI,
📚 docs, 🧪 tests/CI, 🚀 release/packaging, 🖌️ glow/visuals, ⚡ performance.

Give it an Agent Summary once the plan is clear, with `update_task`: `tldr` (the practical change the
work makes, in one sentence, in the user's terms) and `problem` (what is wrong or missing, in one
sentence).

## The notes

A task's notes (Markdown) are the single place its plan and record live; don't keep plans or
progress logs in local files or memory. Sections, in order, each added the first time it has
content:

```markdown
<one or two sentence description>

## Requests
- [x] 2026-12-02: <what the user asked for, in their terms>
- [ ] 2026-12-02: <a later request made while working on the task>

## Plan
<approach: steps, files touched, config added, docs to update, tests, open questions>

## Implementation checklist
- [ ] <a concrete step you can finish and check>
- [ ] Commit the code
- [ ] Update the docs (or: none, and why)
- [ ] Commit the docs

## Decisions
- 2026-12-02: <what was chosen and why>

## Progress
- 2026-12-02: <what was done, what's verified, what's left, commit hashes>

## Follow-ups
- <out-of-scope work found along the way>
```

- **Update the task before you work.** Every user request, including ones made mid-task, goes into
  `## Requests` as a dated `- [ ]` item before you plan, explore or edit code for it. One item per
  request.
- **Tick items** (`- [x]`) in the same turn they're finished and verified. A dropped request stays,
  struck through with the reason.
- **Read before you work:** `get_task` (and `list_comments`) before continuing a task; follow its plan
  and decisions, and say so if the code disagrees.
- **Plan in the notes**, record decisions as they're made, and add a dated `## Progress` line at each
  meaningful step and before you stop, naming commit hashes.
- **Follow-ups:** real out-of-scope work becomes its own task, named by id in `## Follow-ups`.
- **Writing the notes:** `update_task` `notes` replaces them all, so `get_task` first, change your copy,
  and write it back straight away (the user may be typing in the app). `append_notes` adds a paragraph
  at the end: fine for a dated line that belongs to the last section.

Dates are absolute (`2026-12-02`), never "today".

## Comments

The user can comment on a task in the app. `list_comments` `{ "id": "TP-12", "open": true }` lists
the ones not dealt with yet: each is a request. Add it to `## Requests`, do it, reply with
`add_comment` `{ "id": "TP-12", "body": "…", "author": "codex" }` (the result in a line or two),
then `resolve_comment` with its `comment` id. A question you can't settle gets a reply and stays open.

## Rules

- Never delete a task; there is no delete tool. Closing means the `Done` lane; a duplicate or dropped
  task is archived with `archive_task` (the user can restore it).
- Commit code and tests before touching docs, then commit the docs separately; work reaches `Review`
  committed. This repo's commit messages are plain imperative sentences ("Fix …", "Add …"). Stage
  only your own files.
- A rework request after `Review` or `Done` goes on the checklist and moves the task back to
  `Planning` or `Implementing`.
- Report back with the task ids you added or changed and the lane each is in.
