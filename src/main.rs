//! ws: open a project by name instead of retyping cd / ssh / tmux commands.

use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

mod tui;

use serde::Deserialize;

const HELP: &str = "\
ws - open your projects by name

Usage:
  ws                 pick a project from a list
  ws <query>         open by name, alias, or part of either
  ws -               switch back to the previous project
  ws ls              list projects
  ws add [name]      add the current directory
  ws edit            open the config in $EDITOR

Options:
  -n, --dry-run      print the command instead of running it
  -h, --help         show this help
  -V, --version      show the version

Config: $WS_CONFIG, or ~/.config/ws/projects.toml";

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    projects: Vec<Project>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    name: String,
    #[serde(default)]
    alias: Vec<String>,
    /// Project directory, on `host` if one is set.
    dir: Option<String>,
    /// SSH destination, e.g. `user@machine`.
    host: Option<String>,
    /// tmux session to attach to or create.
    tmux: Option<String>,
    /// Escape hatch: joined with spaces and run by `sh -c`.
    exec: Option<Vec<String>>,
}

fn main() {
    match run(env::args().skip(1).collect()) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("ws: {e}");
            std::process::exit(1);
        }
    }
}

fn run(mut args: Vec<String>) -> Result<i32> {
    let before = args.len();
    args.retain(|a| a != "-n" && a != "--dry-run");
    let dry_run = args.len() != before;

    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["-h" | "--help"] => println!("{HELP}"),
        ["-V" | "--version"] => println!("ws {}", env!("CARGO_PKG_VERSION")),
        ["ls" | "list"] => print_list(&load()?.projects.iter().collect::<Vec<_>>()),
        ["add"] => add(None)?,
        ["add", name] => add(Some(name))?,
        ["edit"] => return edit(),
        [] if interactive() => return pick_tui(None, dry_run),
        [] => {
            let config = load()?;
            let all: Vec<&Project> = config.projects.iter().collect();
            return open(pick(&all)?, dry_run);
        }
        ["-"] => {
            let config = load()?;
            let name = read_history()
                .get(1)
                .cloned()
                .ok_or("no previous project yet")?;
            let project = config
                .projects
                .iter()
                .find(|p| p.name == name)
                .ok_or_else(|| format!("previous project '{name}' is no longer in the config"))?;
            return open(project, dry_run);
        }
        [query] if !query.starts_with('-') => {
            let config = load()?;
            let found = find(&config.projects, query);
            let project = match found.as_slice() {
                [] => return Err(format!("no project matches '{query}' (try `ws ls`)")),
                [only] => only,
                _ if interactive() => return pick_tui(Some(query), dry_run),
                many => pick(many)?,
            };
            return open(project, dry_run);
        }
        _ => return Err(format!("unknown arguments\n\n{HELP}")),
    }
    Ok(0)
}

fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn pick_tui(query: Option<&str>, dry_run: bool) -> Result<i32> {
    match tui::pick(query)? {
        Some(project) => open(&project, dry_run),
        None => Ok(0),
    }
}

// ---------- config ----------

fn home() -> Result<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".into())
}

fn config_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("WS_CONFIG") {
        return Ok(path.into());
    }
    Ok(home()?.join(".config/ws/projects.toml"))
}

fn parse(text: &str) -> Result<Config> {
    let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut seen: Vec<String> = Vec::new();
    for p in &config.projects {
        let shorthand = p.dir.is_some() || p.host.is_some() || p.tmux.is_some();
        if p.exec.is_some() == shorthand {
            return Err(format!(
                "project '{}': set either `exec`, or some of `dir` / `host` / `tmux`",
                p.name
            ));
        }
        for key in std::iter::once(&p.name).chain(&p.alias) {
            let key = key.to_lowercase();
            if seen.contains(&key) {
                return Err(format!("name or alias '{key}' is used twice"));
            }
            seen.push(key);
        }
    }
    Ok(config)
}

fn load() -> Result<Config> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).map_err(|e| {
        format!(
            "cannot read {}: {e}\nrun `ws add` inside a project to create it",
            path.display()
        )
    })?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

// ---------- choosing a project ----------

