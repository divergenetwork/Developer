//! Postgres, spoken into a database of something an agent owns, over a
//! connection the daemon carries: what `query_database` runs on.
//!
//! The daemon carries Postgres's own protocol as bytes, any bytes of
//! it in any piece, and answers the handshake's authentication itself.
//! So a Postgres client is handed a stream, and the stream is carried:
//! see [`carried`].
//!
//! The rules:
//!
//! 1. **Nothing is read on the way.** What the client writes is sent
//!    as it was written, and what the database says is given to the
//!    client as it came.
//! 2. **A slow reader slows the writer.** The stream between the
//!    client and the carrier holds at most [`HELD`] bytes each way.
//! 3. **Either end closing closes the other.** The client gone, the
//!    connection is closed on the daemon. The daemon's side ended, the
//!    client reads the end, and why is kept for whoever asks: see
//!    [`Failure`].
//! 4. **A query's answer is text**, each value as Postgres writes it,
//!    and a null as null. At most so many rows are answered, and at
//!    most [`CAP`] bytes of values: past either the rest is read and
//!    dropped, so that the statement ends as it would have, and the
//!    answer says it was cut.
//! 5. **A result carried into another database is not held here.** The
//!    table is made from the query's own columns and types, and the
//!    rows cross in Postgres's binary copy form, a piece at a time.
//!    The table and its rows are one transaction: a carrying that
//!    fails leaves no table.

#![allow(dead_code)] // Until the database tools are here: the next commit.

use std::pin::pin;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures_util::{SinkExt as _, Stream, StreamExt as _};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream};
use tokio_postgres::config::SslMode;
use tokio_postgres::{Client, Config, NoTls, SimpleQueryMessage};

/// How many bytes the stream between a client and its carrier holds
/// each way: rule 2.
pub const HELD: usize = 64 * 1024;

/// How many bytes of values a query's answer holds at most: rule 4.
pub const CAP: usize = 1 << 20;

/// The first object id Postgres gives to what is not its own: a type
/// below it is in every database, and one from it on is in the
/// database it was made in.
const FIRST_OWN: u32 = 16384;

/// Why a carried connection ended, where the far side said: rule 3.
pub type Failure = Arc<Mutex<Option<String>>>;

/// The far side of a carried connection: where what the client writes
/// is sent.
pub trait Outward: Send + Sync + 'static {
    /// Send `bytes` on.
    fn send(&self, bytes: &[u8]) -> impl Future<Output = Result<(), String>> + Send;
    /// Close the connection.
    fn close(&self) -> impl Future<Output = ()> + Send;
}

/// A stream for a Postgres client, carried: what is written to it is
/// sent `outward`, and what arrives `inward` is read from it. Rules 1
/// to 3.
pub fn carried<O: Outward>(outward: O, inward: impl Stream<Item = Result<Bytes, String>> + Send + 'static) -> (DuplexStream, Failure) {
    let (theirs, ours) = tokio::io::duplex(HELD);
    let (mut read, mut write) = tokio::io::split(ours);
    let failure = Failure::default();
    let failed = failure.clone();
    tokio::spawn(async move {
        let sending = async {
            let mut piece = vec![0; HELD];
            loop {
                match read.read(&mut piece).await {
                    // Rule 3: the client is gone.
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if outward.send(&piece[..read]).await.is_err() {
                            break;
                        }
                    }
                }
            }
            outward.close().await;
        };
        let receiving = async {
            let mut inward = pin!(inward);
            loop {
                match inward.next().await {
                    Some(Ok(bytes)) => {
                        if write.write_all(&bytes).await.is_err() {
                            break;
                        }
                    }
                    Some(Err(why)) => {
                        *failed.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(why);
                        break;
                    }
                    None => break,
                }
            }
            // Rule 3: the client reads the end.
            let _ = write.shutdown().await;
        };
        tokio::join!(sending, receiving);
    });
    (theirs, failure)
}

