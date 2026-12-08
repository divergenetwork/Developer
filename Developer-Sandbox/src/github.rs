//! GitHub in the sandbox: `gh` and `git`, signed in as the accounts
//! the Developer tool keeps.
//!
//! The image has `gh` and `git`, and tells each to keep its files in
//! the sandbox's own folder: see [`paths`](crate::paths). Neither is
//! signed in by the image. The accounts are the Developer tool's, of
//! the namespace it was made with, asked of its API: see
//! [`developer`](crate::developer).
//!
//! The rules:
//!
//! 1. **`gh` is signed in as every account**, and one of them is
//!    **active**: the one `gh` acts as, the one `git` pushes and
//!    pulls as over HTTPS, and the one a commit is made as.
//! 2. **The active account is the one chosen**, where it is still
//!    among the accounts, and otherwise the first by login. The
//!    choice is kept in the sandbox's database, by the account's id,
//!    since the container is new at every start.
//! 3. **A commit is made as the active account**: its login as the
//!    name, and GitHub's own address for it,
//!    `<id>+<login>@users.noreply.github.com`, which GitHub attributes
//!    to the account without the account's own address being known.
//! 4. **It is done at every start**, begun when the sandbox is
//!    registered, and every tool call waits for the first attempt.
//!    It is done again by each of the two tools here, so an account
//!    added to the Developer tool, or removed there, is seen without
//!    a new start.
//! 5. **A failure is not the sandbox's**: a sandbox with no Developer
//!    tool, or one that cannot be asked, still builds and persists.
//!    The two tools here say why.
//! 6. **No token is answered** by a tool. They are written to `gh`'s
//!    own file, which only the container's user reads, and nowhere
//!    else: not in the database, and not in a persisted path, since
//!    the sandbox's folder is never persisted.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row as _;
use tokio::sync::{Mutex, OnceCell};

use crate::developer::{self, Account};
use crate::page::{self, Asked};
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

/// The first attempt, made once: rule 4.
static FIRST: OnceCell<()> = OnceCell::const_new();

/// Why a sandbox made with no Developer tool has no accounts.
const NONE: &str = "this sandbox was made with no `developer_template`, so it has no GitHub accounts: a sandbox is made with the template id of the Developer tool whose accounts it works as";

/// The accounts in the order they are listed: by login, without
/// regard to case, and then by id.
fn sorted(mut accounts: Vec<Account>) -> Vec<Account> {
    accounts.sort_by(|a, b| a.login.to_lowercase().cmp(&b.login.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    accounts
}

/// The active account among `sorted`: rule 2. `chosen` is the id that
/// was chosen, where one was.
fn active(sorted: &[Account], chosen: Option<i64>) -> Option<&Account> {
    chosen.and_then(|chosen| sorted.iter().find(|account| account.id == chosen)).or_else(|| sorted.first())
}

/// The name and the address a commit is made with as `account`: rule
/// 3.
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

/// The id of the account that was chosen, where one was: rule 2.
async fn chosen() -> Result<Option<i64>, String> {
    let row = sqlx::query("select id from github_active").fetch_optional(persist::pool().await?).await.map_err(persist::failed)?;
    row.map(|row| row.try_get("id")).transpose().map_err(persist::failed)
}

/// What the sandbox is signed in as.
struct Signed {
    /// Every account, in the order they are listed.
    accounts: Vec<Account>,
    /// The id of the active one, where there is any account.
    active: Option<i64>,
}

/// Sign `gh` and `git` in as the Developer tool's accounts: rules 1,
/// 2 and 3. With `choose`, the account of that login is chosen first,
/// and kept as the choice.
async fn sign_in(choose: Option<String>) -> Result<Signed, String> {
    let (template, index) = crate::developer().ok_or(NONE)?;
    let _changing = CHANGING.lock().await;
    let accounts = sorted(developer::accounts(&template, index).await?);
    // Rule 2.
    let chosen = match choose {
        Some(login) => {
            let account = accounts.iter().find(|account| account.login.eq_ignore_ascii_case(&login)).ok_or_else(|| format!("the Developer tool keeps no GitHub account with the login {login}: `list_github_accounts` lists the ones it keeps"))?;
            sqlx::query("insert into github_active (one, id) values (true, $1) on conflict (one) do update set id = excluded.id").bind(account.id).execute(persist::pool().await?).await.map_err(persist::failed)?;
            Some(account.id)
        }
        None => chosen().await?,
    };
    let active = active(&accounts, chosen);
    // Rule 1.
    let (text, path) = (hosts(&accounts, active), Path::new(paths::GH).join(HOSTS));
    tokio::task::spawn_blocking(move || write(&path, &text)).await.map_err(|error| error.to_string()).and_then(|written| written.map_err(|error| error.to_string())).map_err(|error| format!("gh's accounts could not be written to {}/{HOSTS}: {error}", paths::GH))?;
    // Rule 3.
    let identity = active.map(identity);
    configure("user.name", identity.as_ref().map(|(name, _)| name.as_str())).await?;
    configure("user.email", identity.as_ref().map(|(_, email)| email.as_str())).await?;
    let active = active.map(|account| account.id);
    Ok(Signed { accounts, active })
}

/// Begin signing in: rule 4. Called when the registration is
/// answered.
pub fn begin() {
    tokio::spawn(async {
        tokio::time::sleep(SETTLE).await;
        ready().await;
    });
}

/// Wait until the first attempt to sign in has ended, however it
/// ended: rules 4 and 5. A sandbox made with no Developer tool has
/// nothing to wait for.
pub async fn ready() {
    if crate::developer().is_none() {
        return;
    }
    FIRST
        .get_or_init(|| async {
            // A task of its own, which ends when the attempt has: a
            // call that goes away leaves no file half written.
            let _ = tokio::spawn(sign_in(None)).await;
        })
        .await;
}

/// `list_github_accounts`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the accounts after this one, by `login`. The last
    /// `login` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the accounts before this one, by `login`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// `use_github_account`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Use {
    /// The account's login at GitHub, as `list_github_accounts` gives
    /// it.
    pub login: String,
}

/// The page of `signed` that `asked` names, as `list_github_accounts`
/// answers it: rule 6.
fn listed(signed: Signed, asked: Asked<'_>) -> Result<Value, String> {
    let keyed: Vec<(String, Account)> = signed.accounts.into_iter().map(|account| (account.login.to_lowercase(), account)).collect();
    // A cursor is a login, and is placed as the list is sorted.
    let (after, before) = (asked.after.map(str::to_lowercase), asked.before.map(str::to_lowercase));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: asked.count };
    let (page, more_before, more_after) = page::cut(keyed, asked, |sorted, cursor| page::by_key(sorted, cursor, |(folded, _)| folded))?;
    let accounts = page.iter().map(|(_, account)| json!({ "login": account.login, "id": account.id, "scopes": account.scopes, "active": signed.active == Some(account.id) })).collect();
    Ok(page::answered("accounts", accounts, more_before, more_after))
}