/// An exact name or alias wins; otherwise every project containing the query.
fn find<'a>(projects: &'a [Project], query: &str) -> Vec<&'a Project> {
    let query = query.to_lowercase();
    let keys = |p: &'a Project| std::iter::once(&p.name).chain(&p.alias);
    let exact: Vec<_> = projects
        .iter()
        .filter(|p| keys(p).any(|k| k.to_lowercase() == query))
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    projects
        .iter()
        .filter(|p| keys(p).any(|k| k.to_lowercase().contains(&query)))
        .collect()
}

fn print_list(projects: &[&Project]) {
    for (i, p) in projects.iter().enumerate() {
        let alias = if p.alias.is_empty() {
            String::new()
        } else {
            format!(" [{}]", p.alias.join(", "))
        };
        let place = match (&p.host, &p.dir) {
            (Some(host), Some(dir)) => format!("{host}:{dir}"),
            (Some(host), None) => host.clone(),
            (None, Some(dir)) => dir.clone(),
            (None, None) => "custom command".into(),
        };
        println!("{:>3}  {}{alias}  ({place})", i + 1, p.name);
    }
}

fn pick<'a>(projects: &[&'a Project]) -> Result<&'a Project> {
    if projects.is_empty() {
        return Err("no projects yet; run `ws add` inside one".into());
    }
    print_list(projects);
    print!("open> ");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    line.trim()
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| projects.get(i).copied())
        .ok_or_else(|| "nothing selected".into())
}

// ---------- building the command ----------

/// Quote for a POSIX shell.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Quote a path but leave a leading `~` for the shell to expand.
fn quote_path(path: &str) -> String {
    if path == "~" {
        "~".into()
    } else if let Some(rest) = path.strip_prefix("~/") {
        format!("~/{}", quote(rest))
    } else {
        quote(path)
    }
}

/// The argv that opens a project. `in_tmux` means we are already inside tmux.
fn command_for(p: &Project, in_tmux: bool) -> Vec<String> {
    let sh = |script: String| vec!["sh".to_string(), "-c".to_string(), script];

    if let Some(exec) = &p.exec {
        return sh(exec.join(" "));
    }
    // tmux does not allow '.' or ':' in session names.
    let session = p.tmux.as_ref().map(|s| quote(&s.replace(['.', ':'], "_")));
    let cd = p.dir.as_ref().map(|d| format!("cd {} && ", quote_path(d)));
    let cd = cd.unwrap_or_default();

    if let Some(host) = &p.host {
        let mut argv = vec!["ssh".to_string(), "-t".to_string(), host.clone()];
        match &session {
            Some(s) => argv.push(format!("{cd}exec tmux new-session -A -s {s}")),
            None if p.dir.is_some() => argv.push(format!("{cd}exec \"$SHELL\" -l")),
            None => {}
        }
        return argv;
    }

    match session {
        // tmux refuses to nest, so create in the background and switch to it.
        Some(s) if in_tmux => {
            // `=` makes tmux match the session name exactly.
            sh(format!(
                "{cd}{{ tmux has-session -t ={s} 2>/dev/null || tmux new-session -d -s {s} -c \"$PWD\"; }} && exec tmux switch-client -t ={s}"
            ))
        }
        Some(s) => sh(format!("{cd}exec tmux new-session -A -s {s}")),
        // A program cannot change its parent's directory, so start a shell there.
        None => sh(format!("{cd}exec \"${{SHELL:-sh}}\"")),
    }
}

fn open(p: &Project, dry_run: bool) -> Result<i32> {
    let argv = command_for(p, env::var_os("TMUX").is_some());
    if dry_run {
        println!(
            "{}",
            argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
        );
        return Ok(0);
    }
    // Saved before running, because attaching blocks until you leave.
    if let Err(e) = remember(&p.name) {
        eprintln!("ws: could not save history: {e}");
    }
    let status = Command::new(&argv[0])
        .args(&argv[1..])
        .status()
        .map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    Ok(status.code().unwrap_or(1))
}

// ---------- history (for `ws -`) ----------

fn history_path() -> Result<PathBuf> {
    let base = match env::var_os("XDG_STATE_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => home()?.join(".local/state"),
    };
    Ok(base.join("ws/history"))
}

/// Current project first, previous second.
fn read_history() -> Vec<String> {
    history_path()
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|t| t.lines().map(String::from).collect())
        .unwrap_or_default()
}

