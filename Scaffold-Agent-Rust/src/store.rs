//! What the agent keeps, in its databases.
//!
//! The proxy beside the program serves it Postgres on the loopback, in
//! three scopes, each a database of its own:
//!
//! | scope | whose it is | what the scaffold keeps there |
//! |---|---|---|
//! | `Instance` | this agent's alone | how many messages it has answered |
//! | `Template` | every agent of the same template | nothing |
//! | `Image` | every agent of the same image | how many messages they have answered, all together |
//!
//! A real agent keeps its conversation in `Instance`: each run resumes
//! what the last one left.

use diverge_sdk::container_proxy::inside::{Client, Scope};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::OnceCell;

/// The table, in either database: one row, one count. `if not exists`,
/// so ensuring it again changes nothing.
const TABLE: &str = "create table if not exists answered (
        only boolean primary key default true check (only),
        count bigint not null
    )";

/// One more, and the count it makes.
const ONE_MORE: &str = "insert into answered (only, count) values (true, 1)
    on conflict (only) do update set count = answered.count + 1
    returning count";

/// How many messages have been answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answered {
    /// By this agent.
    pub mine: i64,
    /// By every agent of the image, this one among them.
    pub everyones: i64,
}

/// The two pools, each made and its table ensured on first use. A
/// failure leaves nothing behind, so the next use tries again.
#[derive(Default)]
pub struct Store {
    instance: OnceCell<PgPool>,
    image: OnceCell<PgPool>,
}

impl Store {
    /// One more message answered, counted in both databases, and the
    /// counts that makes.
    pub async fn one_more(&self, client: &Client) -> Result<Answered, String> {
        let counted = async {
            let mine = sqlx::query_scalar(ONE_MORE).fetch_one(pool(&self.instance, client, Scope::Instance).await?).await?;
            let everyones = sqlx::query_scalar(ONE_MORE).fetch_one(pool(&self.image, client, Scope::Image).await?).await?;
            Ok(Answered { mine, everyones })
        };
        counted.await.map_err(|error: sqlx::Error| format!("the count could not be kept: {error}"))
    }
}

/// The pool of one scope's database, through the proxy's loopback
/// pgwire.
async fn pool<'a>(cell: &'a OnceCell<PgPool>, client: &Client, scope: Scope) -> Result<&'a PgPool, sqlx::Error> {
    cell.get_or_try_init(|| async {
        let pool = PgPoolOptions::new().max_connections(2).connect(&client.postgres_url(scope)).await?;
        sqlx::query(TABLE).execute(&pool).await?;
        Ok(pool)
    })
    .await
}
