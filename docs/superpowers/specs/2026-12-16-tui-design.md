# TUI for ws

**Intent:** replace the numbered picker with the layout from
[Figma](https://www.figma.com/design/qtwupFG5J6cNYpp7FXIO19/Example-Workspace-Management-CLI):
app name + project list left, highlighted project's info right, key hints in a footer.
Rounded borders; colors come from the terminal colorscheme (no fixed background).

**Behavior**
- `ws` opens the TUI. A query matching several projects opens it with only those.
- `j`/`k`/arrows move; `/` filters by name or alias; `Esc` clears the filter.
- `Enter` closes the TUI and opens the project as today. After detach/exit the user
  is back in their normal shell (no return to the TUI).
- `e` opens the config in `$EDITOR`, then returns with the list reloaded. `?` shows keys. `q` quits.
- Without an interactive terminal, the numbered list is used as today.

**Non-goals:** changes to `ws <unique>`, `ws -`, `ws ls`, `ws add`; adding/deleting projects in the TUI.

**Approaches:** ratatui in `src/tui.rs` (picked). fzf + preview can't do the layout;
raw crossterm gives the same result with hand-drawn borders.

**Builder's call:** internal state shape, small-terminal behavior, info panel wording.
