//! `list_databases`, `query_database` and `delete_database`: the
//! Postgres databases of what the calling agent owns.
//!
//! Every container reaches three databases, one for each scope: its
//! own, `instance`; the one every container of its template shares,
//! `template`; and the one every container of its image shares,
//! `image`. The civilization calls each a compartment.
//!
//! The rules:
//!
//! 1. **A database is the caller's where it is the database of
//!    something the caller owns**: an agent it made, or a tool of its
//!    own. See [`target`](crate::target).
//! 2. **A database is named by what it is of, and its scope.** One
//!    that several things share is the same database, whichever of
//!    them it is named by, and is listed once.
//! 3. **A shared tool has no `instance` database**: its `template`
//!    database is the one its containers share.
//! 4. **A database is there only once its program has opened it.** The
//!    civilization makes one at its first connection. One never opened is
//!    listed as not made, and is neither queried nor deleted.
//! 5. **Reaching into one says why**: the agent's own reason goes to
//!    whoever authorizes the request, and the SQL does not.
//! 6. **A query runs as the database's owner**, with nothing refused
//!    and nothing read on the way: see [`pg`](crate::pg).
//! 7. **A query may name a target**: another database of the caller's,
//!    and a table. Its result is then put into a new table of that
//!    name there, and is not answered. A table of that name already
//!    there is an error, and nothing is done.
//! 8. **The civilization deletes what it lets be deleted**: an `image`
//!    database, once no template uses that image. Every other goes
//!    with what it is of: an `instance` database with its agent or its
//!    tool, and a `template` database with its template.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use diverge_sdk::civilization::endpoints::postgres::Container;
use diverge_sdk::civilization::endpoints::postgres::compartments::{self as civilization, Compartment, Kind as Family};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::OnceCell;

use crate::civilization::asked;
use crate::fault::{Fault, once_more};
use crate::made::{self, Kind};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::pg::{self, Failure, Outward};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached, Target};
use crate::why::For;
use crate::{register, templates, tools};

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
    /// "index"}`, or `{"type": "tool", "template", "owner"}`, `owner`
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
    /// none of it.
    #[serde(default)]
    pub target: Option<Carry>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// `delete_database`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The database to delete.
    pub database: Named,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// The compartment that is the database of `scope` of `reached`:
/// rules 2 and 3. `image` is the image of `reached`, by digest, which
/// the `image` scope is named by.
fn compartment(reached: &Reached, scope: Scope, image: Option<&str>) -> Result<Compartment, String> {
    match (scope, reached) {
        (Scope::Instance, Reached::Agent { template, index }) => Ok(Compartment::Instance(Container::Agent(target::agent(template, *index)))),
        (Scope::Instance, Reached::Tool { template, owner: Some(owner) }) => Ok(Compartment::Instance(Container::Tool(target::tool(template, Some(owner))))),
        // Rule 3.
        (Scope::Instance, Reached::Tool { owner: None, .. }) => Err(format!("{} has no `instance` database: its `template` database is the one its containers share", reached.called())),
        (Scope::Template, Reached::Agent { template, .. }) => Ok(Compartment::Template { kind: Family::Agent, template: template.clone() }),
        (Scope::Template, Reached::Tool { template, .. }) => Ok(Compartment::Template { kind: Family::Tool, template: template.clone() }),
        (Scope::Image, _) => match image {
            Some(digest) => Ok(Compartment::Image { digest: digest.to_string() }),
            None => Err(format!("the image of {} is not known: its template is gone", reached.called())),
        },
    }
}

/// The image of `reached`, by digest: what its `image` database is
/// named by.
async fn image(state: &Shared, why: For<'_>, reached: &Reached) -> Result<String, String> {
    let digest = match reached {
        Reached::Agent { template, .. } => templates::agent::read(state, why, template, false).await?.map(|listed| listed.template.image.digest),
        Reached::Tool { template, owner } => tools::read(state, why, &(template.clone(), owner.clone()), false).await?.map(|listed| listed.template.image.digest),
    };
    digest.ok_or_else(|| reached.absent())
}

/// The database of `scope` of `reached`, in words.
fn called(reached: &Reached, scope: Scope) -> String {
    format!("the `{}` database of {}", scope.word(), reached.called())
}

/// The database `compartment`, called `called`, as the civilization has it.
async fn read(state: &Shared, why: For<'_>, called: &str, compartment: &Compartment) -> Result<Option<civilization::list::server::response::Listed>, Fault> {
    asked!(state, civilization::get, why, format!("read of {called} whether it is made and in use"), { compartment: compartment.clone() }, {
        Answer::Found(listed) => Ok(Some(listed)),
        Answer::NotFound => Ok(None),
    })
}

