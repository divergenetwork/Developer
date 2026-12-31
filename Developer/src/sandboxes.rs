//! The sandboxes this tool deployed, in the image's database.
//!
//! The civilization keeps the sandboxes themselves. What is kept here is
//! whose each one is, and what is still owed to it:
//!
//! 1. **A sandbox is an agent's**: the one that deployed it, by its
//!    template and its number, which the civilization states of every call
//!    and no agent can forge. An agent lists and deletes its own, and
//!    sees no other's.
//! 2. **It has the name its agent gave it**, and no two sandboxes of
//!    one agent have one name, whichever Developer tool deployed each:
//!    an agent tells its sandboxes apart by their names, which are
//!    what it has their tools under. So the name is one agent's
//!    across every namespace: see [`NAMES`]. Two agents may each have
//!    one named the same. The name is taken until the sandbox is
//!    deleted, and not before.
//! 3. **It is kept under this tool's namespace**, as the GitHub
//!    accounts are.
//! 4. **A row is written before the civilization is asked for anything**,
//!    and its `status` says how far that went: `deploying`, then
//!    `attached`, then `deleting`, and then the row is gone. So a
//!    sandbox half made or half deleted when the container stopped is
//!    found again, and finished.
//! 5. **It is known on the civilization by its template's id**: a sandbox
//!    is the one tool of that template, which whoever is given the
//!    template shares.
//! 6. **Each has its agent's reason**, for the deployment, and then for
//!    the deletion: what is asked again later is asked with it.
//! 7. **A deletion that was refused is not asked for again** until its
//!    agent asks: see [`reaper`](crate::reaper).

use diverge_sdk::container_proxy::inside::Client;
use sqlx::Row as _;
use sqlx::postgres::PgRow;

use crate::register::Registered;
use crate::store::{Store, failed};

/// The table: rule 4. `template` is null until the civilization has made
/// the sandbox's template.
pub const STATEMENT: &str = "create table if not exists sandboxes (
        namespace text not null,
        agent_template text not null,
        agent_index bigint not null,
        name text not null,
        template text,
        extra_memory bigint not null,
        extra_disk bigint not null,
        status text not null,
        waiting_on text,
        refused boolean not null default false,
        reason text not null,
        created timestamptz not null default now(),
        primary key (namespace, agent_template, agent_index, name)
    )";

/// Rule 2: an agent has one sandbox of a name, under any namespace.
/// An agent may have a Developer tool of each of two namespaces, and
/// the table's own key would let each deploy one of the same name.
pub const NAMES: &str = "create unique index if not exists sandboxes_names on sandboxes (agent_template, agent_index, name)";

/// A sandbox being made: the civilization has been asked, or is about to be.
pub const DEPLOYING: &str = "deploying";

/// A sandbox made, and its agent's to use.
pub const ATTACHED: &str = "attached";

/// A sandbox to be taken from its agent, as soon as the civilization lets
/// it be.
pub const DELETING: &str = "deleting";

/// How long a sandbox may be `deploying` before it is taken for one
/// whose deployment died with its container, in seconds. A deployment
/// is a handful of requests to the civilization.
const ABANDONED: i64 = 600;

/// An agent, as a sandbox is its: rule 1.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Owner {
    /// The agent's template, by id.
    pub template: String,
    /// The agent's number among the agents of that template.
    pub index: u64,
}

/// An agent as every message and every justification names it.
impl std::fmt::Display for Owner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.template, self.index)
    }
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
    /// Its template, by id, once that is made: rule 5.
    pub template: Option<String>,
    /// The memory asked for beyond the image's own, in bytes.
    pub extra_memory: u64,
    /// The disk asked for beyond the image's own, in bytes.
    pub extra_disk: u64,
    /// How far it has come: rule 4.
    pub status: String,
    /// Why it is not deleted yet, where it is to be.
    pub waiting_on: Option<String>,
    /// Whether that is a refusal: rule 7.
    pub refused: bool,
    /// Its agent's reason: rule 6.
    pub reason: String,
    /// When it was deployed, in seconds since 1970.
    pub created: i64,
}

/// The beginning of every read of a sandbox: what it selects.
macro_rules! select {
    () => {
        "select agent_template, agent_index, name, template, extra_memory, extra_disk, status, waiting_on, refused, reason, extract(epoch from created)::bigint as created from sandboxes"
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
        template: row.try_get("template")?,
        extra_memory: unsigned(row.try_get("extra_memory")?),
        extra_disk: unsigned(row.try_get("extra_disk")?),
        status: row.try_get("status")?,
        waiting_on: row.try_get("waiting_on")?,
        refused: row.try_get("refused")?,
        reason: row.try_get("reason")?,
        created: row.try_get("created")?,
    })
}