/// `list_github_accounts`: the accounts `gh` and `git` are signed in
/// as, asked of the Developer tool anew and signed in again first, as
/// `accounts`, sorted by `login`, with `more_before` and `more_after`.
/// Each has `login`; `id`, its id at GitHub; `scopes`, what its token
/// may do; and `active`, whether it is the one `gh` and `git` act as.
pub async fn list(parameters: List) -> Result<Value, String> {
    // A task of its own: see `ready`.
    let signed = tokio::spawn(sign_in(None)).await.map_err(|error| format!("the GitHub accounts could not be signed in: {error}"))??;
    listed(signed, Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count })
}

/// `use_github_account`: the account of `login`, made the active one,
/// and kept as the choice. It answers `login` and `id`, and `name` and
/// `email`, which a commit is made with from now on.
pub async fn choose(parameters: Use) -> Result<Value, String> {
    let login = parameters.login.trim().to_string();
    if login.is_empty() {
        return Err("`login` is an account's login at GitHub, and is not empty".to_string());
    }
    let signed = tokio::spawn(sign_in(Some(login))).await.map_err(|error| format!("the GitHub account could not be chosen: {error}"))??;
    let account = signed.accounts.iter().find(|account| signed.active == Some(account.id)).ok_or("the account chosen is not among the accounts")?;
    let (name, email) = identity(account);
    Ok(json!({ "login": account.login, "id": account.id, "name": name, "email": email }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: i64, login: &str) -> Account {
        Account { id, login: login.to_string(), token: format!("token-of-{login}"), scopes: vec!["repo".to_string()] }
    }

    #[test]
    fn the_active_account_is_the_one_chosen_or_the_first() {
        let accounts = sorted(vec![account(3, "zoe"), account(1, "Bob"), account(2, "alice")]);
        assert_eq!(accounts.iter().map(|account| account.login.as_str()).collect::<Vec<_>>(), ["alice", "Bob", "zoe"]);
        // None chosen: the first by login.
        assert!(active(&accounts, None).is_some_and(|account| account.login == "alice"));
        // The one chosen, by its id.
        assert!(active(&accounts, Some(3)).is_some_and(|account| account.login == "zoe"));
        // One chosen that is gone: the first again.
        assert!(active(&accounts, Some(99)).is_some_and(|account| account.login == "alice"));
        // No account, none active.
        assert!(active(&[], Some(3)).is_none());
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
    fn a_page_of_the_accounts_has_no_token() {
        let accounts = sorted(vec![account(2, "bob"), account(1, "alice"), account(3, "carol")]);
        let signed = || Signed { accounts: accounts.clone(), active: Some(2) };
        let all = listed(signed(), Asked::default()).expect("the list");
        assert_eq!(
            all,
            json!({ "accounts": [
                { "login": "alice", "id": 1, "scopes": ["repo"], "active": false },
                { "login": "bob", "id": 2, "scopes": ["repo"], "active": true },
                { "login": "carol", "id": 3, "scopes": ["repo"], "active": false },
            ], "more_before": false, "more_after": false })
        );
        assert!(!all.to_string().contains("token"));
        let page = listed(signed(), Asked { after: Some("ALICE"), before: None, count: Some(1) }).expect("a page");
        assert_eq!(page["accounts"][0]["login"], "bob");
        assert_eq!((page["more_before"].clone(), page["more_after"].clone()), (json!(true), json!(true)));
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

    #[test]
    fn the_parameters_are_read() {
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<Use>(json!({ "login": "octocat" })).is_ok());
        assert!(serde_json::from_value::<Use>(json!({})).is_err());
        assert!(serde_json::from_value::<Use>(json!({ "login": "octocat", "token": "x" })).is_err());
    }
}
