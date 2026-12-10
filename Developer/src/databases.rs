//! `list_databases`, `query_database` and `delete_database`: the
//! Postgres databases of what the calling agent owns.
//!
//! Every container reaches three databases, one for each scope: its
//! own, `instance`; the one every container of its template shares,
//! `template`; and the one every container of its image shares,
//! `image`. The daemon calls each a compartment.
//!
//! The rules:
//!
//! 1. **A database is the caller's where it is the database of
//!    something the caller owns**: an agent or a standalone tool it
//!    made, or a dependency tool that an agent it made declares,
//!    however long that tool has been there. See
//!    [`target`](crate::target).
//! 2. **A database is named by what it is of, and its scope.** One
//!    that several things share is the same database, whichever of
//!    them it is named by, and is listed once.
//! 3. **A shared dependency tool has no `instance` database**: its
//!    `template` database is the one its containers share.
//! 4. **A database is there only once its program has opened it.** The
//!    daemon makes one at its first connection. One never opened is
//!    listed as not made, and is neither queried nor deleted.
//! 5. **This tool did not make it, so it tags it** with its own tag
//!    once the caller is shown to own it, and reaches it by that tag:
//!    see [`register`](crate::register).
//! 6. **A query runs as the database's owner**, with nothing refused
//!    and nothing read on the way: see [`pg`](crate::pg).
//! 7. **A query may name a target**: another database of the caller's,
//!    and a table. Its result is then put into a new table of that
//!    name there, and is not answered. A table of that name already
//!    there is an error, and nothing is done.
//! 8. **The daemon deletes what it lets be deleted**: a dependency
//!    tool's `template` database once no agent declares that tool, and
//!    an `image` database once no template uses that image. Every
//!    other goes with what it is of.

use std::collections::{HashMap, HashSet};

use diverge_sdk::daemon::endpoints::postgres::Container;
use diverge_sdk::daemon::endpoints::postgres::compartments::{self as daemon, Compartment, Kind as Family};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::made::{self, Kind};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::pg::{self, Failure, Outward};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached, Target};
use crate::{dependencies, register, templates};

/// How many rows a query answers at most, where it says no other.
const ROWS: u64 = 500;

/// Which of a container's three databases: rule 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The container's own.
    Instance,
    /// The one every container of its template shares.
    Template,
    /// The one every container of its image shares.
    Image,
}

impl Scope {
    /// The three, in the order they are listed in.
    const ALL: [Scope; 3] = [Scope::Instance, Scope::Template, Scope::Image];

    /// What it is written as.
    fn word(self) -> &'static str {
        match self {
            Scope::Instance => "instance",
            Scope::Template => "template",
            Scope::Image => "image",
        }
    }
}

/// A database, as a caller names it: rule 2.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Named {
    /// What it is a database of: `{"type": "agent", "template",
    /// "index"}`, `{"type": "standalone_tool", "template", "index"}`,
    /// or `{"type": "dependency_tool", "template", "owner"}`, `owner`
    /// the agent whose own it is, absent for one that agents share.
    pub of: Target,
    /// Which of its three: `instance`, its own; `template`, the one
    /// every container of its template shares; `image`, the one every
    /// container of its image shares.
    pub scope: Scope,
}

/// `list_databases`'s parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the databases of this one thing. Absent, of
    /// everything the calling agent owns.
    #[serde(default)]
    pub of: Option<Target>,
    /// List only the ones after this one: its `of` and its `scope`.
    /// The last of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<Named>,
    /// List only the ones before this one. Alone, it asks for the page
    /// that ends just before it.
    #[serde(default)]
    pub before: Option<Named>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// Where a query's result is put: rule 7.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Carry {
    /// The database the table is made in: one the calling agent owns.
    pub database: Named,
    /// The name of the table to make there, which no table there has.
    pub table: String,
}

/// `query_database`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Query {
    /// The database the SQL runs in.
    pub database: Named,
    /// The SQL, with its values written in it: there are no
    /// parameters. Several statements, separated by `;`, run as one
    /// transaction where no statement says otherwise. With a `target`,
    /// exactly one statement, which answers rows.
    pub sql: String,
    /// How many rows to answer at most, over every statement. Absent,
    /// 500. Not with a `target`.
    #[serde(default)]
    pub max_rows: Option<u64>,
    /// Put the result into a new table of another database, and answer
    /// none of it: rule 7.
    #[serde(default)]
    pub target: Option<Carry>,
}

