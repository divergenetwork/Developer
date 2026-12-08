//! `bash`: any command, run in the sandbox.
//!
//! An agent works in the sandbox by running commands in it: `git`,
//! `gh`, `cargo`, an editor's worth of `sed` and `cat`. Each call
//! runs one command in a `bash` of its own, and what a shell would
//! have kept from one command to the next is kept here instead.
//!
//! # What is kept
//!
//! 1. **The working directory**, as the command left it: a `cd` holds
//!    for the next call.
//! 2. **The exported environment**, as the command left it: an
//!    `export` holds, and so does an `unset` of an exported variable.
//!    It is kept as its difference from the image's own environment,
//!    so a newer image's variables are never overridden by an older
//!    one's.
//! 3. **Nothing else.** A shell function, an alias, a variable that
//!    is not exported and a process left running are the one `bash`'s,
//!    and end with it or with the container.
//!
//! Both are kept **in the sandbox's database**, and nowhere else: they
//! are read from it before each command and written to it after. So
//! they outlast the container, which is new at every start.
//!
//! # Channels
//!
//! Every command names a **channel**, a number from 0 to 65535, and a
//! channel is a shell of its own:
//!
//! 1. **Each channel has its own directory and environment kept**,
//!    apart from every other's. A `cd` in one is not a `cd` in
//!    another.
//! 2. **A channel runs one command at a time.** A call made on a
//!    channel while a command runs on it waits, and callers of one
//!    channel are served in the order they came.
//! 3. **Channels run beside each other.** A command on one never
//!    waits for a command on another.
//! 4. **A caller waits only so long** for its channel, as it says,
//!    and is then refused: the command was not run.
//! 5. **A channel is whoever names it's.** Nothing ties one to a
//!    caller: two callers that name one channel share that shell, and
//!    two that name different ones never meet.
//!
//! The files are not a channel's: every channel works in the one
//! container. Nor is the account `gh` acts as.
//!
//! # However a command ends
//!
//! - **It is recorded however the command ends**: in success, in
//!   failure, or by `exit`. Not where it is killed, or replaces the
//!   shell with `exec`: what was kept before is kept still.
//! - **A timeout kills everything the command started**, and not the
//!   shell alone. So does the call going away.
//! - **A kept directory that is gone**, since it was not persisted, is
//!   the default one again, and the answer says so.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row as _;
use tokio::sync::Mutex;

use crate::{github, paths, persist};

/// How long a command may run where the caller does not say, in
/// seconds.
const TIMEOUT: u64 = 120;

/// How long a command may run at most, in seconds: an hour. And how
/// long a caller may wait for its channel at most.
const LONGEST: u64 = 3600;

/// How long a caller waits for its channel where it does not say, in
/// seconds.
const WAIT: u64 = 120;

/// How many characters of a command's output are answered at most.
const SHOWN: usize = 30_000;

/// Of an output that is longer, how many of its first characters are
/// answered.
const HEAD: usize = 10_000;

/// And how many of its last, where a build says what went wrong.
const TAIL: usize = 20_000;

/// The variables `bash` sets for itself, which are no part of what a
/// command left.
const VOLATILE: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

/// What every command is run with, so that nothing waits for a person
/// at a terminal that is not there.
const FIXED: [(&str, &str); 4] = [("GIT_TERMINAL_PROMPT", "0"), ("GH_PROMPT_DISABLED", "1"), ("GIT_EDITOR", "true"), ("PAGER", "cat")];

/// What a command is run with where the container gave none.
const DEFAULTS: [(&str, &str); 2] = [("HOME", "/root"), ("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")];

/// What `bash -c` runs: the command, its first argument, evaluated,
/// with a trap that records how it left the shell, in the folder that
/// is its second argument. The rules:
///
/// 1. The command is an argument, and is spliced into nothing: no
///    character in it can end a quotation here.
/// 2. The trap is on the shell's exit, so it records after a failure
///    and after an `exit`, and the command's own status is the
///    shell's.
/// 3. The directory is recorded with every link in it followed. The
///    environment is every exported variable, as `NAME=VALUE` ended by
///    a NUL, written with `bash`'s own builtins, so a value may hold
///    anything and no other program is needed.
/// 4. The command sees no argument: `$#` is `0`.
const WRAPPER: &str = r#"__sandbox_state=$2
trap '__sandbox_status=$?; trap - EXIT; IFS=$'"'"' \t\n'"'"'; { pwd -P >"$__sandbox_state/cwd"; for __sandbox_name in $(compgen -e); do printf "%s=%s\0" "$__sandbox_name" "${!__sandbox_name}"; done >"$__sandbox_state/env"; } 2>/dev/null; exit "$__sandbox_status"' EXIT
__sandbox_command=$1
shift 2
eval "$__sandbox_command"
"#;