/// The civilization's end of a connection into a database: where what a
/// Postgres client writes is sent.
struct Carried(civilization::connect::client::execute::Connection);

impl Outward for Carried {
    async fn send(&self, bytes: &[u8]) -> Result<(), String> {
        self.0.send(bytes).await.map_err(|error| error.to_string())
    }

    async fn close(&self) {
        let _ = self.0.close().await;
    }
}

/// A Postgres client in the database `compartment`, called `called`: rule
/// 6. `doing` is what is done there.
async fn connect(state: &Shared, why: For<'_>, doing: &str, called: &str, compartment: &Compartment) -> Result<(tokio_postgres::Client, Failure), Fault> {
    use civilization::connect::client::execute::execute;
    use civilization::connect::client::request::Frame as Request;
    use civilization::connect::server::response::Frame as Answer;
    let doing = &format!("{doing} {called}");
    let request = &Request { justification: Some(why.says(doing)), compartment: compartment.clone(), relay: None };
    once_more(|| async {
        let (answers, connection) = state.civilization.open(&state.client, |handle| async move { execute(&handle, request).await }).await?;
        // What the civilization answered in place of the connection.
        let refused = Arc::new(OnceCell::new());
        let (told, doing) = (refused.clone(), doing.clone());
        let inward = answers.map(move |answer| {
            let fault = match answer {
                Ok(Answer::Bytes(bytes)) => return Ok(bytes),
                Ok(Answer::NotFound) => Fault::Settled("the civilization has no such database".to_string()),
                Ok(Answer::Unauthorized) => Fault::refused(&doing, None),
                Ok(Answer::UnauthorizedWithMessage(message)) => Fault::refused(&doing, Some(message)),
                Ok(Answer::UnauthorizedWithError(error)) => Fault::undecided(&doing, &error),
                Ok(Answer::Error(error)) => Fault::failed(&doing, &error),
                Err(error) => Fault::Settled(error.to_string()),
            };
            let said = fault.to_string();
            let _ = told.set(fault);
            Err(said)
        });
        let (stream, failure) = pg::carried(Carried(connection), inward);
        match pg::client(stream, &failure).await {
            Ok(client) => Ok((client, failure)),
            Err(why) => Err(refused.get().cloned().unwrap_or_else(|| Fault::Settled(format!("{called} could not be connected to: {why}")))),
        }
    })
    .await
}

/// The database `named`, where it is the agent's `why` is for: rules 1 to
/// 3.
async fn reach(state: &Shared, why: For<'_>, named: &Named) -> Result<(Reached, Compartment), String> {
    let reached = target::reach(state, why.owner(), why, &named.of).await?;
    let image = match named.scope {
        Scope::Image => Some(image(state, why, &reached).await?),
        _ => None,
    };
    let compartment = compartment(&reached, named.scope, image.as_deref())?;
    // Rule 4.
    if read(state, why, &called(&reached, named.scope), &compartment).await?.is_none() {
        return Err(format!("{} is not made: a database is made when its program first opens it, and goes with what it is of", called(&reached, named.scope)));
    }
    Ok((reached, compartment))
}

/// Where a thing stands in the order databases are listed in: agents,
/// then tools, each by template, a shared tool before the agents' own.
fn place(reached: &Reached, scope: Scope) -> String {
    let thing = match reached {
        Reached::Agent { template, index } => format!("0\n{template}\n{index:020}"),
        Reached::Tool { template, owner: None } => format!("1\n{template}\n"),
        Reached::Tool { template, owner: Some((agent, index)) } => format!("1\n{template}\n{agent}\n{index:020}"),
    };
    format!("{thing}\n{}", Scope::ALL.iter().position(|one| *one == scope).unwrap_or_default())
}

/// What a caller's naming of a thing would reach, were it the
/// caller's: what a cursor is placed by.
fn supposed(target: &Target) -> Reached {
    match target {
        Target::Agent { template, index } => Reached::Agent { template: template.trim().to_string(), index: *index },
        Target::Tool { template, owner } => Reached::Tool { template: template.trim().to_string(), owner: owner.as_ref().map(|at| (at.template.trim().to_string(), at.index)) },
    }
}

