# ws

Open a project by name instead of retyping `cd` / `ssh` / `tmux` commands.

## Install

    cargo install --path .
    mkdir -p ~/.config/ws
    cp data/projects.toml ~/.config/ws/projects.toml   # or start empty with `ws add`

## Use

    ws              pick from the TUI (numbered list if there is no terminal)
    ws nest         open by alias, name, or part of either
    ws -            switch back to the previous project
    ws ls           list projects
    ws add [name]   add the current directory
    ws edit         edit the config in $EDITOR
    ws -n nest      show the command without running it

In the TUI: `j`/`k` or arrows move, `/` searches, `Enter` opens, `e` edits the
config, `?` shows the keys, `q` quits. A query that matches several projects
opens the TUI with just those.

## Config

| Key     | Meaning                                              |
|---------|------------------------------------------------------|
| `name`  | Required, unique                                     |
| `alias` | Short names                                          |
| `dir`   | Project directory (on `host` if set)                 |
| `host`  | SSH destination                                      |
| `tmux`  | tmux session to attach to or create                  |
| `exec`  | Custom command run by `sh -c`; use instead of the above |

Inside tmux, opening a local project switches the client to its session.
Without `tmux`, a new shell starts in the directory (`exit` to return).

Linux/macOS only for now: it relies on `sh`.