/// Each channel's queue, made when the channel is first named: one
/// command at a time on it, and its callers in the order they came. A
/// tokio mutex is granted in the order it was asked for.
static QUEUES: std::sync::Mutex<BTreeMap<u16, Arc<Mutex<()>>>> = std::sync::Mutex::new(BTreeMap::new());

/// The queue of `channel`.
fn queue(channel: u16) -> Arc<Mutex<()>> {
    QUEUES.lock().unwrap_or_else(PoisonError::into_inner).entry(channel).or_default().clone()
}

/// A number for each run, for the names of its files.
static COUNT: AtomicU64 = AtomicU64::new(0);

/// `bash`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bash {
    /// The command, as `bash` reads it: anything a line of a shell
    /// may be, with pipes, `&&`, redirections and several lines.
    pub command: String,
    /// The channel the command runs on, from 0 to 65535: a shell of
    /// its own, with its own working directory and exported
    /// environment kept. A channel runs one command at a time, and
    /// channels run beside each other.
    pub channel: u16,
    /// How long the command may run, in seconds, before it and
    /// everything it started are killed. Absent, 120. At most 3600.
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
    /// How long to wait, in seconds, for the channel, where another
    /// command is running on it. Absent, 120. At most 3600. A call
    /// that has waited this long is refused, and its command is not
    /// run.
    #[serde(default)]
    pub lock_timeout_seconds: Option<u64>,
}

/// An environment: each variable's value, by its name.
type Env = BTreeMap<String, String>;

/// The exported environment kept, as its difference from the image's
/// own: rule 2 of [what is kept](self).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// The variables a command set, or changed.
    #[serde(default)]
    set: Env,
    /// The variables of the image's a command unset.
    #[serde(default)]
    unset: BTreeSet<String>,
}

/// The environment every command starts from, `inherited` being the
/// sandbox's own: that, with [`FIXED`] laid over it and [`DEFAULTS`]
/// beneath it.
fn base_of(inherited: impl Iterator<Item = (String, String)>) -> Env {
    let mut base: Env = DEFAULTS.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
    base.extend(inherited);
    base.extend(FIXED.iter().map(|(name, value)| (name.to_string(), value.to_string())));
    base
}

/// The environment every command starts from in this container. A
/// variable whose name or value is not UTF-8 is left out.
fn base() -> Env {
    base_of(std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))))
}

/// The environment a command is run with: `base`, with what was
/// `kept` laid over it.
fn applied(base: &Env, kept: &Kept) -> Env {
    let mut environment = base.clone();
    environment.retain(|name, _| !kept.unset.contains(name));
    environment.extend(kept.set.iter().map(|(name, value)| (name.clone(), value.clone())));
    environment
}

/// What is kept of the environment a command left, `recorded`: how it
/// differs from `base`. What `bash` sets for itself is no part of it.
fn difference(base: &Env, recorded: &Env) -> Kept {
    let kept = |name: &String| !VOLATILE.contains(&name.as_str());
    Kept {
        set: recorded.iter().filter(|(name, value)| kept(name) && base.get(*name) != Some(*value)).map(|(name, value)| (name.clone(), value.clone())).collect(),
        unset: base.keys().filter(|name| kept(name) && !recorded.contains_key(*name)).cloned().collect(),
    }
}

/// The environment the trap recorded, read: `NAME=VALUE`, each ended
/// by a NUL. `None` for one that was not written to its end.
fn recorded(bytes: &[u8]) -> Option<Env> {
    let whole = bytes.strip_suffix(&[0])?;
    Some(
        whole
            .split(|byte| *byte == 0)
            .filter_map(|variable| {
                let at = variable.iter().position(|byte| *byte == b'=')?;
                Some((String::from_utf8_lossy(&variable[..at]).into_owned(), String::from_utf8_lossy(&variable[at + 1..]).into_owned()))
            })
            .collect(),
    )
}

