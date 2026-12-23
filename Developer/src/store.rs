//! The GitHub accounts, in the image's database.
//!
//! An account is one GitHub user, and what the tool keeps of one is
//! the token its sign-in ended with, which is the account: whoever
//! holds it can do what the account can, within the token's scopes.
//!
//! The proxy beside the program serves it Postgres in three scopes.
//! The accounts are in `Image`, which every Developer tool of this
//! image on the civilization reaches, and each is kept under a
//! **namespace**, the one its tool was made with. So two tools of one
//! namespace keep the same accounts, and two of different namespaces
//! share none.
//!
//! The rules:
//!
//! 1. **An account is its GitHub id, in a namespace.** The id is a
//!    number that never changes. One GitHub user signed in under two
//!    namespaces is two accounts, each with its own token.
//!    A caller names one by its `login`, the name GitHub knows it by,
//!    which a user may change: the login kept is the one it had when
//!    it last signed in here.
//! 2. **Signing in again replaces.** The row of that id takes the new
//!    token, the scopes it has, and the login the user has now.
//! 3. **A token does not expire.** GitHub's, of this kind, is good
//!    until it is revoked, so nothing here renews one.
//! 4. **No token leaves by a list.** [`Account`] has none. The one
//!    way out is [`Store::held`], which the API answers: see
//!    [`api`](crate::api).

use diverge_sdk::container_proxy::inside::{Client, Scope};
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row as _};
use tokio::sync::OnceCell;

use crate::github::{Granted, User};
use crate::page::{self, Asked};

/// Every statement that makes the table, in order; each `if not
/// exists`, so ensuring it again changes nothing.
const STATEMENTS: [&str; 12] = [
    "create table if not exists github_accounts (
        namespace text not null,
        id bigint not null,
        login text not null,
        token text not null,
        scopes text not null,
        added timestamptz not null default now(),
        primary key (namespace, id)
    )",
    // The sandboxes this tool deployed: see `sandboxes`.
    crate::sandboxes::STATEMENT,
    crate::sandboxes::NAMES,
    // The images its agents pushed: see `owned`.
    crate::owned::IMAGES,
    crate::owned::BROUGHT,
    // What its agents made through it: see `made`.
    crate::made::MADE,
    crate::made::TEMPLATES,
    crate::made::NAMES,
    crate::made::CREATED,
    // The usage trackers its agents started, and their samples: see
    // `usage`.
    crate::usage::TRACKERS,
    crate::usage::OWNERS,
    crate::usage::SAMPLES,
];

/// How many connections the pool has at most.
const CONNECTIONS: u32 = 8;

/// How many times the table is ensured before giving up. Two programs
/// that make the same table at the same instant can have one of them
/// refused, though each said `if not exists`; asked again, it finds
/// the table there.
const ENSURED: usize = 3;

/// One account, as the tool lists it: no token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    /// Its login at GitHub, as it was when it last signed in here:
    /// what a caller names it by.
    pub login: String,
    /// Its id at GitHub, which never changes.
    pub id: i64,
    /// What its token may do: GitHub's scopes, each once.
    pub scopes: Vec<String>,
    /// When it was first signed in here, in seconds since 1970.
    pub added: i64,
}

/// One account, as the API answers it: with its token, which is the
/// account.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Held {
    /// Its id at GitHub, which never changes.
    pub id: i64,
    /// Its login at GitHub, as it was when it last signed in here.
    pub login: String,
    /// Its token.
    pub token: String,
    /// What its token may do: GitHub's scopes, each once.
    pub scopes: Vec<String>,
}

/// A failure of the database, said.
pub fn failed(error: sqlx::Error) -> String {
    format!("the tool's database could not be reached: {error}")
}

/// The pool, made and the table ensured on first use. A failure
/// leaves nothing behind, so the next use tries again.
#[derive(Default)]
pub struct Store {
    pool: OnceCell<PgPool>,
}

impl Store {
    /// The pool, through the proxy's loopback pgwire.
    pub(crate) async fn pool(&self, client: &Client) -> Result<&PgPool, String> {
        self.pool
            .get_or_try_init(|| async {
                let pool = PgPoolOptions::new().max_connections(CONNECTIONS).connect(&client.postgres_url(Scope::Image)).await?;
                let mut attempt = 1;
                loop {
                    let ensured = async {
                        for statement in STATEMENTS {
                            sqlx::query(statement).execute(&pool).await?;
                        }
                        Ok::<_, sqlx::Error>(())
                    };
                    match ensured.await {
                        Ok(()) => break,
                        Err(error) if attempt == ENSURED => return Err(error),
                        Err(_) => attempt += 1,
                    }
                }
                Ok(pool)
            })
            .await
            .map_err(failed)
    }