impl Store {
    /// Keep a sandbox that is about to be deployed: rule 4. `false`
    /// where its agent has one of that name already, under this
    /// namespace or any other, and nothing is kept: rule 2.
    pub async fn begin(&self, client: &Client, which: Which<'_>, extra_memory: u64, extra_disk: u64, reason: &str) -> Result<bool, String> {
        let kept = sqlx::query("insert into sandboxes (namespace, agent_template, agent_index, name, extra_memory, extra_disk, status, reason) values ($1, $2, $3, $4, $5, $6, $7, $8) on conflict do nothing")
            .bind(which.namespace)
            .bind(&which.owner.template)
            .bind(signed(which.owner.index))
            .bind(which.name)
            .bind(signed(extra_memory))
            .bind(signed(extra_disk))
            .bind(DEPLOYING)
            .bind(reason)
            .execute(self.pool(client).await?)
            .await
            .map_err(failed)?;
        Ok(kept.rows_affected() > 0)
    }

    /// Run `statement`, which changes the sandbox `which`: its first
    /// four parameters name the sandbox, and `text` is its fifth,
    /// where it has one.
    async fn change(&self, client: &Client, statement: &'static str, which: Which<'_>, text: Option<&str>) -> Result<(), String> {
        let mut query = sqlx::query(statement).bind(which.namespace).bind(&which.owner.template).bind(signed(which.owner.index)).bind(which.name);
        if let Some(text) = text {
            query = query.bind(text);
        }
        query.execute(self.pool(client).await?).await.map_err(failed)?;
        Ok(())
    }

    /// Keep the template the sandbox is made from.
    pub async fn place(&self, client: &Client, which: Which<'_>, template: &str) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set template = $5", named!()), which, Some(template)).await
    }

    /// The sandbox is its agent's to use: its deployment is done.
    pub async fn attached(&self, client: &Client, which: Which<'_>) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set status = $5", named!()), which, Some(ATTACHED)).await
    }

    /// The sandbox is to be deleted from here on, for `reason`: rules 6
    /// and 7.
    pub async fn deleting(&self, client: &Client, which: Which<'_>, reason: &str) -> Result<(), String> {
        self.change(client, concat!("update sandboxes set status = 'deleting', refused = false, waiting_on = null, reason = $5", named!()), which, Some(reason)).await
    }

    /// Why the sandbox is not deleted yet, and whether that is a
    /// refusal: rule 7.
    pub async fn waiting(&self, client: &Client, which: Which<'_>, why: &str, refused: bool) -> Result<(), String> {
        let statement = if refused { concat!("update sandboxes set status = 'deleting', refused = true, waiting_on = $5", named!()) } else { concat!("update sandboxes set waiting_on = $5", named!()) };
        self.change(client, statement, which, Some(why)).await
    }

    /// The sandbox is gone from the civilization: forget it, and free its
    /// name.
    pub async fn forget(&self, client: &Client, which: Which<'_>) -> Result<(), String> {
        self.change(client, concat!("delete from sandboxes", named!()), which, None).await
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

    /// Whether a sandbox that the tool `own` deployed is of the template
    /// `template`, however far it has come: what a request that says it
    /// is from one is held to. It answers that sandbox's name.
    pub async fn known(&self, client: &Client, own: &Registered, template: &str) -> Result<Option<String>, String> {
        sqlx::query_scalar("select name from sandboxes where namespace = $1 and agent_template = $2 and agent_index = $3 and template = $4")
            .bind(&own.arguments.namespace)
            .bind(&own.agent.template)
            .bind(signed(own.agent.index))
            .bind(template)
            .fetch_optional(self.pool(client).await?)
            .await
            .map_err(failed)
    }

    /// Every sandbox of `owner` that is owed a deletion: one that is
    /// `deleting` and was not refused, and one left `deploying` by a container that
    /// stopped part way. Another agent's are its own Developer tool's
    /// to delete: this one may take nothing from that agent.
    pub async fn owed(&self, client: &Client, namespace: &str, owner: &Owner) -> Result<Vec<Sandbox>, String> {
        let rows = sqlx::query(concat!(select!(), " where namespace = $1 and not refused and (status = $2 or (status = $3 and created < now() - make_interval(secs => $4))) and agent_template = $5 and agent_index = $6"))
            .bind(namespace)
            .bind(DELETING)
            .bind(DEPLOYING)
            .bind(ABANDONED as f64)
            .bind(&owner.template)
            .bind(signed(owner.index))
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
    fn an_agent_has_one_sandbox_of_a_name_whatever_the_namespace() {
        // The name is the agent's, with no namespace beside it.
        assert!(NAMES.contains("unique index") && NAMES.ends_with("on sandboxes (agent_template, agent_index, name)"));
        assert!(!NAMES.contains("namespace"));
    }

    #[test]
    fn a_sandbox_is_kept_with_its_template_and_nothing_else_of_the_civilizations() {
        for gone in ["tool_name", "\n        index bigint", "detached"] {
            assert!(!STATEMENT.contains(gone), "{gone}");
        }
        assert!(STATEMENT.contains("template text,"));
    }
}