/// The first [`HEAD`] characters of `text` and its last [`TAIL`],
/// where it is longer than [`SHOWN`]. `None` for one that is answered
/// whole.
fn cut(text: &str) -> Option<(&str, &str)> {
    if text.chars().count() <= SHOWN {
        return None;
    }
    let head = text.char_indices().nth(HEAD).map_or(text.len(), |(at, _)| at);
    let tail = text.char_indices().rev().nth(TAIL - 1).map_or(0, |(at, _)| at);
    Some((&text[..head], &text[tail..]))
}

/// What stands where the middle of an output was cut.
fn marker(bytes: u64, path: &Path) -> String {
    format!("\n\n[... the middle of the output is cut: it is {bytes} bytes in all. The whole of it is in {} ...]\n\n", path.display())
}

/// The output in the file at `path`, as it is answered, and whether it
/// was cut. A file of any size is read in the memory of what is
/// answered.
fn shown(path: &Path) -> std::io::Result<(String, bool)> {
    let mut file = std::fs::File::open(path)?;
    let bytes = file.metadata()?.len();
    // Every character is four bytes at most.
    if bytes <= (4 * SHOWN) as u64 {
        let mut whole = Vec::new();
        file.read_to_end(&mut whole)?;
        let text = String::from_utf8_lossy(&whole);
        return Ok(match cut(&text) {
            Some((head, tail)) => (format!("{head}{}{tail}", marker(bytes, path)), true),
            None => (text.into_owned(), false),
        });
    }
    let mut first = vec![0; 4 * HEAD];
    file.read_exact(&mut first)?;
    let mut last = vec![0; 4 * TAIL];
    file.seek(SeekFrom::End(-((4 * TAIL) as i64)))?;
    file.read_exact(&mut last)?;
    let (first, last) = (String::from_utf8_lossy(&first), String::from_utf8_lossy(&last));
    let head = first.char_indices().nth(HEAD).map_or(first.len(), |(at, _)| at);
    let tail = last.char_indices().rev().nth(TAIL - 1).map_or(0, |(at, _)| at);
    Ok((format!("{}{}{}", &first[..head], marker(bytes, path), &last[tail..]), true))
}

/// The process group a command runs as, killed where the run is
/// given up before it ends.
struct Group {
    /// The group's id, which is its shell's.
    id: Option<u32>,
    /// Whether the run has not ended yet.
    running: bool,
}

impl Group {
    /// Kill every process of the group.
    fn kill(&self) {
        #[cfg(unix)]
        if let Some(id) = self.id.and_then(|id| i32::try_from(id).ok()).filter(|id| *id > 1) {
            // SAFETY: `kill` takes two integers and touches no memory.
            // The group is this run's own: its shell was started as
            // the leader of a new one, and is not reaped yet.
            unsafe {
                libc::kill(-id, libc::SIGKILL);
            }
        }
        #[cfg(not(unix))]
        let _ = self.id;
    }
}

impl Drop for Group {
    /// A run that is dropped before it ended, as when its caller went
    /// away, leaves nothing running.
    fn drop(&mut self) {
        if self.running {
            self.kill();
        }
    }
}

/// What one run came to.
struct Ran {
    /// Its exit status, where it exited: not where it was killed.
    exit: Option<i32>,
    /// Whether it ran out of time, and was killed.
    timed_out: bool,
    /// The directory it left the shell in, where that was recorded.
    cwd: Option<String>,
    /// The exported environment it left, where that was recorded.
    env: Option<Env>,
    /// The file its output is in.
    output: PathBuf,
}

