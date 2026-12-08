//! The sandboxes this tool deployed, in the image's database.
//!
//! The daemon keeps the sandboxes themselves. What is kept here is
//! whose each one is, and what is still owed to it:
//!
//! 1. **A sandbox is an agent's**: the one that deployed it, by its
//!    template and its number, which the daemon states of every call
//!    and no agent can forge. An agent lists and deletes its own, and
//!    sees no other's.
//! 2. **It has the name its agent gave it**, which is that agent's
//!    alone: two agents may each have one named the same. The name
//!    is taken until the sandbox is deleted from the daemon, and not
//!    before.
//! 3. **It is kept under this tool's namespace**, as the GitHub
//!    accounts are.
//! 4. **A row is written before the daemon is asked for anything**,
//!    and its `status` says how far that went: `deploying`, then
//!    `attached`, then `deleting`, and then the row is gone. So a
//!    sandbox half made or half deleted when the container stopped is
//!    found again, and finished.

use diverge_sdk::container_proxy::inside::Client;
use sqlx::Row as _;
use sqlx::postgres::PgRow;

use crate::store::{Store, failed};

/// The table: rule 4. `template` and `index` are null until the
/// daemon has made that much of the sandbox.
pub const STATEMENT: &str = "create table if not exists sandboxes (
        namespace text not null,
        agent_template text not null,
        agent_index bigint not null,
        name text not null,
        tool_name text not null,
        template text,
        index bigint,
        extra_memory bigint not null,
        extra_disk bigint not null,
        status text not null,
        detached boolean not null default false,
        waiting_on text,
        created timestamptz not null default now(),
        primary key (namespace, agent_template, agent_index, name)
    )";

/// A sandbox being made: the daemon has been asked, or is about to be.
pub const DEPLOYING: &str = "deploying";

/// A sandbox made, and attached to its agent.
pub const ATTACHED: &str = "attached";

/// A sandbox to be deleted, as soon as the daemon lets it be.
pub const DELETING: &str = "deleting";

/// How long a sandbox may be `deploying` before it is taken for one
/// whose deployment died with its container, in seconds. A deployment
/// is a handful of requests to the daemon.
const ABANDONED: i64 = 600;

/// An agent, as a sandbox is its: rule 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// The agent's template, by id.
    pub template: String,
    /// The agent's number among the agents of that template.
    pub index: u64,
}

/// Which sandbox: the one of that name, of that agent, under that
/// namespace.
#[derive(Debug, Clone, Copy)]
pub struct Which<'a> {
    /// This tool's namespace.
    pub namespace: &'a str,
    /// Whose it is.
    pub owner: &'a Owner,
    /// The name its agent gave it.
    pub name: &'a str,
}

/// One sandbox, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sandbox {
    /// Whose it is.
    pub owner: Owner,
    /// The name its agent gave it.
    pub name: String,
    /// The name it has on the daemon, which no other tool has.
    pub tool_name: String,
    /// Its template, by id, once that is made.
    pub template: Option<String>,
    /// Its number among the tools of that template, once it is made.
    pub index: Option<u64>,
    /// The memory asked for beyond the image's own, in bytes.
    pub extra_memory: u64,
    /// The disk asked for beyond the image's own, in bytes.
    pub extra_disk: u64,
    /// How far it has come: rule 4.
    pub status: String,
    /// Whether it has been detached from its agent.
    pub detached: bool,
    /// Why it is not deleted yet, where it is to be.
    pub waiting_on: Option<String>,
    /// When it was deployed, in seconds since 1970.
    pub created: i64,
}

impl Sandbox {
    /// Its template and its number, where the daemon has made it.
    pub fn placed(&self) -> Option<(&str, u64)> {
        Some((self.template.as_deref()?, self.index?))
    }
}

/// The beginning of every read of a sandbox: what it selects.
macro_rules! select {
    () => {
        "select agent_template, agent_index, name, tool_name, template, index, extra_memory, extra_disk, status, detached, waiting_on, extract(epoch from created)::bigint as created from sandboxes"
    };
}

/// The end of every change to one sandbox: which one, by the first
/// four parameters.
macro_rules! named {
    () => {
        " where namespace = $1 and agent_template = $2 and agent_index = $3 and name = $4"
    };
}

/// A number the database keeps signed, as it is: none is ever
/// negative.
fn unsigned(number: i64) -> u64 {
    u64::try_from(number).unwrap_or(0)
}

/// A number, as the database keeps it.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// A row, read.
fn read(row: &PgRow) -> Result<Sandbox, sqlx::Error> {
    Ok(Sandbox {
        owner: Owner { template: row.try_get("agent_template")?, index: unsigned(row.try_get("agent_index")?) },
        name: row.try_get("name")?,
        tool_name: row.try_get("tool_name")?,
        template: row.try_get("template")?,
        index: row.try_get::<Option<i64>, _>("index")?.map(unsigned),
        extra_memory: unsigned(row.try_get("extra_memory")?),
        extra_disk: unsigned(row.try_get("extra_disk")?),
        status: row.try_get("status")?,
        detached: row.try_get("detached")?,
        waiting_on: row.try_get("waiting_on")?,
        created: row.try_get("created")?,
    })
}