/// `delete_database`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The database to delete.
    pub database: Named,
}

/// The compartment that is the database of `scope` of `reached`:
/// rules 2 and 3. `image` is the image of `reached`, by digest, which
/// the `image` scope is named by.
fn compartment(reached: &Reached, scope: Scope, image: Option<&str>) -> Result<Compartment, String> {
    match (scope, reached) {
        (Scope::Instance, Reached::Agent { template, index }) => Ok(Compartment::Instance(Container::Agent(target::agent(template, *index)))),
        (Scope::Instance, Reached::Tool { template, index }) => Ok(Compartment::Instance(Container::Tool(target::tool(template, *index)))),
        (Scope::Instance, Reached::Dependency { template, owner: Some(owner) }) => Ok(Compartment::Instance(Container::Dependency(target::dependency(template, Some(owner))))),
        // Rule 3.
        (Scope::Instance, Reached::Dependency { owner: None, .. }) => Err(format!("{} has no `instance` database: its `template` database is the one its containers share", reached.called())),
        (Scope::Template, Reached::Agent { template, .. }) => Ok(Compartment::Template { kind: Family::Agent, template: template.clone() }),
        (Scope::Template, Reached::Tool { template, .. }) => Ok(Compartment::Template { kind: Family::StandaloneTool, template: template.clone() }),
        (Scope::Template, Reached::Dependency { template, .. }) => Ok(Compartment::Template { kind: Family::DependencyTool, template: template.clone() }),
        (Scope::Image, _) => match image {
            Some(digest) => Ok(Compartment::Image { digest: digest.to_string() }),
            None => Err(format!("the image of {} is not known: its template is gone", reached.called())),
        },
    }
}

/// The image of `reached`, by digest: what its `image` database is
/// named by.
async fn image(state: &Shared, reached: &Reached) -> Result<String, String> {
    let digest = match reached {
        Reached::Agent { template, .. } => templates::agent::read(state, template).await?.map(|listed| listed.template.image.digest),
        Reached::Tool { template, .. } => templates::tool::read(state, template).await?.map(|listed| listed.template.image.digest),
        Reached::Dependency { template, owner } => dependencies::read(state, &(template.clone(), owner.clone())).await?.map(|listed| listed.template.image.digest),
    };
    digest.ok_or_else(|| format!("the image of {} is not known: the daemon no longer has its template", reached.called()))
}

/// Tag the database `compartment`: rule 5. `false` where the daemon
/// has none such: rule 4.
async fn tag(state: &Shared, compartment: &Compartment) -> Result<bool, String> {
    use daemon::tag::client::execute::execute;
    use daemon::tag::client::request::Frame as Request;
    use daemon::tag::server::response::Frame as Answer;
    let request = &Request { compartment: compartment.clone(), tags: vec![register::tag()?], relay: None };
    match state.daemon.open(&state.client, "the database", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Tagged => Ok(true),
        Answer::NotFound => Ok(false),
        Answer::Forbidden => Err("the daemon does not let this tool tag that database".to_string()),
        Answer::Error(error) => Err(format!("the database could not be tagged: {}", error.0)),
    }
}

/// The database `compartment`, as the daemon has it.
async fn read(state: &Shared, compartment: &Compartment) -> Result<Option<daemon::list::server::response::Listed>, String> {
    use daemon::get::client::execute::execute;
    use daemon::get::client::request::Frame as Request;
    use daemon::get::server::response::Frame as Answer;
    let request = &Request { compartment: compartment.clone(), relay: None };
    match state.daemon.open(&state.client, "the database", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Found(listed) => Ok(Some(listed)),
        Answer::NotFound => Ok(None),
        Answer::Forbidden => Err("the daemon does not let this tool read that database".to_string()),
        Answer::Error(error) => Err(format!("the database could not be read: {}", error.0)),
    }
}