/// Everything of `owner`'s that has databases, each with its image, by
/// digest, where that is known: rule 1.
async fn things(state: &Shared, why: For<'_>, of: Option<&Target>) -> Result<Vec<(Reached, Option<String>)>, String> {
    if let Some(of) = of {
        let reached = target::reach(state, why.owner(), why, of).await?;
        let image = image(state, why, &reached).await?;
        return Ok(vec![(reached, Some(image))]);
    }
    let whose = Whose { namespace: register::namespace()?, owner: why.owner() };
    let pool = state.store.pool(&state.client).await?;
    let agents = made::instances(pool, whose, Kind::Agent, None).await?;
    let distinct: Vec<String> = agents.iter().map(|made| made.template.clone()).collect::<HashSet<_>>().into_iter().collect();
    let images: HashMap<String, String> = templates::agent::listed(state, why, &distinct, false).await?.into_iter().map(|listed| (listed.id, listed.template.image.digest)).collect();
    let mut things: Vec<(Reached, Option<String>)> = agents.iter().filter_map(|made| made.index.map(|index| (Reached::Agent { template: made.template.clone(), index }, images.get(&made.template).cloned()))).collect();
    for (_, listed) in tools::had(state, whose, why, None).await? {
        let (template, owner) = tools::named(&listed);
        things.push((Reached::Tool { template, owner }, Some(listed.template.image.digest)));
    }
    Ok(things)
}

/// `list_databases`: a page of the databases of what `owner` owns, as
/// `databases`, with `more_before` and `more_after`. Each is named by
/// `of` and `scope`, and says whether it is `made`; one that is says
/// when it was `created`, how many `connections` are open in it, and
/// whether it is `deletable`. Rules 1 to 4.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let why = For::agent(owner);
    let things = things(state, why, parameters.of.as_ref()).await?;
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
        // Rule 4.
        let listed = read(state, why, &called(reached, *scope), compartment).await?;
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
    let why = For::asked(owner, &parameters.justification)?;
    let (reached, compartment) = reach(state, why, &parameters.database).await?;
    let within = called(&reached, parameters.database.scope);
    match &parameters.target {
        None => {
            let (client, failure) = connect(state, why, "run SQL in", &within, &compartment).await?;
            pg::answer(&client, &failure, &parameters.sql, parameters.max_rows.unwrap_or(ROWS)).await.map_err(|why| format!("the SQL did not run in {within}: {why}"))
        }
        // Rule 7.
        Some(into) => {
            let (reached_target, target) = reach(state, why, &into.database).await?;
            let there = called(&reached_target, into.database.scope);
            let (source, source_failure) = connect(state, why, &format!("copy what a query answers into {there}, from"), &within, &compartment).await?;
            let (mut target, target_failure) = connect(state, why, &format!("put what a query of {within} answers into a new table of"), &there, &target).await?;
            let mut put = pg::carry((&source, &source_failure), (&mut target, &target_failure), &parameters.sql, into.table.trim()).await.map_err(|why| format!("the result of the query in {within} was not put into {there}, and no table was made: {why}"))?;
            put["database"] = json!({ "of": reached_target.named(), "scope": into.database.scope.word() });
            Ok(put)
        }
    }
}

/// Why the civilization does not delete the database of `scope` of
/// `reached`: rule 8.
fn kept(reached: &Reached, scope: Scope) -> String {
    match (scope, reached) {
        (Scope::Instance, Reached::Tool { .. }) => format!("it is {}'s own, and goes when that tool is deleted", reached.called()),
        (Scope::Instance, _) => format!("it is {}'s own, and goes when that is deleted", reached.called()),
        (Scope::Template, _) => "it is its template's, and goes when the template is deleted".to_string(),
        (Scope::Image, _) => "a template still uses that image: it is deleted once none does".to_string(),
    }
}

