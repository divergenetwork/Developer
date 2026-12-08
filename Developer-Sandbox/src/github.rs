//! GitHub in the sandbox: `gh` and `git`, signed in as the accounts
//! the Developer tool keeps.
//!
//! The image has `gh` and `git`, and tells each to keep its files in
//! the sandbox's own folder: see [`paths`](crate::paths). Neither is
//! signed in by the image. The accounts are the Developer tool's, of
//! the namespace it was made with, asked of its API: see
//! [`developer`](crate::developer). An agent then uses `gh` and `git`
//! itself, by the `bash` tool: there is no tool here for either.
//!
//! The rules:
//!
//! 1. **`gh` is signed in as every account**, and one of them is
//!    **active**: the one `gh` acts as, the one `git` pushes and
//!    pulls as over HTTPS, and the one a commit is made as.
//! 2. **An agent chooses the active account with `gh` itself**, by
//!    `gh auth switch`. After every `bash` command the sandbox looks
//!    at which account `gh` acts as, and where it is another, keeps
//!    that as the choice, by the account's id, in its database: see
//!    [`noticed`].
//! 3. **At a start, the active account is the one kept**, where it is
//!    still among the accounts. Where it is not, what was kept is
//!    deleted, and the start is as one with nothing kept: the first
//!    account by login is active.
//! 4. **A commit is made as the active account**: its login as the
//!    name, and GitHub's own address for it,
//!    `<id>+<login>@users.noreply.github.com`, which GitHub attributes
//!    to the account without the account's own address being known.
//!    Both are set when the sandbox signs in, and again when it
//!    notices another account is active: so after the command that
//!    switched, and not within it.
//! 5. **It is done at every start**, begun when the sandbox is
//!    registered, and every tool call waits for the first attempt.
//!    The accounts are asked of the Developer tool then, and not
//!    again until the next start.
//! 6. **A failure is not the sandbox's**: a sandbox with no Developer
//!    tool, or one that cannot be asked, has `gh` signed out, and
//!    everything else works.
//! 7. **No token is answered** by a tool. They are written to `gh`'s
//!    own file, which only the container's user reads, and nowhere
//!    else: not in the database, and not in a persisted path, since
//!    the sandbox's folder is never persisted.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::PoisonError;
use std::time::Duration;

use sqlx::Row as _;
use tokio::sync::{Mutex, OnceCell};

use crate::developer::{self, Account};
use crate::{paths, persist};

/// How long after the registration is answered the first attempt is
/// made: the proxy lets the program reach the daemon once it has the
/// answer, which is a moment after the program has given it.
const SETTLE: Duration = Duration::from_millis(200);

/// The file in `gh`'s folder that holds the accounts it is signed in
/// as.
const HOSTS: &str = "hosts.yml";

/// One change to `gh`'s and `git`'s files at a time.
static CHANGING: Mutex<()> = Mutex::const_new(());

/// The first attempt, made once: rule 5.
static FIRST: OnceCell<()> = OnceCell::const_new();

/// What the sandbox signed in as, at this start.
#[derive(Clone)]
struct Signed {
    /// Every account, in the order they are listed.
    accounts: Vec<Account>,
    /// The id of the active one, where there is any account.
    active: Option<i64>,
    /// `gh`'s accounts file, as it was when the sandbox last looked.
    seen: String,
}

/// What the sandbox signed in as. None until it has.
static SIGNED: std::sync::Mutex<Option<Signed>> = std::sync::Mutex::new(None);