/// The daemon's end of a connection into a database: where what a
/// Postgres client writes is sent.
struct Carried(daemon::connect::client::execute::Connection);

impl Outward for Carried {
    async fn send(&self, bytes: &[u8]) -> Result<(), String> {
        self.0.send(bytes).await.map_err(|error| error.to_string())
    }

    async fn close(&self) {
        let _ = self.0.close().await;
    }
}

/// A Postgres client in the database `compartment`: rule 6.
async fn connect(state: &Shared, compartment: &Compartment) -> Result<(tokio_postgres::Client, Failure), String> {
    use daemon::connect::client::execute::execute;
    use daemon::connect::client::request::Frame as Request;
    use daemon::connect::server::response::Frame as Answer;
    let request = &Request { compartment: compartment.clone(), relay: None };
    let (answers, connection) = state.daemon.open(&state.client, "the database", |handle| async move { execute(&handle, request).await }).await?;
    let inward = answers.map(|answer| match answer {
        Ok(Answer::Bytes(bytes)) => Ok(bytes),
        Ok(Answer::NotFound) => Err("the daemon has no such database".to_string()),
        Ok(Answer::Forbidden) => Err("the daemon does not let this tool connect to that database".to_string()),
        Ok(Answer::Error(error)) => Err(error.0.to_string()),
        Err(error) => Err(error.to_string()),
    });
    let (stream, failure) = pg::carried(Carried(connection), inward);
    let client = pg::client(stream, &failure).await.map_err(|why| format!("the database could not be connected to: {why}"))?;
    Ok((client, failure))
}

/// The database `named`, where it is `owner`'s and is made, tagged:
/// rules 1 to 5.
async fn reach(state: &Shared, owner: &Owner, named: &Named) -> Result<(Reached, Compartment), String> {
    // Rule 1.
    let reached = target::reach(state, owner, &named.of).await?;
    let image = match named.scope {
        Scope::Image => Some(image(state, &reached).await?),
        _ => None,
    };
    let compartment = compartment(&reached, named.scope, image.as_deref())?;
    // Rules 4 and 5.
    if !tag(state, &compartment).await? {
        return Err(format!("the `{}` database of {} is not made yet: a database is made when its program first opens it", named.scope.word(), reached.called()));
    }
    Ok((reached, compartment))
}

/// Where a thing stands in the order databases are listed in: agents,
/// then standalone tools, then dependency tools, each by template and
/// by number.
fn place(reached: &Reached, scope: Scope) -> String {
    let thing = match reached {
        Reached::Agent { template, index } => format!("0\n{template}\n{index:020}"),
        Reached::Tool { template, index } => format!("1\n{template}\n{index:020}"),
        Reached::Dependency { template, owner: None } => format!("2\n{template}\n"),
        Reached::Dependency { template, owner: Some((agent, index)) } => format!("2\n{template}\n{agent}\n{index:020}"),
    };
    format!("{thing}\n{}", Scope::ALL.iter().position(|one| *one == scope).unwrap_or_default())
}

/// What a caller's naming of a thing would reach, were it the
/// caller's: what a cursor is placed by.
fn supposed(target: &Target) -> Reached {
    match target {
        Target::Agent { template, index } => Reached::Agent { template: template.trim().to_string(), index: *index },
        Target::StandaloneTool { template, index } => Reached::Tool { template: template.trim().to_string(), index: *index },
        Target::DependencyTool { template, owner } => Reached::Dependency { template: template.trim().to_string(), owner: owner.as_ref().map(|at| (at.template.trim().to_string(), at.index)) },
    }
}