/// Run `command` in `bash`, in the directory `cwd`, with the
/// environment `env` and no other, for `timeout` at most. Its files
/// are made in `folder`.
async fn run(command: &str, cwd: &Path, env: &Env, timeout: Duration, folder: &Path) -> Result<Ran, String> {
    let failed = |what: &str, error: std::io::Error| format!("{what}: {error}");
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let state = folder.join(format!("state-{}-{number}", std::process::id()));
    tokio::fs::create_dir_all(&state).await.map_err(|error| failed("the folder for the command's files could not be made", error))?;
    let output = folder.join(format!("output-{}-{number}", std::process::id()));
    // One file for both, so that what the command wrote is in the
    // order it wrote it. A file, and not a pipe: a process the command
    // left running holds nothing open that the call waits for.
    let file = std::fs::File::create(&output).map_err(|error| failed("the file for the command's output could not be made", error))?;
    let errors = file.try_clone().map_err(|error| failed("the file for the command's output could not be made", error))?;
    let mut process = tokio::process::Command::new("bash");
    process.arg("-c").arg(WRAPPER).arg("bash").arg(command).arg(&state).current_dir(cwd).env_clear().envs(env).stdin(Stdio::null()).stdout(file).stderr(errors).kill_on_drop(true);
    // A group of its own, so that everything it starts is killed with
    // it.
    #[cfg(unix)]
    process.process_group(0);
    let mut child = process.spawn().map_err(|error| failed("bash could not be started", error))?;
    let mut group = Group { id: child.id(), running: true };
    let (exit, timed_out) = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => (status.map_err(|error| failed("the command could not be waited for", error))?.code(), false),
        Err(_) => {
            group.kill();
            let _ = child.start_kill();
            let _ = child.wait().await;
            (None, true)
        }
    };
    group.running = false;
    // What the trap recorded. One that was killed recorded nothing, or
    // not to its end.
    let (mut left_in, mut left_with) = (None, None);
    if !timed_out {
        left_in = tokio::fs::read_to_string(state.join("cwd")).await.ok().map(|cwd| cwd.trim_end_matches('\n').to_string()).filter(|cwd| cwd.starts_with('/'));
        left_with = tokio::fs::read(state.join("env")).await.ok().and_then(|bytes| recorded(&bytes));
    }
    let _ = tokio::fs::remove_dir_all(&state).await;
    Ok(Ran { exit, timed_out, cwd: left_in, env: left_with, output })
}

/// What an answer says beside the output: only what the output does
/// not. `before` is the directory the command ran in, and `after` the
/// one it left; `reset` is the kept directory that was gone, where
/// one was.
fn notes(ran_exit: Option<i32>, timed_out: bool, seconds: u64, before: &str, after: &str, reset: Option<&str>) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(gone) = reset {
        notes.push(format!("[the working directory {gone} is gone, so the command ran in {before}]"));
    }
    match (timed_out, ran_exit) {
        (true, _) => notes.push(format!("[timed out after {seconds} seconds: the command and everything it started were killed, and the working directory and environment are as they were before it]")),
        (false, Some(0)) => {}
        (false, Some(code)) => notes.push(format!("[exit code {code}]")),
        (false, None) => notes.push("[the command was killed by a signal]".to_string()),
    }
    if after != before {
        notes.push(format!("[working directory: {after}]"));
    }
    notes
}

/// The answer: the output, and the notes beneath it.
fn said(output: &str, notes: &[String]) -> String {
    let output = output.trim_end_matches('\n');
    match (output.is_empty(), notes.is_empty()) {
        (true, true) => "(no output)".to_string(),
        (true, false) => notes.join("\n"),
        (false, true) => output.to_string(),
        (false, false) => format!("{output}\n{}", notes.join("\n")),
    }
}

/// The directory and the environment kept for `channel`, from the
/// database. None kept is no directory and no difference.
async fn load(channel: u16) -> Result<(Option<String>, Kept), String> {
    let row = sqlx::query("select cwd, env from bash_state where channel = $1").bind(i32::from(channel)).fetch_optional(persist::pool().await?).await.map_err(persist::failed)?;
    let Some(row) = row else {
        return Ok((None, Kept::default()));
    };
    let (cwd, env): (String, String) = (row.try_get("cwd").map_err(persist::failed)?, row.try_get("env").map_err(persist::failed)?);
    // A difference that does not read is none: the command runs with
    // the image's own environment.
    Ok((Some(cwd), serde_json::from_str(&env).unwrap_or_default()))
}

/// Keep the directory and the environment for `channel`, in the
/// database.
async fn save(channel: u16, cwd: &str, kept: &Kept) -> Result<(), String> {
    let env = serde_json::to_string(kept).map_err(|error| error.to_string())?;
    sqlx::query("insert into bash_state (channel, cwd, env) values ($1, $2, $3) on conflict (channel) do update set cwd = excluded.cwd, env = excluded.env").bind(i32::from(channel)).bind(cwd).bind(env).execute(persist::pool().await?).await.map_err(persist::failed)?;
    Ok(())
}