/// A Postgres client on `stream`, with its connection driven. The
/// database the startup names is not read by the daemon, which was
/// told the database when the connection was asked for.
pub async fn client(stream: DuplexStream, failure: &Failure) -> Result<Client, String> {
    let mut config = Config::new();
    config.user("admin").dbname("postgres").ssl_mode(SslMode::Disable).application_name("developer");
    match config.connect_raw(stream, NoTls).await {
        Ok((client, connection)) => {
            tokio::spawn(async move {
                let _ = connection.await;
            });
            Ok(client)
        }
        Err(error) => Err(said(&error, failure)),
    }
}

/// What an error of Postgres's, or of the connection, says: the
/// database's own words where it has any, and why the connection
/// ended where the far side said.
pub fn said(error: &tokio_postgres::Error, failure: &Failure) -> String {
    if let Some(database) = error.as_db_error() {
        let mut said = format!("{} (SQLSTATE {})", database.message(), database.code().code());
        for (label, more) in [("detail", database.detail()), ("hint", database.hint())] {
            if let Some(more) = more {
                said.push_str(&format!("; {label}: {more}"));
            }
        }
        if let Some(tokio_postgres::error::ErrorPosition::Original(position)) = database.position() {
            said.push_str(&format!("; at character {position}"));
        }
        return said;
    }
    match failure.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone() {
        Some(why) => why,
        None => error.to_string(),
    }
}

/// One statement's result, as it is answered: rule 4.
#[derive(Debug, Default)]
struct Result_ {
    /// Its columns, by name, where it answers rows.
    columns: Option<Vec<String>>,
    /// The rows kept of it.
    rows: Vec<Value>,
}

/// Run `sql` on `client`, every statement of it, and answer each
/// statement's result: rule 4. `results` is one item for each
/// statement: `columns` and `rows` where it answers rows, and `count`,
/// how many rows it answered or changed. `truncated` says rows were
/// dropped.
pub async fn answer(client: &Client, failure: &Failure, sql: &str, max_rows: u64) -> Result<Value, String> {
    let mut messages = pin!(client.simple_query_raw(sql).await.map_err(|error| said(&error, failure))?);
    let (mut results, mut current, mut kept_rows, mut kept_bytes, mut cut): (Vec<Value>, Result_, u64, usize, bool) = (Vec::new(), Result_::default(), 0, 0, false);
    while let Some(message) = messages.next().await {
        match message.map_err(|error| said(&error, failure))? {
            SimpleQueryMessage::RowDescription(columns) => current.columns = Some(columns.iter().map(|column| column.name().to_string()).collect()),
            SimpleQueryMessage::Row(row) => {
                if current.columns.is_none() {
                    current.columns = Some(row.columns().iter().map(|column| column.name().to_string()).collect());
                }
                let size: usize = (0..row.len()).map(|at| row.get(at).map_or(0, str::len)).sum();
                // Rule 4: past either limit the rest is read and dropped.
                if cut || kept_rows >= max_rows || kept_bytes + size > CAP {
                    cut = true;
                    continue;
                }
                kept_rows += 1;
                kept_bytes += size;
                current.rows.push(Value::Array((0..row.len()).map(|at| row.get(at).map_or(Value::Null, |text| json!(text))).collect()));
            }
            SimpleQueryMessage::CommandComplete(count) => {
                let done = std::mem::take(&mut current);
                let mut result = Map::new();
                if let Some(columns) = done.columns {
                    result.insert("columns".to_string(), json!(columns));
                    result.insert("rows".to_string(), Value::Array(done.rows));
                }
                result.insert("count".to_string(), json!(count));
                results.push(Value::Object(result));
            }
            _ => {}
        }
    }
    let mut answer = Map::new();
    answer.insert("results".to_string(), Value::Array(results));
    if cut {
        answer.insert("truncated".to_string(), json!(true));
    }
    Ok(Value::Object(answer))
}