/// What the sandbox signed in as, read or changed.
fn signed<T>(with: impl FnOnce(&mut Option<Signed>) -> T) -> T {
    with(&mut SIGNED.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Where `gh` keeps the accounts it is signed in as.
fn hosts_file() -> PathBuf {
    Path::new(paths::GH).join(HOSTS)
}

/// The accounts in the order they are listed: by login, without
/// regard to case, and then by id.
fn sorted(mut accounts: Vec<Account>) -> Vec<Account> {
    accounts.sort_by(|a, b| a.login.to_lowercase().cmp(&b.login.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    accounts
}

/// Whether the account kept as the choice is gone from `sorted`: rule
/// 3. None kept is none gone.
fn stale(sorted: &[Account], kept: Option<i64>) -> bool {
    kept.is_some_and(|kept| !sorted.iter().any(|account| account.id == kept))
}

/// The active account among `sorted`: rule 3. `kept` is the id kept
/// as the choice, where one is.
fn active(sorted: &[Account], kept: Option<i64>) -> Option<&Account> {
    kept.and_then(|kept| sorted.iter().find(|account| account.id == kept)).or_else(|| sorted.first())
}

/// The name and the address a commit is made with as `account`: rule
/// 4.
fn identity(account: &Account) -> (String, String) {
    (account.login.clone(), format!("{}+{}@users.noreply.github.com", account.id, account.login))
}

/// `text` as a YAML scalar in double quotes, which is how JSON writes
/// a string.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// `gh`'s `hosts.yml`, signed in as every one of `sorted`, `active`
/// the active one: rule 1. With no account, it names no host, which
/// is `gh` signed out.
///
/// The layout is the one `gh` writes itself for accounts whose tokens
/// it keeps in the file: each account's token beneath `users`, and
/// the active account's login and token beside them.
fn hosts(sorted: &[Account], active: Option<&Account>) -> String {
    let Some(active) = active else {
        return String::new();
    };
    let mut text = String::from("github.com:\n    git_protocol: https\n    users:\n");
    for account in sorted {
        text.push_str(&format!("        {}:\n            oauth_token: {}\n", quoted(&account.login), quoted(&account.token)));
    }
    text.push_str(&format!("    user: {}\n    oauth_token: {}\n", quoted(&active.login), quoted(&active.token)));
    text
}

/// Write `text` as the file at `path`, whole: beside it, for the
/// container's user alone to read, and moved into its place.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let beside = path.with_extension("writing");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(&beside)?.write_all(text.as_bytes())?;
    std::fs::rename(&beside, path)
}

/// Set, or with `None` unset, the member `key` of git's global
/// configuration, by `git` itself, so that what else the file holds
/// is kept. The file is named, and not found by `git`, so the same
/// file is written wherever this runs.
async fn configure(key: &str, value: Option<&str>) -> Result<(), String> {
    let mut command = tokio::process::Command::new("git");
    command.args(["config", "--file", paths::GIT_CONFIG]);
    match value {
        Some(value) => command.args([key, value]),
        None => command.args(["--unset-all", key]),
    };
    let output = command.stdin(Stdio::null()).kill_on_drop(true).output().await.map_err(|error| format!("git could not be started: {error}"))?;
    // Unsetting what is not set is 5, and is what was asked.
    if output.status.success() || (value.is_none() && output.status.code() == Some(5)) {
        Ok(())
    } else {
        Err(format!("`git config {key}` failed, {}: {}", output.status, String::from_utf8_lossy(&output.stderr).trim_end()))
    }
}

/// Have commits made as `account`, or as nobody where there is none:
/// rule 4.
async fn commit_as(account: Option<&Account>) -> Result<(), String> {
    let identity = account.map(identity);
    configure("user.name", identity.as_ref().map(|(name, _)| name.as_str())).await?;
    configure("user.email", identity.as_ref().map(|(_, email)| email.as_str())).await
}

/// The id of the account kept as the choice, where one is.
async fn kept() -> Result<Option<i64>, String> {
    let row = sqlx::query("select id from github_active").fetch_optional(persist::pool().await?).await.map_err(persist::failed)?;
    row.map(|row| row.try_get("id")).transpose().map_err(persist::failed)
}

/// Keep the account of `id` as the choice.
async fn keep(id: i64) -> Result<(), String> {
    sqlx::query("insert into github_active (one, id) values (true, $1) on conflict (one) do update set id = excluded.id").bind(id).execute(persist::pool().await?).await.map_err(persist::failed)?;
    Ok(())
}

/// Sign `gh` and `git` in as the Developer tool's accounts: rules 1,
/// 3 and 4.
async fn sign_in() -> Result<(), String> {
    let Some((template, index)) = crate::developer() else {
        return Ok(());
    };
    let _changing = CHANGING.lock().await;
    let accounts = sorted(developer::accounts(&template, index).await?);
    // Rule 3.
    let mut chosen = kept().await?;
    if stale(&accounts, chosen) {
        sqlx::query("delete from github_active").execute(persist::pool().await?).await.map_err(persist::failed)?;
        chosen = None;
    }
    let active = active(&accounts, chosen);
    // Rule 1.
    let (text, path) = (hosts(&accounts, active), hosts_file());
    let written = text.clone();
    tokio::task::spawn_blocking(move || write(&path, &written)).await.map_err(|error| error.to_string()).and_then(|written| written.map_err(|error| error.to_string())).map_err(|error| format!("gh's accounts could not be written to {}/{HOSTS}: {error}", paths::GH))?;
    // Rule 4.
    commit_as(active).await?;
    let active = active.map(|account| account.id);
    signed(|signed| *signed = Some(Signed { accounts, active, seen: text }));
    Ok(())
}

/// Begin signing in: rule 5. Called when the registration is
/// answered.
pub fn begin() {
    tokio::spawn(async {
        tokio::time::sleep(SETTLE).await;
        ready().await;
    });
}

/// Wait until the first attempt to sign in has ended, however it
/// ended: rules 5 and 6. A sandbox made with no Developer tool has
/// nothing to wait for.
pub async fn ready() {
    if crate::developer().is_none() {
        return;
    }
    FIRST
        .get_or_init(|| async {
            // A task of its own, which ends when the attempt has: a
            // call that goes away leaves no file half written.
            let _ = tokio::spawn(sign_in()).await;
        })
        .await;
}

/// The token `gh` acts with now, as `gh` itself says it, read from the
/// sandbox's own folder whatever the environment says.
async fn acting_with() -> Option<String> {
    let output = tokio::process::Command::new("gh").args(["auth", "token", "--hostname", "github.com"]).env("GH_CONFIG_DIR", paths::GH).env_remove("GH_TOKEN").env_remove("GITHUB_TOKEN").stdin(Stdio::null()).kill_on_drop(true).output().await.ok()?;
    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !token.is_empty()).then_some(token)
}

/// Look at which account `gh` acts as, after a command an agent ran:
/// rule 2. Where it is another than before, and one of the Developer
/// tool's, it is kept as the choice, commits are made as it from here
/// on, and what is answered says so, for the agent to read. Otherwise
/// nothing is answered.
///
/// The rules:
///
/// 1. `gh` is asked only where its accounts file has changed since
///    the sandbox last looked: a command that left `gh` alone costs
///    one read of a small file.
/// 2. An account `gh` was signed in as by hand, which is none of the
///    Developer tool's, is not kept: the next start has no token for
///    it.
/// 3. A sandbox that never signed in has nothing to notice.
pub async fn noticed() -> Option<String> {
    crate::developer()?;
    let _changing = CHANGING.lock().await;
    // Rule 3.
    let before = signed(|signed| signed.clone())?;
    // Rule 1.
    let now = tokio::fs::read_to_string(hosts_file()).await.unwrap_or_default();
    if now == before.seen {
        return None;
    }
    signed(|signed| {
        if let Some(signed) = signed {
            signed.seen = now;
        }
    });
    // Rule 2.
    let token = acting_with().await?;
    let account = before.accounts.iter().find(|account| account.token == token)?;
    if before.active == Some(account.id) {
        return None;
    }
    if let Err(why) = keep(account.id).await {
        return Some(format!("[gh now acts as {}, which could not be kept for the next start: {why}]", account.login));
    }
    if let Err(why) = commit_as(Some(account)).await {
        return Some(format!("[gh now acts as {}, and commits could not be set to be made as it: {why}]", account.login));
    }
    signed(|signed| {
        if let Some(signed) = signed {
            signed.active = Some(account.id);
        }
    });
    let (name, email) = identity(account);
    Some(format!("[gh now acts as {}: from the next command on, commits are made as {name} <{email}>, and the sandbox starts as this account]", account.login))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: i64, login: &str) -> Account {
        Account { id, login: login.to_string(), token: format!("token-of-{login}"), scopes: vec!["repo".to_string()] }
    }

    #[test]
    fn the_active_account_is_the_one_kept_or_the_first() {
        let accounts = sorted(vec![account(3, "zoe"), account(1, "Bob"), account(2, "alice")]);
        assert_eq!(accounts.iter().map(|account| account.login.as_str()).collect::<Vec<_>>(), ["alice", "Bob", "zoe"]);
        // None kept: the first by login, and nothing is gone.
        assert!(active(&accounts, None).is_some_and(|account| account.login == "alice"));
        assert!(!stale(&accounts, None));
        // The one kept, by its id.
        assert!(active(&accounts, Some(3)).is_some_and(|account| account.login == "zoe"));
        assert!(!stale(&accounts, Some(3)));
        // One kept that is gone: it is gone, and the start is as one
        // with nothing kept.
        assert!(stale(&accounts, Some(99)));
        assert!(active(&accounts, None).is_some_and(|account| account.login == "alice"));
        // No account: none active, and whatever was kept is gone.
        assert!(active(&[], None).is_none());
        assert!(stale(&[], Some(3)));
    }

    #[test]
    fn a_commit_is_made_as_the_account() {
        assert_eq!(identity(&account(583231, "octocat")), ("octocat".to_string(), "583231+octocat@users.noreply.github.com".to_string()));
    }

    #[test]
    fn gh_is_signed_in_as_every_account_and_acts_as_one() {
        let accounts = sorted(vec![account(2, "bob"), account(1, "alice")]);
        assert_eq!(
            hosts(&accounts, active(&accounts, Some(2))),
            "github.com:\n    git_protocol: https\n    users:\n        \"alice\":\n            oauth_token: \"token-of-alice\"\n        \"bob\":\n            oauth_token: \"token-of-bob\"\n    user: \"bob\"\n    oauth_token: \"token-of-bob\"\n"
        );
        // No account is `gh` signed out.
        assert_eq!(hosts(&[], None), "");
        // Whatever a login or a token holds, it is one scalar.
        let odd = [Account { id: 1, login: "a: b".to_string(), token: "x\"y\n#z".to_string(), scopes: Vec::new() }];
        let text = hosts(&odd, odd.first());
        assert!(text.contains("\"a: b\":") && text.contains(r#"oauth_token: "x\"y\n#z""#), "{text}");
    }

    #[test]
    fn a_file_is_written_whole() {
        let folder = std::env::temp_dir().join(format!("developer-sandbox-github-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("gh").join("hosts.yml");
        write(&path, "first").expect("written");
        write(&path, "second").expect("written over");
        assert_eq!(std::fs::read_to_string(&path).expect("the file"), "second");
        // Nothing is left beside it.
        assert_eq!(std::fs::read_dir(folder.join("gh")).expect("the folder").count(), 1);
        std::fs::remove_dir_all(&folder).expect("removed");
    }
}