    /// The page of the accounts kept under `namespace` that is `asked`
    /// for, sorted by login without regard to case, and whether there
    /// are accounts before the page and after it.
    pub async fn list(&self, client: &Client, namespace: &str, asked: Asked<'_>) -> Result<(Vec<Account>, bool, bool), String> {
        let rows = sqlx::query("select id, login, scopes, extract(epoch from added)::bigint as added from github_accounts where namespace = $1").bind(namespace).fetch_all(self.pool(client).await?).await.map_err(failed)?;
        let mut accounts: Vec<(String, Account)> = rows
            .iter()
            .map(|row| {
                let (login, scopes): (String, String) = (row.try_get("login")?, row.try_get("scopes")?);
                Ok((login.to_lowercase(), Account { login, id: row.try_get("id")?, scopes: scopes.split_whitespace().map(str::to_string).collect(), added: row.try_get("added")? }))
            })
            .collect::<Result<_, sqlx::Error>>()
            .map_err(failed)?;
        accounts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        // A cursor is a login, and is placed as the list is sorted.
        let folded = Asked { after: None, before: None, count: asked.count };
        let (after, before) = (asked.after.map(str::to_lowercase), asked.before.map(str::to_lowercase));
        let asked = Asked { after: after.as_deref(), before: before.as_deref(), ..folded };
        let (page, more_before, more_after) = page::cut(accounts, asked, |sorted, cursor| page::by_key(sorted, cursor, |(folded, _)| folded))?;
        Ok((page.into_iter().map(|(_, account)| account).collect(), more_before, more_after))
    }

    /// Every account kept under `namespace`, each with its token,
    /// sorted by login without regard to case: rule 4.
    pub async fn held(&self, client: &Client, namespace: &str) -> Result<Vec<Held>, String> {
        let rows = sqlx::query("select id, login, token, scopes from github_accounts where namespace = $1").bind(namespace).fetch_all(self.pool(client).await?).await.map_err(failed)?;
        let mut held: Vec<Held> = rows
            .iter()
            .map(|row| {
                let scopes: String = row.try_get("scopes")?;
                Ok(Held { id: row.try_get("id")?, login: row.try_get("login")?, token: row.try_get("token")?, scopes: scopes.split_whitespace().map(str::to_string).collect() })
            })
            .collect::<Result<_, sqlx::Error>>()
            .map_err(failed)?;
        held.sort_by(|a, b| a.login.to_lowercase().cmp(&b.login.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
        Ok(held)
    }

    /// Keep the account `user` under `namespace`, with the token
    /// `granted`: rule 2.
    pub async fn add(&self, client: &Client, namespace: &str, user: &User, granted: &Granted) -> Result<(), String> {
        sqlx::query(
            "insert into github_accounts (namespace, id, login, token, scopes) values ($1, $2, $3, $4, $5)
             on conflict (namespace, id) do update set login = excluded.login, token = excluded.token, scopes = excluded.scopes",
        )
        .bind(namespace)
        .bind(user.id)
        .bind(&user.login)
        .bind(&granted.token)
        .bind(&granted.scopes)
        .execute(self.pool(client).await?)
        .await
        .map_err(failed)?;
        Ok(())
    }

    /// Forget the account under `namespace` whose login is `login`,
    /// without regard to case: whether there was one. Its token is
    /// deleted here and revoked nowhere: at GitHub it is good until it
    /// is revoked there.
    pub async fn remove(&self, client: &Client, namespace: &str, login: &str) -> Result<bool, String> {
        let removed = sqlx::query("delete from github_accounts where namespace = $1 and lower(login) = lower($2)").bind(namespace).bind(login).execute(self.pool(client).await?).await.map_err(failed)?;
        Ok(removed.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_kept_by_its_namespace_and_its_id() {
        assert!(STATEMENTS[0].contains("primary key (namespace, id)"));
    }

    #[test]
    fn an_account_is_held_with_its_token() {
        let held = Held { id: 583231, login: "octocat".to_string(), token: "a-token".to_string(), scopes: vec!["repo".to_string()] };
        assert_eq!(serde_json::to_value(&held).expect("JSON"), serde_json::json!({ "id": 583231, "login": "octocat", "token": "a-token", "scopes": ["repo"] }));
    }

    #[test]
    fn an_account_is_listed_with_no_token() {
        let account = Account { login: "octocat".to_string(), id: 583231, scopes: vec!["repo".to_string(), "workflow".to_string()], added: 7 };
        assert_eq!(serde_json::to_value(&account).expect("JSON"), serde_json::json!({ "login": "octocat", "id": 583231, "scopes": ["repo", "workflow"], "added": 7 }));
    }
}