/// `name`, written as an identifier.
pub fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// `sql` as one query a copy may wrap: with no `;` at its end.
fn bare(sql: &str) -> &str {
    sql.trim().trim_end_matches(';').trim_end()
}

/// Run the one query `sql` on `source`, and put its result into the
/// new table `table` of `target`: rule 5. The answer is `table`, its
/// `columns`, each with its `name` and `type`, and `rows`, how many
/// were put.
pub async fn carry(source: (&Client, &Failure), target: (&mut Client, &Failure), sql: &str, table: &str) -> Result<Value, String> {
    let ((source, source_failure), (target, target_failure)) = (source, target);
    let query = bare(sql);
    // The query's own columns and types, without running it.
    let statement = source.prepare(query).await.map_err(|error| format!("the query is not one statement Postgres can run: {}", said(&error, source_failure)))?;
    if statement.columns().is_empty() {
        return Err("the query answers no columns, so there is nothing to put into a table: a statement that changes rows answers them with `returning`".to_string());
    }
    let mut columns = Vec::with_capacity(statement.columns().len());
    for column in statement.columns() {
        let kind = column.type_();
        // A type that is the source's own is not in the target.
        if kind.oid() >= FIRST_OWN {
            return Err(format!("the column {} is of the type {}, which is the source database's own and is not in the target: cast it in the query, as `{}::text`", quoted(column.name()), kind.name(), column.name()));
        }
        let written: String = source.query_one("select format_type($1, $2)", &[&kind.oid(), &column.type_modifier()]).await.map_err(|error| said(&error, source_failure))?.get(0);
        columns.push((column.name().to_string(), written));
    }
    let made = format!("create table {} ({})", quoted(table), columns.iter().map(|(name, kind)| format!("{} {kind}", quoted(name))).collect::<Vec<_>>().join(", "));
    // Rule 5: the table and its rows are one transaction.
    let transaction = target.transaction().await.map_err(|error| said(&error, target_failure))?;
    transaction.batch_execute(&made).await.map_err(|error| format!("the table {} was not made in the target: {}", quoted(table), said(&error, target_failure)))?;
    let mut rows = pin!(source.copy_out(format!("copy ({query}) to stdout (format binary)").as_str()).await.map_err(|error| format!("the query did not run: {}", said(&error, source_failure)))?);
    let mut sink = pin!(transaction.copy_in::<_, Bytes>(format!("copy {} from stdin (format binary)", quoted(table)).as_str()).await.map_err(|error| said(&error, target_failure))?);
    while let Some(piece) = rows.next().await {
        let piece = piece.map_err(|error| format!("the query did not run to its end: {}", said(&error, source_failure)))?;
        sink.send(piece).await.map_err(|error| format!("the rows were not put into the target: {}", said(&error, target_failure)))?;
    }
    let put = sink.finish().await.map_err(|error| format!("the rows were not put into the target: {}", said(&error, target_failure)))?;
    transaction.commit().await.map_err(|error| said(&error, target_failure))?;
    Ok(json!({ "table": table, "columns": columns.iter().map(|(name, kind)| json!({ "name": name, "type": kind })).collect::<Vec<_>>(), "rows": put }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    /// A far side that keeps what it is sent.
    struct Kept(mpsc::UnboundedSender<Option<Vec<u8>>>);

    impl Outward for Kept {
        async fn send(&self, bytes: &[u8]) -> Result<(), String> {
            self.0.send(Some(bytes.to_vec())).map_err(|_| "gone".to_string())
        }

        async fn close(&self) {
            let _ = self.0.send(None);
        }
    }

    #[tokio::test]
    async fn a_stream_is_carried_both_ways_and_either_end_closes_the_other() {
        let (sent, mut seen) = mpsc::unbounded_channel();
        let (arriving, inward) = mpsc::unbounded_channel::<Result<Bytes, String>>();
        let inward = futures_util::stream::unfold(inward, |mut inward| async move { inward.recv().await.map(|item| (item, inward)) });
        let (mut stream, failure) = carried(Kept(sent), inward);
        // What the client writes is sent as it was written.
        stream.write_all(b"startup").await.expect("written");
        assert_eq!(seen.recv().await, Some(Some(b"startup".to_vec())));
        // What arrives is read as it came.
        arriving.send(Ok(Bytes::from_static(b"ready"))).expect("sent");
        let mut read = [0; 5];
        stream.read_exact(&mut read).await.expect("read");
        assert_eq!(&read, b"ready");
        // The far side ending with a reason: the client reads the end, and the reason is kept.
        arriving.send(Err("the daemon has no such database".to_string())).expect("sent");
        assert_eq!(stream.read(&mut read).await.expect("the end"), 0);
        assert_eq!(failure.lock().expect("the failure").clone(), Some("the daemon has no such database".to_string()));
        // The client gone: the connection is closed on the far side.
        drop(stream);
        assert_eq!(seen.recv().await, Some(None));
    }

    #[test]
    fn a_name_is_written_as_an_identifier_and_a_query_without_its_end() {
        assert_eq!(quoted("moved"), "\"moved\"");
        assert_eq!(quoted("a\"b; drop"), "\"a\"\"b; drop\"");
        assert_eq!(bare("  select 1 ;;\n"), "select 1");
        assert_eq!(bare("select ';'"), "select ';'");
    }

    /// A far side that is a real Postgres, over TCP.
    struct Tcp(tokio::sync::Mutex<tokio::net::tcp::OwnedWriteHalf>);

    impl Outward for Tcp {
        async fn send(&self, bytes: &[u8]) -> Result<(), String> {
            self.0.lock().await.write_all(bytes).await.map_err(|error| error.to_string())
        }

        async fn close(&self) {
            let _ = self.0.lock().await.shutdown().await;
        }
    }

    /// A client of the database `database` of the Postgres at `at`,
    /// over a carried stream.
    async fn connected(at: &str, database: &str) -> (Client, Failure) {
        let (read, write) = tokio::net::TcpStream::connect(at).await.expect("Postgres").into_split();
        let inward = futures_util::stream::unfold(read, |mut read| async move {
            let mut piece = vec![0; 8192];
            match read.read(&mut piece).await {
                Ok(0) | Err(_) => None,
                Ok(count) => Some((Ok(Bytes::copy_from_slice(&piece[..count])), read)),
            }
        });
        let (stream, failure) = carried(Tcp(tokio::sync::Mutex::new(write)), inward);
        let mut config = Config::new();
        config.user("test").dbname(database).ssl_mode(SslMode::Disable);
        let (client, connection) = config.connect_raw(stream, NoTls).await.expect("a session");
        tokio::spawn(async move {
            let _ = connection.await;
        });
        (client, failure)
    }

    /// Against a real Postgres, when `DEVELOPER_TEST_POSTGRES_ADDRESS`
    /// names one, as `127.0.0.1:54877`, that trusts the user `test`.
    #[tokio::test]
    async fn a_query_is_answered_as_text_and_a_result_is_carried_into_another_database() {
        let Ok(at) = std::env::var("DEVELOPER_TEST_POSTGRES_ADDRESS") else { return };
        let (admin, failure) = connected(&at, "postgres").await;
        let tag = std::process::id();
        let (old, new) = (format!("pg_old_{tag}"), format!("pg_new_{tag}"));
        for database in [&old, &new] {
            admin.batch_execute(&format!("create database {database}")).await.expect("a database");
        }
        let (source, source_failure) = connected(&at, &old).await;
        let (mut target, target_failure) = connected(&at, &new).await;

        // Several statements, each with its own result; every value is text, and a null is null.
        let made = answer(&source, &source_failure, "create table notes (id int primary key, body text, at timestamptz, tags text[], price numeric(10,2)); insert into notes values (1, 'one', '2026-12-10T08:00:00Z', '{a,b}', 1.50), (2, null, null, null, null); select id, body, tags, price from notes order by id", 100).await.expect("an answer");
        assert_eq!(made["results"][0], json!({ "count": 0 }));
        assert_eq!(made["results"][1], json!({ "count": 2 }));
        assert_eq!(made["results"][2], json!({ "columns": ["id", "body", "tags", "price"], "rows": [["1", "one", "{a,b}", "1.50"], ["2", null, null, null]], "count": 2 }));
        assert!(made.get("truncated").is_none());
        // Past the row limit the rest is dropped, and the statement still ends as it would have.
        let cut = answer(&source, &source_failure, "select generate_series(1, 50) as n", 3).await.expect("an answer");
        assert_eq!((cut["results"][0]["rows"].as_array().map(Vec::len), cut["results"][0]["count"].clone(), cut["truncated"].clone()), (Some(3), json!(50), json!(true)));
        // An error is Postgres's own words.
        let wrong = answer(&source, &source_failure, "select * from nothing_here", 10).await.expect_err("an error");
        assert!(wrong.contains("nothing_here") && wrong.contains("42P01"), "{wrong}");

        // A result carried into the other database: the table is made from the query's own columns and types.
        let carried = carry((&source, &source_failure), (&mut target, &target_failure), "select id, body, at, tags, price from notes order by id;", "moved").await.expect("carried");
        assert_eq!(carried["rows"], json!(2));
        assert_eq!(carried["columns"], json!([{ "name": "id", "type": "integer" }, { "name": "body", "type": "text" }, { "name": "at", "type": "timestamp with time zone" }, { "name": "tags", "type": "text[]" }, { "name": "price", "type": "numeric(10,2)" }]));
        let there = answer(&target, &target_failure, "select id, body, tags, price, at = '2026-12-10T08:00:00Z' as same from moved order by id", 10).await.expect("an answer");
        assert_eq!(there["results"][0]["rows"], json!([["1", "one", "{a,b}", "1.50", "t"], ["2", null, null, null, null]]));
        // A table of that name already there is an error, and nothing is done.
        let again = carry((&source, &source_failure), (&mut target, &target_failure), "select 1 as id", "moved").await.expect_err("an error");
        assert!(again.contains("already exists"), "{again}");
        assert_eq!(answer(&target, &target_failure, "select count(*) from moved", 10).await.expect("an answer")["results"][0]["rows"], json!([["2"]]));
        // A query that fails part way leaves no table.
        let failed = carry((&source, &source_failure), (&mut target, &target_failure), "select 1 / (id - 2) as x from notes order by id", "half").await.expect_err("an error");
        assert!(failed.contains("division by zero"), "{failed}");
        assert_eq!(answer(&target, &target_failure, "select to_regclass('half') is null", 10).await.expect("an answer")["results"][0]["rows"], json!([["t"]]));
        // A type that is the source's own is refused before anything is made, and says how to carry it.
        answer(&source, &source_failure, "create type mood as enum ('ok'); create table moods (m mood); insert into moods values ('ok')", 10).await.expect("made");
        let own = carry((&source, &source_failure), (&mut target, &target_failure), "select m from moods", "moods").await.expect_err("an error");
        assert!(own.contains("mood") && own.contains("::text"), "{own}");
        let cast = carry((&source, &source_failure), (&mut target, &target_failure), "select m::text from moods", "moods").await.expect("carried");
        assert_eq!(cast["rows"], json!(1));
        // What answers no columns is nothing to carry.
        assert!(carry((&source, &source_failure), (&mut target, &target_failure), "delete from moods", "none").await.is_err());
        // Many rows cross a piece at a time.
        let many = carry((&source, &source_failure), (&mut target, &target_failure), "select n, repeat('x', 200) as filler from generate_series(1, 20000) as n", "many").await.expect("carried");
        assert_eq!(many["rows"], json!(20000));

        drop((source, target));
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        for database in [&old, &new] {
            let _ = admin.batch_execute(&format!("drop database {database} with (force)")).await;
        }
        drop(failure);
    }
}