/// The seconds the parameter `name` asks for: `asked`, or `absent`
/// where it is not given. From 1 to [`LONGEST`].
fn within(name: &str, asked: Option<u64>, absent: u64) -> Result<u64, String> {
    match asked {
        None => Ok(absent),
        Some(seconds) if (1..=LONGEST).contains(&seconds) => Ok(seconds),
        Some(seconds) => Err(format!("`{name}` is from 1 to {LONGEST}, and {seconds} is not")),
    }
}

/// `bash`: the command, run, and its output answered as text.
///
/// The rules:
///
/// 1. **One at a time on its channel, in the order asked**, and
///    beside every other channel: see [Channels](self). A caller that
///    has waited as long as it said is refused.
/// 2. **It runs where the last command of its channel left the
///    shell**, with the exported environment it left: see
///    [What is kept](self). Where nothing is kept, in the sandbox's
///    working directory, which is made where it is not there.
/// 3. **A command that fails is not this tool's failure.** The answer
///    is its output, and its exit code beneath it. This tool fails
///    only where the command could not be run at all.
/// 4. **The output is both streams, in the order written.** One that
///    is long has its middle cut, and the whole of it is left in a
///    file the answer names.
/// 5. **`gh` may have been told to act as another account.** That is
///    noticed after the command, and kept: see
///    [`github::noticed`].
pub async fn bash(parameters: Bash) -> Result<Value, String> {
    if parameters.command.trim().is_empty() {
        return Err("`command` is the command to run, and is not empty".to_string());
    }
    let seconds = within("timeout_seconds", parameters.timeout_seconds, TIMEOUT)?;
    let wait = within("lock_timeout_seconds", parameters.lock_timeout_seconds, WAIT)?;
    let channel = parameters.channel;
    // Rule 1.
    let queue = queue(channel);
    let Ok(_turn) = tokio::time::timeout(Duration::from_secs(wait), queue.lock()).await else {
        return Err(format!("channel {channel} was still running another command after {wait} seconds, so this one was not run: wait longer with `lock_timeout_seconds`, or run it on another channel"));
    };
    // Rule 2.
    let (kept_in, kept_with) = load(channel).await?;
    let (before, reset) = match kept_in.as_deref() {
        Some(kept) if Path::new(kept).is_dir() => (kept.to_string(), None),
        gone => {
            tokio::fs::create_dir_all(paths::WORK).await.map_err(|error| format!("the working directory {} could not be made: {error}", paths::WORK))?;
            (paths::WORK.to_string(), gone.map(str::to_string))
        }
    };
    let base = base();
    let ran = run(&parameters.command, Path::new(&before), &applied(&base, &kept_with), Duration::from_secs(seconds), Path::new(paths::BASH)).await?;
    let after = ran.cwd.clone().unwrap_or_else(|| before.clone());
    let left_with = ran.env.as_ref().map_or_else(|| kept_with.clone(), |recorded| difference(&base, recorded));
    let mut notes = notes(ran.exit, ran.timed_out, seconds, &before, &after, reset.as_deref());
    if (kept_in.as_deref() != Some(after.as_str()) || left_with != kept_with)
        && let Err(why) = save(channel, &after, &left_with).await
    {
        notes.push(format!("[the working directory and the environment could not be kept for the next command: {why}]"));
    }
    // Rule 5.
    notes.extend(github::noticed().await);
    // Rule 4.
    let path = ran.output.clone();
    let (output, was_cut) = tokio::task::spawn_blocking(move || shown(&path)).await.map_err(|error| error.to_string()).and_then(|shown| shown.map_err(|error| error.to_string())).map_err(|error| format!("the command ran, and its output could not be read: {error}"))?;
    if !was_cut {
        let _ = tokio::fs::remove_file(&ran.output).await;
    }
    Ok(Value::String(said(&output, &notes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(variables: &[(&str, &str)]) -> Env {
        variables.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    #[test]
    fn the_parameters_are_read() {
        let bash: Bash = serde_json::from_value(serde_json::json!({ "command": "ls", "channel": 0 })).expect("a command and its channel");
        assert_eq!((bash.channel, bash.timeout_seconds, bash.lock_timeout_seconds), (0, None, None));
        assert!(serde_json::from_value::<Bash>(serde_json::json!({ "command": "ls", "channel": 65535, "timeout_seconds": 5, "lock_timeout_seconds": 9 })).is_ok());
        // A channel is required, and is a number a u16 holds.
        assert!(serde_json::from_value::<Bash>(serde_json::json!({ "command": "ls" })).is_err());
        assert!(serde_json::from_value::<Bash>(serde_json::json!({ "command": "ls", "channel": 65536 })).is_err());
        assert!(serde_json::from_value::<Bash>(serde_json::json!({ "command": "ls", "channel": -1 })).is_err());
        assert!(serde_json::from_value::<Bash>(serde_json::json!({ "channel": 0 })).is_err());
        assert!(serde_json::from_value::<Bash>(serde_json::json!({ "command": "ls", "channel": 0, "cwd": "/" })).is_err());
    }

    #[test]
    fn a_wait_and_a_run_are_each_an_hour_at_most() {
        assert_eq!(within("timeout_seconds", None, TIMEOUT), Ok(120));
        assert_eq!(within("lock_timeout_seconds", None, WAIT), Ok(120));
        assert_eq!(within("lock_timeout_seconds", Some(3600), WAIT), Ok(3600));
        for seconds in [0, 3601] {
            assert!(within("lock_timeout_seconds", Some(seconds), WAIT).is_err_and(|why| why.contains("lock_timeout_seconds")));
        }
    }

    #[tokio::test]
    async fn a_channel_is_one_at_a_time_and_channels_are_beside_each_other() {
        // Channels of this test's own: the queues are the program's.
        let (one, other) = (queue(64001), queue(64002));
        let held = one.lock().await;
        // The same channel is the same queue, and is taken.
        assert!(queue(64001).try_lock().is_err());
        assert!(tokio::time::timeout(Duration::from_millis(50), queue(64001).lock_owned()).await.is_err());
        // Another channel is free.
        assert!(other.try_lock().is_ok());
        drop(held);
        assert!(queue(64001).try_lock().is_ok());
    }

    #[test]
    fn a_command_starts_from_the_containers_environment() {
        let base = base_of(env(&[("PATH", "/custom/bin"), ("PAGER", "less"), ("FOO", "1")]).into_iter());
        // The container's own stands; what must be so is laid over it;
        // what it gave none of has a default.
        assert_eq!(base.get("PATH").map(String::as_str), Some("/custom/bin"));
        assert_eq!(base.get("PAGER").map(String::as_str), Some("cat"));
        assert_eq!(base.get("HOME").map(String::as_str), Some("/root"));
        assert_eq!(base.get("GIT_TERMINAL_PROMPT").map(String::as_str), Some("0"));
        assert_eq!(base.get("FOO").map(String::as_str), Some("1"));
    }

    #[test]
    fn the_environment_is_kept_as_its_difference() {
        let base = env(&[("PATH", "/bin"), ("HOME", "/root"), ("GONE", "x")]);
        // A command exported one, changed one, unset one, and bash set its own.
        let left = env(&[("PATH", "/bin:/work/bin"), ("HOME", "/root"), ("NEW", "a b\n\"c\""), ("PWD", "/work"), ("SHLVL", "1"), ("_", "/usr/bin/env")]);
        let kept = difference(&base, &left);
        assert_eq!(kept, Kept { set: env(&[("PATH", "/bin:/work/bin"), ("NEW", "a b\n\"c\"")]), unset: ["GONE".to_string()].into() });
        // Laid over the same base, it is what the command left, less bash's own.
        let mut expected = left.clone();
        expected.retain(|name, _| !VOLATILE.contains(&name.as_str()));
        assert_eq!(applied(&base, &kept), expected);
        // Laid over a newer image's, the image's own change stands where the command made none.
        let newer = env(&[("PATH", "/bin"), ("HOME", "/home/new"), ("GONE", "x"), ("ADDED", "1")]);
        let applied = applied(&newer, &kept);
        assert_eq!(applied.get("HOME").map(String::as_str), Some("/home/new"));
        assert_eq!(applied.get("ADDED").map(String::as_str), Some("1"));
        assert!(!applied.contains_key("GONE"));
        // Nothing changed is nothing kept, and it is kept as JSON.
        assert_eq!(difference(&base, &base), Kept::default());
        let text = serde_json::to_string(&kept).expect("JSON");
        assert_eq!(serde_json::from_str::<Kept>(&text).expect("read back"), kept);
        assert_eq!(serde_json::from_str::<Kept>("{}").expect("an empty difference"), Kept::default());
    }

    #[test]
    fn the_recorded_environment_is_read() {
        assert_eq!(recorded(b"A=1\0B=x=y\nz\0EMPTY=\0"), Some(env(&[("A", "1"), ("B", "x=y\nz"), ("EMPTY", "")])));
        // One not written to its end is none.
        assert_eq!(recorded(b"A=1\0B=x"), None);
        assert_eq!(recorded(b""), None);
    }

    #[test]
    fn a_long_output_keeps_its_two_ends() {
        assert_eq!(cut("short"), None);
        assert_eq!(cut(&"x".repeat(SHOWN)), None);
        let long = format!("{}{}{}", "a".repeat(HEAD), "m".repeat(5), "z".repeat(TAIL));
        assert_eq!(cut(&long), Some(("a".repeat(HEAD).as_str(), "z".repeat(TAIL).as_str())));
        // Characters of several bytes are never cut through.
        let wide = "é".repeat(SHOWN + 10);
        let (head, tail) = cut(&wide).expect("it is cut");
        assert_eq!((head.chars().count(), tail.chars().count()), (HEAD, TAIL));
    }

    #[test]
    fn an_output_of_any_size_is_answered_in_the_memory_of_what_is_shown() {
        let folder = std::env::temp_dir().join(format!("developer-sandbox-bash-shown-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("output");
        std::fs::write(&path, "all of it\n").expect("a file");
        assert_eq!(shown(&path).expect("read"), ("all of it\n".to_string(), false));
        // Far longer than is read whole.
        let long = format!("first\n{}last\n", "middle\n".repeat(100_000));
        std::fs::write(&path, &long).expect("a file");
        let (text, was_cut) = shown(&path).expect("read");
        assert!(was_cut && text.starts_with("first\nmiddle\n") && text.ends_with("middle\nlast\n"), "{}", text.len());
        assert!(text.contains(&format!("it is {} bytes in all", long.len())) && text.chars().count() < SHOWN + 400);
        std::fs::remove_dir_all(&folder).expect("removed");
    }

    #[test]
    fn the_answer_says_only_what_the_output_does_not() {
        assert_eq!(said("hello\n", &[]), "hello");
        assert_eq!(said("", &[]), "(no output)");
        assert_eq!(notes(Some(0), false, 120, "/work", "/work", None), Vec::<String>::new());
        assert_eq!(notes(Some(2), false, 120, "/work", "/work/a", None), ["[exit code 2]", "[working directory: /work/a]"]);
        assert_eq!(notes(None, false, 120, "/work", "/work", None), ["[the command was killed by a signal]"]);
        let timed_out = notes(None, true, 5, "/work", "/work", Some("/work/gone"));
        assert!(timed_out[0].contains("/work/gone is gone") && timed_out[1].contains("timed out after 5 seconds"), "{timed_out:?}");
        assert_eq!(said("out\n", &["[exit code 1]".to_string()]), "out\n[exit code 1]");
        assert_eq!(said("", &["[exit code 1]".to_string()]), "[exit code 1]");
    }

    /// The tests that run `bash` itself, as the sandbox's image has it.
    #[cfg(unix)]
    mod runs {
        use super::*;

        /// A folder of a test's own, with a `sub` in it, and its path
        /// with every link followed, as `pwd -P` says it.
        fn fresh(name: &str) -> PathBuf {
            let folder = std::env::temp_dir().join(format!("developer-sandbox-bash-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("sub")).expect("a folder");
            folder.canonicalize().expect("the folder")
        }

        async fn go(command: &str, folder: &Path, env: &Env, seconds: u64) -> (Ran, String) {
            let ran = run(command, folder, env, Duration::from_secs(seconds), &folder.join(".files")).await.expect("the command runs");
            let output = shown(&ran.output).expect("the output").0;
            (ran, output)
        }

        fn sub(folder: &Path) -> Option<String> {
            Some(folder.join("sub").to_string_lossy().into_owned())
        }

        #[tokio::test]
        async fn the_directory_is_kept_however_the_command_ends() {
            let folder = fresh("cwd");
            for (command, exit) in [("cd sub", 0), ("cd sub; false", 1), ("cd sub; exit 3", 3), ("set -e; cd sub; false; echo unreached", 1)] {
                let (ran, output) = go(command, &folder, &base(), 20).await;
                assert_eq!((ran.exit, ran.timed_out, ran.cwd.clone()), (Some(exit), false, sub(&folder)), "{command}: {output}");
                assert_eq!(output, "", "{command}");
            }
            // And one that changes nothing leaves it where it was.
            let (ran, output) = go("pwd", &folder, &base(), 20).await;
            assert_eq!((ran.cwd, output), (Some(folder.to_string_lossy().into_owned()), format!("{}\n", folder.display())));
            std::fs::remove_dir_all(&folder).expect("removed");
        }

        #[tokio::test]
        async fn the_exported_environment_is_kept_and_nothing_else() {
            let folder = fresh("env");
            let mut base = base();
            base.insert("SANDBOX_TEST_GONE".to_string(), "x".to_string());
            let (first, _) = go("export KEPT='a b\n\"c\" $d'; NOT_EXPORTED=1; unset SANDBOX_TEST_GONE; f() { :; }", &folder, &base, 20).await;
            let kept = difference(&base, &first.env.expect("the environment is recorded"));
            assert_eq!(kept, Kept { set: env(&[("KEPT", "a b\n\"c\" $d")]), unset: ["SANDBOX_TEST_GONE".to_string()].into() });
            // The next command has it, and has neither the variable
            // that was not exported nor the function.
            let (_, output) = go("printf '%s|%s|%s|' \"$KEPT\" \"${NOT_EXPORTED-none}\" \"${SANDBOX_TEST_GONE-none}\"; type f >/dev/null 2>&1 || echo no-function", &folder, &applied(&base, &kept), 20).await;
            assert_eq!(output, "a b\n\"c\" $d|none|none|no-function\n");
            std::fs::remove_dir_all(&folder).expect("removed");
        }

        #[tokio::test]
        async fn a_command_is_run_as_it_is_written() {
            let folder = fresh("written");
            // Quotation of every kind, several lines, and no argument of its own.
            let command = "printf '%s\\n' \"it's \\\"quoted\\\" \\$x\" 'single \"double\"'\necho \"$#\"\necho out; echo err >&2; echo again";
            let (ran, output) = go(command, &folder, &base(), 20).await;
            assert_eq!(ran.exit, Some(0));
            assert_eq!(output, "it's \"quoted\" $x\nsingle \"double\"\n0\nout\nerr\nagain\n");
            // Nothing is read from a terminal: there is none.
            let (ran, output) = go("read -r line; echo \"read: $?\"", &folder, &base(), 20).await;
            assert_eq!((ran.exit, output.as_str()), (Some(0), "read: 1\n"));
            std::fs::remove_dir_all(&folder).expect("removed");
        }

        #[tokio::test]
        async fn a_timeout_kills_everything_the_command_started() {
            let folder = fresh("timeout");
            let (ran, output) = go("cd sub; sleep 300 & echo $!; sleep 300", &folder, &base(), 1).await;
            assert_eq!((ran.exit, ran.timed_out, ran.cwd), (None, true, None), "{output}");
            // The process it left behind it is gone too.
            let child: u32 = output.trim().parse().expect("the child's id");
            let mut gone = false;
            for _ in 0..50 {
                // A process that was killed and is not reaped yet is still listed, as `Z`.
                gone = std::fs::read_to_string(format!("/proc/{child}/stat")).map_or(true, |stat| stat.contains(") Z "));
                if gone {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            assert!(gone, "the process {child} outlived the timeout");
            std::fs::remove_dir_all(&folder).expect("removed");
        }

        #[tokio::test]
        async fn a_process_left_running_does_not_hold_the_call() {
            let folder = fresh("background");
            let began = std::time::Instant::now();
            let (ran, output) = go("sleep 30 & echo started", &folder, &base(), 20).await;
            assert_eq!((ran.exit, output.as_str()), (Some(0), "started\n"));
            assert!(began.elapsed() < Duration::from_secs(10));
            std::fs::remove_dir_all(&folder).ok();
        }

        #[tokio::test]
        async fn a_long_output_is_cut_and_left_whole_in_its_file() {
            let folder = fresh("long");
            let (ran, output) = go("seq 1 100000", &folder, &base(), 20).await;
            assert!(output.starts_with("1\n2\n") && output.ends_with("99999\n100000\n") && output.contains("the middle of the output is cut"), "{}", output.len());
            assert_eq!(std::fs::read_to_string(&ran.output).expect("the whole output").lines().count(), 100_000);
            std::fs::remove_dir_all(&folder).expect("removed");
        }
    }
}