impl Store {
    /// Keep a sandbox that is about to be deployed: rule 4. `false`
    /// where its agent has one of that name already, and nothing is
    /// kept.
    pub async fn begin(&self, client: &Client, which: Which<'_>, tool_name: &str, extra_memory: u64, extra_disk: u64) -> Result<bool, String> {
        let kept = sqlx::query("insert into sandboxes (namespace, agent_template, agent_index, name, tool_name, extra_memory, extra_disk, status) values ($1, $2, $3, $4, $5, $6, $7, $8) on conflict do nothing")
            .bind(which.namespace)
            .bind(&which.owner.template)
            .bind(signed(which.owner.index))
            .bind(which.name)
            .bind(tool_name)
            .bind(signed(extra_memory))
            .bind(signed(extra_disk))
            .bind(DEPLOYING)
            .execute(self.pool(client).await?)
            .await
            .map_err(failed)?;
        Ok(kept.rows_affected() > 0)
    }

    /// Run `statement`, which changes the sandbox `which`: its first
    /// four parameters name the sandbox, and `text` and
    /// `number` are its fifth and sixth, where it has them.
    async fn change(&self, client: &Client, statement: &'static str, which: Which<'_>, text: Option<&str>, number: Option<Option<i64>>) -> Result<(), String> {
        let mut query = sqlx::query(statement).bind(which.namespace).bind(&which.owner.template).bind(signed(which.owner.index)).bind(which.name);
        if let Some(text) = text {
            query = query.bind(text);
        }
        if let Some(number) = number {
            query = query.bind(number);
        }
        query.execute(self.pool(client).await?).await.map_err(failed)?;
        Ok(())
    }

    /// Keep the template the sandbox is made from, and its number once
    /// the daemon has made it.
    pub async fn place(&self, client: &Client, which: Which<'_>, template: &str, index: Option<u64>) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set template = $5, index = $6", named!()), which, Some(template), Some(index.map(signed))).await
    }

    /// The sandbox is attached to its agent: its deployment is done.
    pub async fn attached(&self, client: &Client, which: Which<'_>) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set status = $5", named!()), which, Some(ATTACHED), None).await
    }

    /// The sandbox is to be deleted, from here on.
    pub async fn deleting(&self, client: &Client, which: Which<'_>) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set status = $5", named!()), which, Some(DELETING), None).await
    }

    /// The sandbox is detached from its agent.
    pub async fn detached(&self, client: &Client, which: Which<'_>) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set detached = true", named!()), which, None, None).await
    }

    /// Why the sandbox is not deleted yet.
    pub async fn waiting(&self, client: &Client, which: Which<'_>, why: &str) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set waiting_on = $5", named!()), which, Some(why), None).await
    }

    /// The sandbox is gone from the daemon: forget it, and free its
    /// name.
    pub async fn forget(&self, client: &Client, which: Which<'_>) -> Result<(), String> {
        self.change(client, concat!("delete from sandboxes", named!()), which, None, None).await
    }

    /// Every sandbox of `owner`, sorted by name: rule 1.
    pub async fn of(&self, client: &Client, namespace: &str, owner: &Owner) -> Result<Vec<Sandbox>, String> {
        let rows = sqlx::query(concat!(select!(), " where namespace = $1 and agent_template = $2 and agent_index = $3")).bind(namespace).bind(&owner.template).bind(signed(owner.index)).fetch_all(self.pool(client).await?).await.map_err(failed)?;
        let mut sandboxes = rows.iter().map(read).collect::<Result<Vec<_>, _>>().map_err(failed)?;
        sandboxes.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(sandboxes)
    }

    /// The sandbox `name` of `owner`, where it has one.
    pub async fn one(&self, client: &Client, which: Which<'_>) -> Result<Option<Sandbox>, String> {
        Ok(self.of(client, which.namespace, which.owner).await?.into_iter().find(|sandbox| sandbox.name == which.name))
    }

    /// Every sandbox of the namespace that is owed a deletion: one
    /// that is `deleting`, and one left `deploying` by a container
    /// that stopped part way.
    pub async fn owed(&self, client: &Client, namespace: &str) -> Result<Vec<Sandbox>, String> {
        let rows = sqlx::query(concat!(select!(), " where namespace = $1 and (status = $2 or (status = $3 and created < now() - make_interval(secs => $4)))"))
            .bind(namespace)
            .bind(DELETING)
            .bind(DEPLOYING)
            .bind(ABANDONED as f64)
            .fetch_all(self.pool(client).await?)
            .await
            .map_err(failed)?;
        rows.iter().map(read).collect::<Result<Vec<_>, _>>().map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sandbox_is_kept_by_its_namespace_its_agent_and_its_name() {
        assert!(STATEMENT.contains("primary key (namespace, agent_template, agent_index, name)"));
    }

    #[test]
    fn a_sandbox_is_placed_once_both_are_known() {
        let sandbox = |template: Option<&str>, index| Sandbox { owner: Owner { template: "a".to_string(), index: 0 }, name: "main".to_string(), tool_name: "sandbox-main-0".to_string(), template: template.map(str::to_string), index, extra_memory: 0, extra_disk: 0, status: DEPLOYING.to_string(), detached: false, waiting_on: None, created: 0 };
        assert_eq!(sandbox(None, None).placed(), None);
        assert_eq!(sandbox(Some("t"), None).placed(), None);
        assert_eq!(sandbox(Some("t"), Some(3)).placed(), Some(("t", 3)));
    }
}