fn push_history(mut history: Vec<String>, name: &str) -> Vec<String> {
    history.retain(|n| n != name);
    history.insert(0, name.to_string());
    history.truncate(2);
    history
}

fn remember(name: &str) -> Result<()> {
    let path = history_path()?;
    write_file(&path, &push_history(read_history(), name).join("\n"))
}

// ---------- add / edit ----------

fn write_file(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Append a project as text, so comments and formatting in the file survive.
fn with_project(config: &str, name: &str, dir: &str) -> Result<String> {
    let q = |s: &str| toml::Value::String(s.into()).to_string();
    let separator = if config.is_empty() { "" } else { "\n" };
    let text = format!(
        "{config}{separator}[[projects]]\nname = {}\ndir = {}\ntmux = {}\n",
        q(name),
        q(dir),
        q(name)
    );
    parse(&text)?;
    Ok(text)
}

fn add(name: Option<&str>) -> Result<()> {
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let dir = cwd.to_str().ok_or("directory path is not valid UTF-8")?;
    let name = match name {
        Some(n) => n,
        None => cwd
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("give a name: ws add <name>")?,
    };
    let path = config_path()?;
    let old = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    write_file(&path, &with_project(&old, name, dir)?)?;
    println!("added '{name}' to {}", path.display());
    Ok(())
}

fn edit() -> Result<i32> {
    let path = config_path()?;
    if !path.exists() {
        write_file(&path, "")?;
    }
    let editor = env::var("EDITOR").unwrap_or_else(|_| "nvim".into());
    // Through sh so that EDITOR may include flags.
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "sh"])
        .arg(&path)
        .status()
        .map_err(|e| format!("cannot run {editor}: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../data/projects.toml");

    #[test]
    fn sample_config_is_valid() {
        assert_eq!(parse(SAMPLE).unwrap().projects.len(), 2);
    }

    #[test]
    fn exact_alias_beats_partial_match() {
        let projects = parse(SAMPLE).unwrap().projects;
        assert_eq!(find(&projects, "nest").len(), 1);
        assert_eq!(find(&projects, "billing").len(), 2);
        assert!(find(&projects, "zzz").is_empty());
    }

    #[test]
    fn remote_tmux_gets_a_terminal() {
        let projects = parse(SAMPLE).unwrap().projects;
        let argv = command_for(&projects[1], false);
        assert_eq!(argv[..3], ["ssh", "-t", "homelabs@home-labs"]);
        assert_eq!(
            argv[3],
            "cd '/srv/share/scg/nest-digital-billing-hub' && exec tmux new-session -A -s 'nest'"
        );
    }

    #[test]
    fn inside_tmux_switches_instead_of_nesting() {
        let projects = parse(SAMPLE).unwrap().projects;
        let script = &command_for(&projects[0], true)[2];
        assert!(script.contains("switch-client"));
        assert!(!script.contains("new-session -A"));
    }

    #[test]
    fn exec_is_run_by_the_shell() {
        let c = parse("[[projects]]\nname='x'\nexec=['cd','/tmp','&&','ls']").unwrap();
        assert_eq!(
            command_for(&c.projects[0], false),
            ["sh", "-c", "cd /tmp && ls"]
        );
    }

    #[test]
    fn rejects_bad_config() {
        assert!(parse("[[projects]]\nname='x'").is_err());
        assert!(parse("[[projects]]\nname='x'\ndirr='/a'").is_err());
        assert!(parse("[[projects]]\nname='x'\ndir='/a'\nexec=['ls']").is_err());
    }

    #[test]
    fn add_keeps_existing_text_and_refuses_duplicates() {
        let text = with_project("# mine\n", "a b", "/p \"q\"").unwrap();
        assert!(text.starts_with("# mine\n"));
        assert_eq!(
            parse(&text).unwrap().projects[0].dir.as_deref(),
            Some("/p \"q\"")
        );
        assert!(with_project(&text, "A B", "/x").is_err());
    }

    #[test]
    fn history_keeps_current_and_previous() {
        let h = push_history(push_history(vec![], "a"), "b");
        assert_eq!(h, ["b", "a"]);
        assert_eq!(push_history(h.clone(), "b"), ["b", "a"]);
        assert_eq!(push_history(h, "a"), ["a", "b"]);
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote_path("~/my code"), "~/'my code'");
    }
}