/// Everything of `owner`'s that has databases, each with its image, by
/// digest, where that is known: rule 1.
async fn things(state: &Shared, owner: &Owner, of: Option<&Target>) -> Result<Vec<(Reached, Option<String>)>, String> {
    if let Some(of) = of {
        let reached = target::reach(state, owner, of).await?;
        let image = image(state, &reached).await.ok();
        return Ok(vec![(reached, image)]);
    }
    let whose = Whose { namespace: register::namespace()?, owner };
    let pool = state.store.pool(&state.client).await?;
    let mut things = Vec::new();
    let distinct = |made: &[made::Made]| made.iter().map(|made| made.template.clone()).collect::<HashSet<_>>().into_iter().collect::<Vec<_>>();
    let agents = made::instances(pool, whose, Kind::Agent, None).await?;
    let images: HashMap<String, String> = templates::agent::listed(state, &distinct(&agents)).await?.into_iter().map(|listed| (listed.id, listed.template.image.digest)).collect();
    things.extend(agents.iter().filter_map(|made| made.index.map(|index| (Reached::Agent { template: made.template.clone(), index }, images.get(&made.template).cloned()))));
    let tools = made::instances(pool, whose, Kind::Tool, None).await?;
    let images: HashMap<String, String> = templates::tool::listed(state, &distinct(&tools)).await?.into_iter().map(|listed| (listed.id, listed.template.image.digest)).collect();
    things.extend(tools.iter().filter_map(|made| made.index.map(|index| (Reached::Tool { template: made.template.clone(), index }, images.get(&made.template).cloned()))));
    let declared: Vec<dependencies::Named> = dependencies::declared(state, whose, None).await?.into_iter().map(|(_, named)| named).collect();
    for listed in dependencies::listed(state, &declared).await? {
        let (template, owner) = dependencies::named(&listed);
        things.push((Reached::Dependency { template, owner }, Some(listed.template.image.digest)));
    }
    Ok(things)
}

/// `list_databases`: a page of the databases of what `owner` owns, as
/// `databases`, with `more_before` and `more_after`. Each is named by
/// `of` and `scope`, and says whether it is `made`; one that is says
/// when it was `created`, how many `connections` are open in it, and
/// whether it is `deletable`. Rules 1 to 5.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let things = things(state, owner, parameters.of.as_ref()).await?;
    let mut all: Vec<(String, Reached, Scope, Compartment)> = Vec::new();
    for (reached, image) in &things {
        for scope in Scope::ALL {
            // Rule 3, and a thing whose image is not known.
            if let Ok(compartment) = compartment(reached, scope, image.as_deref()) {
                all.push((place(reached, scope), reached.clone(), scope, compartment));
            }
        }
    }
    // Rule 2: one that several things share is listed once.
    all.sort_by(|one, other| one.0.cmp(&other.0));
    let mut seen = HashSet::new();
    all.retain(|(_, _, _, compartment)| seen.insert(compartment.clone()));
    let cursor = |named: &Option<Named>| named.as_ref().map(|named| place(&supposed(&named.of), named.scope));
    let (after, before) = (cursor(&parameters.after), cursor(&parameters.before));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(all, asked, |sorted, cursor| page::by_key(sorted, cursor, |(place, _, _, _)| place.as_str()))?;
    let mut databases = Vec::with_capacity(page.len());
    for (_, reached, scope, compartment) in &page {
        let mut database = Map::new();
        database.insert("of".to_string(), reached.named());
        database.insert("scope".to_string(), json!(scope.word()));
        // Rules 4 and 5.
        let listed = if tag(state, compartment).await? { read(state, compartment).await? } else { None };
        database.insert("made".to_string(), json!(listed.is_some()));
        if let Some(listed) = listed {
            database.insert("created".to_string(), json!(listed.created));
            database.insert("connections".to_string(), json!(listed.connections));
            database.insert("deletable".to_string(), json!(listed.deletable));
        }
        databases.push(Value::Object(database));
    }
    Ok(page::answered("databases", databases, more_before, more_after))
}

/// What is wrong with `table` as the name of a table, if anything.
fn refused(table: &str) -> Option<String> {
    let fit = !table.is_empty() && table.len() <= 63 && !table.contains('\0');
    (!fit).then(|| format!("`table` is the name of the table to make, 1 to 63 bytes, and {table:?} is not"))
}