/// `delete_database`: rules 1 to 5 and 8. The answer is `deleted`,
/// true.
pub async fn delete(state: &Shared, owner: &Owner, parameters: Delete) -> Result<Value, String> {
    let why = For::asked(owner, &parameters.justification)?;
    let (reached, compartment) = reach(state, why, &parameters.database).await?;
    let scope = parameters.database.scope;
    let what = called(&reached, scope);
    let deleted: Result<Value, Fault> = asked!(state, civilization::delete, why, format!("delete {what}"), { compartment: compartment.clone() }, {
        Answer::Deleted => Ok(json!({ "deleted": true })),
        Answer::NotFound => Err(Fault::Settled(format!("{what} is gone already"))),
        // Rule 8.
        Answer::NotDeletable => Err(Fault::Settled(format!("{what} was not deleted: {}", kept(&reached, scope)))),
        Answer::InUse => Err(Fault::Settled(format!("{what} was not deleted: a connection is open in it. `list_databases` says how many"))),
    });
    Ok(deleted?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Reached {
        Reached::Agent { template: "ab".to_string(), index: 2 }
    }

    fn own() -> Reached {
        Reached::Tool { template: "cd".to_string(), owner: Some(("ab".to_string(), 2)) }
    }

    fn shared() -> Reached {
        Reached::Tool { template: "cd".to_string(), owner: None }
    }

    #[test]
    fn a_database_is_named_as_the_civilization_names_a_compartment() {
        let named = |reached: &Reached, scope: Scope, image: Option<&str>| compartment(reached, scope, image).map(|compartment| serde_json::to_value(compartment).expect("JSON"));
        assert_eq!(named(&agent(), Scope::Instance, None), Ok(json!({ "instance": { "agent": { "template": "ab", "index": 2 } } })));
        assert_eq!(named(&agent(), Scope::Template, None), Ok(json!({ "template": { "kind": "agent", "template": "ab" } })));
        assert_eq!(named(&agent(), Scope::Image, Some("sha256:aa")), Ok(json!({ "image": { "digest": "sha256:aa" } })));
        assert_eq!(named(&own(), Scope::Instance, None), Ok(json!({ "instance": { "tool": { "template": "cd", "owner": { "agent": { "template": "ab", "index": 2 } } } } })));
        assert_eq!(named(&own(), Scope::Template, None), Ok(json!({ "template": { "kind": "tool", "template": "cd" } })));
        // A shared tool has no database of its own, and shares its template's with the agents' own.
        assert!(named(&shared(), Scope::Instance, None).is_err());
        assert_eq!(named(&shared(), Scope::Template, None), named(&own(), Scope::Template, None));
        // An image that is not known names no database.
        assert!(named(&agent(), Scope::Image, None).is_err());
    }

    #[test]
    fn databases_are_listed_by_what_they_are_of_and_then_by_scope() {
        let tool = Reached::Tool { template: "aa".to_string(), owner: None };
        let order = [place(&agent(), Scope::Instance), place(&agent(), Scope::Template), place(&agent(), Scope::Image), place(&Reached::Agent { template: "ab".to_string(), index: 10 }, Scope::Instance), place(&tool, Scope::Template), place(&shared(), Scope::Template), place(&own(), Scope::Instance)];
        let mut sorted = order.to_vec();
        sorted.sort();
        assert_eq!(sorted, order);
        // A cursor is placed by what it names, as that is listed.
        let named: Named = serde_json::from_value(json!({ "of": { "type": "tool", "template": " cd ", "owner": { "template": "ab", "index": 2 } }, "scope": "instance" })).expect("a database");
        assert_eq!(place(&supposed(&named.of), named.scope), place(&own(), Scope::Instance));
    }

    #[test]
    fn the_parameters_are_read() {
        let database = json!({ "of": { "type": "agent", "template": "ab", "index": 2 }, "scope": "instance" });
        let least: Query = serde_json::from_value(json!({ "database": database, "sql": "select 1", "justification": "why" })).expect("a query");
        assert!(least.max_rows.is_none() && least.target.is_none());
        let carried: Query = serde_json::from_value(json!({ "database": database, "sql": "select 1", "target": { "database": { "of": { "type": "agent", "template": "ab", "index": 3 }, "scope": "template" }, "table": "moved" }, "justification": "why" })).expect("a query");
        assert_eq!(carried.target.map(|into| (into.table, into.database.scope)), Some(("moved".to_string(), Scope::Template)));
        // No scope, a scope there is none of, parameters, and a target with no table are refused.
        assert!(serde_json::from_value::<Named>(json!({ "of": { "type": "agent", "template": "ab", "index": 2 } })).is_err());
        assert!(serde_json::from_value::<Named>(json!({ "of": { "type": "agent", "template": "ab", "index": 2 }, "scope": "shared" })).is_err());
        assert!(serde_json::from_value::<Query>(json!({ "database": database, "sql": "select $1", "parameters": [1], "justification": "why" })).is_err());
        assert!(serde_json::from_value::<Query>(json!({ "database": database, "sql": "select 1", "target": { "database": database }, "justification": "why" })).is_err());
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "of": { "type": "tool", "template": "ef" }, "after": database, "count": 3 })).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({ "database": database, "justification": "why" })).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({ "database": database })).is_err());
        // A table's name is one Postgres can hold.
        assert_eq!(refused("moved"), None);
        assert!(refused("").is_some() && refused(&"x".repeat(64)).is_some());
    }

    #[test]
    fn what_is_not_deleted_says_what_it_goes_with() {
        assert!(kept(&agent(), Scope::Instance).contains("the agent 2"));
        assert!(kept(&agent(), Scope::Template).contains("template is deleted"));
        // A tool's own goes with the tool; its template's with the template.
        assert!(kept(&own(), Scope::Instance).contains("that tool is deleted"));
        assert!(kept(&shared(), Scope::Template).contains("template is deleted"));
        assert!(kept(&agent(), Scope::Image).contains("image"));
    }
}
