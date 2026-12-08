//! The greetings, in the tool's own database.
//!
//! The proxy beside the program serves it Postgres on the loopback,
//! in three scopes: `Instance`, this tool's alone; `Template`, shared
//! by every tool of the same template; `Image`, by every tool of the
//! same image. The greetings are this tool's alone.

use diverge_sdk::container_proxy::inside::{Client, Scope};
use serde::Serialize;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::OnceCell;

/// Every statement that makes the tables, in order; each `if not
/// exists`, so ensuring them again changes nothing.
const STATEMENTS: [&str; 1] = ["create table if not exists greetings (
        id bigserial primary key,
        said text not null,
        greeter text not null,
        created timestamptz not null default now()
    )"];

/// How many greetings a list answers at most.
const LISTED: i64 = 50;

/// One greeting, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Greeting {
    /// Its number, increasing in the order greetings are kept.
    pub id: i64,
    /// What was said.
    pub said: String,
    /// Who asked for it, in words: see [`caller`](crate::caller).
    pub greeter: String,
}

/// A greeting's row, in the order its columns are read.
type Row = (i64, String, String);

impl From<Row> for Greeting {
    fn from((id, said, greeter): Row) -> Self {
        Greeting { id, said, greeter }
    }
}

/// The pool, made and the tables ensured on first use. A failure
/// leaves nothing behind, so the next use tries again.
#[derive(Default)]
pub struct Store {
    pool: OnceCell<PgPool>,
}

impl Store {
    /// The pool, through the proxy's loopback pgwire.
    async fn pool(&self, client: &Client) -> Result<&PgPool, sqlx::Error> {
        self.pool
            .get_or_try_init(|| async {
                let pool = PgPoolOptions::new().max_connections(4).connect(&client.postgres_url(Scope::Instance)).await?;
                for statement in STATEMENTS {
                    sqlx::query(statement).execute(&pool).await?;
                }
                Ok(pool)
            })
            .await
    }

    /// Keep a greeting, and answer it as kept.
    pub async fn keep(&self, client: &Client, said: &str, greeter: &str) -> Result<Greeting, String> {
        let kept = async {
            let pool = self.pool(client).await?;
            sqlx::query_as::<_, Row>("insert into greetings (said, greeter) values ($1, $2) returning id, said, greeter").bind(said).bind(greeter).fetch_one(pool).await
        };
        kept.await.map(Greeting::from).map_err(|error: sqlx::Error| format!("the greeting could not be kept: {error}"))
    }

    /// The latest greetings, the newest first, at most [`LISTED`].
    pub async fn latest(&self, client: &Client) -> Result<Vec<Greeting>, String> {
        let read = async {
            let pool = self.pool(client).await?;
            sqlx::query_as::<_, Row>("select id, said, greeter from greetings order by id desc limit $1").bind(LISTED).fetch_all(pool).await
        };
        read.await.map(|rows| rows.into_iter().map(Greeting::from).collect()).map_err(|error: sqlx::Error| format!("the greetings could not be read: {error}"))
    }
}