/// `query_database`: rules 1 to 7.
pub async fn query(state: &Shared, owner: &Owner, parameters: Query) -> Result<Value, String> {
    if parameters.sql.trim().is_empty() {
        return Err("`sql` is the SQL to run, and is not empty".to_string());
    }
    if parameters.max_rows == Some(0) {
        return Err("`max_rows` is how many rows to answer at most, and is at least 1".to_string());
    }
    if let Some(into) = &parameters.target {
        if parameters.max_rows.is_some() {
            return Err("`max_rows` bounds what is answered, and with a `target` no rows are answered".to_string());
        }
        if let Some(why) = refused(into.table.trim()) {
            return Err(why);
        }
    }
    let (reached, compartment) = reach(state, owner, &parameters.database).await?;
    let within = format!("the `{}` database of {}", parameters.database.scope.word(), reached.called());
    match &parameters.target {
        None => {
            let (client, failure) = connect(state, &compartment).await?;
            pg::answer(&client, &failure, &parameters.sql, parameters.max_rows.unwrap_or(ROWS)).await.map_err(|why| format!("the SQL did not run in {within}: {why}"))
        }
        // Rule 7.
        Some(into) => {
            let (reached_target, target) = reach(state, owner, &into.database).await?;
            let (source, source_failure) = connect(state, &compartment).await?;
            let (mut target, target_failure) = connect(state, &target).await?;
            let mut put = pg::carry((&source, &source_failure), (&mut target, &target_failure), &parameters.sql, into.table.trim()).await.map_err(|why| format!("the result of the query in {within} was not put into the `{}` database of {}, and no table was made: {why}", into.database.scope.word(), reached_target.called()))?;
            put["database"] = json!({ "of": reached_target.named(), "scope": into.database.scope.word() });
            Ok(put)
        }
    }
}

/// Why the daemon does not delete the database of `scope` of
/// `reached`: rule 8.
fn kept(reached: &Reached, scope: Scope) -> String {
    match (scope, reached) {
        (Scope::Instance, _) => format!("it is {}'s own, and goes when that is deleted", reached.called()),
        (Scope::Template, Reached::Dependency { .. }) => "an agent still declares that dependency tool: it is deleted once none does".to_string(),
        (Scope::Template, _) => "it is its template's, and goes when the template is deleted".to_string(),
        (Scope::Image, _) => "a template still uses that image: it is deleted once none does".to_string(),
    }
}

/// `delete_database`: rules 1 to 5 and 8. The answer is `deleted`,
/// true.
pub async fn delete(state: &Shared, owner: &Owner, parameters: Delete) -> Result<Value, String> {
    use daemon::delete::client::execute::execute;
    use daemon::delete::client::request::Frame as Request;
    use daemon::delete::server::response::Frame as Answer;
    let (reached, compartment) = reach(state, owner, &parameters.database).await?;
    let (scope, request) = (parameters.database.scope, &Request { compartment, relay: None });
    let what = format!("the `{}` database of {}", scope.word(), reached.called());
    match state.daemon.open(&state.client, "the database", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Deleted => Ok(json!({ "deleted": true })),
        Answer::NotFound => Err(format!("{what} is gone already")),
        // Rule 8.
        Answer::NotDeletable => Err(format!("{what} was not deleted: {}", kept(&reached, scope))),
        Answer::InUse => Err(format!("{what} was not deleted: a connection is open in it. `list_databases` says how many")),
        Answer::Forbidden => Err("the daemon does not let this tool delete that database".to_string()),
        Answer::Error(error) => Err(format!("{what} was not deleted: {}", error.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Reached {
        Reached::Agent { template: "ab".to_string(), index: 2 }
    }

    fn own() -> Reached {
        Reached::Dependency { template: "cd".to_string(), owner: Some(("ab".to_string(), 2)) }
    }

    fn shared() -> Reached {
        Reached::Dependency { template: "cd".to_string(), owner: None }
    }

    #[test]
    fn a_database_is_named_as_the_daemon_names_a_compartment() {
        let named = |reached: &Reached, scope: Scope, image: Option<&str>| compartment(reached, scope, image).map(|compartment| serde_json::to_value(compartment).expect("JSON"));
        assert_eq!(named(&agent(), Scope::Instance, None), Ok(json!({ "instance": { "agent": { "template": "ab", "index": 2 } } })));
        assert_eq!(named(&agent(), Scope::Template, None), Ok(json!({ "template": { "kind": "agent", "template": "ab" } })));
        assert_eq!(named(&agent(), Scope::Image, Some("sha256:aa")), Ok(json!({ "image": { "digest": "sha256:aa" } })));
        let tool = Reached::Tool { template: "ef".to_string(), index: 0 };
        assert_eq!(named(&tool, Scope::Instance, None), Ok(json!({ "instance": { "tool": { "template": "ef", "index": 0 } } })));
        assert_eq!(named(&tool, Scope::Template, None), Ok(json!({ "template": { "kind": "standalone_tool", "template": "ef" } })));
        assert_eq!(named(&own(), Scope::Instance, None), Ok(json!({ "instance": { "dependency": { "template": "cd", "owner": { "agent": { "template": "ab", "index": 2 } } } } })));
        assert_eq!(named(&own(), Scope::Template, None), Ok(json!({ "template": { "kind": "dependency_tool", "template": "cd" } })));
        // A shared dependency tool has no database of its own, and shares its template's with the agents' own.
        assert!(named(&shared(), Scope::Instance, None).is_err());
        assert_eq!(named(&shared(), Scope::Template, None), named(&own(), Scope::Template, None));
        // An image that is not known names no database.
        assert!(named(&agent(), Scope::Image, None).is_err());
    }

    #[test]
    fn databases_are_listed_by_what_they_are_of_and_then_by_scope() {
        let tool = Reached::Tool { template: "aa".to_string(), index: 0 };
        let order = [place(&agent(), Scope::Instance), place(&agent(), Scope::Template), place(&agent(), Scope::Image), place(&Reached::Agent { template: "ab".to_string(), index: 10 }, Scope::Instance), place(&tool, Scope::Instance), place(&shared(), Scope::Template), place(&own(), Scope::Instance)];
        let mut sorted = order.to_vec();
        sorted.sort();
        assert_eq!(sorted, order);
        // A cursor is placed by what it names, as that is listed.
        let named: Named = serde_json::from_value(json!({ "of": { "type": "dependency_tool", "template": " cd ", "owner": { "template": "ab", "index": 2 } }, "scope": "instance" })).expect("a database");
        assert_eq!(place(&supposed(&named.of), named.scope), place(&own(), Scope::Instance));
    }

    #[test]
    fn the_parameters_are_read() {
        let database = json!({ "of": { "type": "agent", "template": "ab", "index": 2 }, "scope": "instance" });
        let least: Query = serde_json::from_value(json!({ "database": database, "sql": "select 1" })).expect("a query");
        assert!(least.max_rows.is_none() && least.target.is_none());
        let carried: Query = serde_json::from_value(json!({ "database": database, "sql": "select 1", "target": { "database": { "of": { "type": "agent", "template": "ab", "index": 3 }, "scope": "template" }, "table": "moved" } })).expect("a query");
        assert_eq!(carried.target.map(|into| (into.table, into.database.scope)), Some(("moved".to_string(), Scope::Template)));
        // No scope, a scope there is none of, parameters, and a target with no table are refused.
        assert!(serde_json::from_value::<Named>(json!({ "of": { "type": "agent", "template": "ab", "index": 2 } })).is_err());
        assert!(serde_json::from_value::<Named>(json!({ "of": { "type": "agent", "template": "ab", "index": 2 }, "scope": "shared" })).is_err());
        assert!(serde_json::from_value::<Query>(json!({ "database": database, "sql": "select $1", "parameters": [1] })).is_err());
        assert!(serde_json::from_value::<Query>(json!({ "database": database, "sql": "select 1", "target": { "database": database } })).is_err());
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "of": { "type": "standalone_tool", "template": "ef", "index": 0 }, "after": database, "count": 3 })).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({ "database": database })).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({})).is_err());
        // A table's name is one Postgres can hold.
        assert_eq!(refused("moved"), None);
        assert!(refused("").is_some() && refused(&"x".repeat(64)).is_some());
    }

    #[test]
    fn what_is_not_deleted_says_what_it_goes_with() {
        assert!(kept(&agent(), Scope::Instance).contains("the agent 2"));
        assert!(kept(&agent(), Scope::Template).contains("template is deleted"));
        assert!(kept(&shared(), Scope::Template).contains("declares"));
        assert!(kept(&agent(), Scope::Image).contains("image"));
    }
}
