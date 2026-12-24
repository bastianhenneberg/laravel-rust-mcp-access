//! A database of a test binary's own, next to the one at `DATABASE_URL`, for requests that run each on a connection of
//! its own, as the application runs them. What they commit stays out of the database at `DATABASE_URL` and out of the
//! tests' copies of it, as the test drops its database before it checks anything. It is named for the test and the
//! process, so that runs on the same server at once don't share it.

use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::testing::prelude::*;

/// The database of a test in this process, whose name begins with the test's `prefix`.
fn test_database(prefix: &str) -> String {
    format!("{prefix}{}", std::process::id())
}

/// The URL of the test's database.
pub fn url(prefix: &str) -> String {
    let url = std::env::var("DATABASE_URL").unwrap_or_default();

    database_url_named(&url, &test_database(prefix))
}

/// `url` with the database `name` in place of its own; what follows the path, such as `?mode=rwc`, stays.
fn database_url_named(url: &str, name: &str) -> String {
    let (address, parameters) = url.split_at(url.find('?').unwrap_or(url.len()));
    let server = address.rsplit_once('/').map_or(address, |(server, _)| server);

    format!("{server}/{name}{parameters}")
}

/// Makes the test's database: a file of its own next to the one at `DATABASE_URL` on SQLite, which it makes itself.
pub async fn make(driver: Driver, prefix: &str) -> laravel::Result<()> {
    let database = test_database(prefix);
    match driver {
        Driver::Postgres => run(&format!(r#"CREATE DATABASE "{database}""#)).await,
        Driver::MySql | Driver::MariaDb => run(&format!("CREATE DATABASE `{database}`")).await,
        Driver::Sqlite => Ok(()),
    }
}

/// Drops the test's database, and on SQLite its file with the files next to it.
pub async fn drop(driver: Driver, prefix: &str) -> laravel::Result<()> {
    let database = test_database(prefix);
    match driver {
        Driver::Postgres => run(&format!(r#"DROP DATABASE IF EXISTS "{database}" WITH (FORCE)"#)).await,
        Driver::MySql | Driver::MariaDb => run(&format!("DROP DATABASE IF EXISTS `{database}`")).await,
        Driver::Sqlite => {
            let own = url(prefix);
            let file = own
                .trim_start_matches("sqlite://")
                .split('?')
                .next()
                .unwrap_or_default()
                .to_owned();
            for path in [file.clone(), format!("{file}-wal"), format!("{file}-shm")] {
                if std::path::Path::new(&path).exists() {
                    std::fs::remove_file(&path)?;
                }
            }
            Ok(())
        }
    }
}

/// Drops the databases of earlier runs that panicked: those nobody is connected to, as a run at the same time on the
/// same server is to its own. On SQLite, the run's own file, should a process of the same id have left one.
pub async fn drop_those_runs_left(driver: Driver, prefix: &str) -> laravel::Result<()> {
    let pattern = format!("{}%", prefix.replace('_', "\\_"));
    let left: Vec<(String,)> = match driver {
        Driver::Postgres => {
            db::query!(
                "SELECT datname FROM pg_database WHERE datname LIKE {pattern}
                 AND datname NOT IN (SELECT datname FROM pg_stat_activity WHERE datname IS NOT NULL)"
            )
            .select_as()
            .await?
        }
        Driver::MySql | Driver::MariaDb => {
            db::query!(
                "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA WHERE SCHEMA_NAME LIKE {pattern}
                 AND SCHEMA_NAME NOT IN (SELECT DB FROM information_schema.PROCESSLIST WHERE DB IS NOT NULL)"
            )
            .select_as()
            .await?
        }
        Driver::Sqlite => return drop(driver, prefix).await,
    };
    for (database,) in left.iter().filter(|(name,)| is_a_test_database(prefix, name)) {
        match driver {
            Driver::Postgres => run(&format!(r#"DROP DATABASE IF EXISTS "{database}""#)).await?,
            _ => run(&format!("DROP DATABASE IF EXISTS `{database}`")).await?,
        }
    }

    Ok(())
}

/// Whether `name` is a database this test made: its prefix and a process id, nothing a query could be made of.
fn is_a_test_database(prefix: &str, name: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Runs `sql`, a statement on a database's name, which no query can bind, or one MySQL doesn't prepare.
pub async fn run(sql: &str) -> laravel::Result<()> {
    db::default_connection()?
        .query(AssertSqlSafe(sql.to_owned()))
        .unprepared()
        .await?;

    Ok(())
}

/// Returns once at least `statements` statements on this database wait for a lock; checks every 20 milliseconds and
/// fails when they don't within ten seconds.
pub async fn until_waiting(statements: i64) -> laravel::Result<()> {
    for _ in 0..500 {
        if statements_waiting_for_a_lock().await? >= statements {
            return Ok(());
        }
        laravel::task::sleep(20.milliseconds()).await;
    }

    Err(laravel::Error::msg(format!(
        "{statements} statements didn't wait for a lock within ten seconds"
    )))
}

/// How many statements on this database wait for a lock now.
async fn statements_waiting_for_a_lock() -> laravel::Result<i64> {
    let waiting = match db::default_connection()?.driver() {
        Driver::Postgres => {
            db::query!("SELECT pg_stat_clear_snapshot()").statement().await?;
            db::query!(
                "SELECT COUNT(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'"
            )
            .scalar::<i64>()
            .await?
        }
        // Neither lists a transaction that waits inside a trigger among its lock waits, but InnoDB's report does.
        Driver::MySql | Driver::MariaDb => {
            let database = db::query!("SELECT DATABASE()")
                .scalar::<String>()
                .await?
                .unwrap_or_default();
            let report: Vec<(String, String, String)> = db::default_connection()?
                .query(AssertSqlSafe("SHOW ENGINE INNODB STATUS"))
                .select_as()
                .await?;
            let table = format!("`{database}`.");
            let waiting = report
                .iter()
                .flat_map(|(_, _, status)| status.split("---TRANSACTION"))
                .filter(|transaction| {
                    transaction.contains("FOR THIS LOCK TO BE GRANTED") && transaction.contains(&table)
                })
                .count();
            Some(i64::try_from(waiting)?)
        }
        Driver::Sqlite => Some(0),
    };

    Ok(waiting.unwrap_or_default())
}

#[test]
fn the_database_is_named_in_the_url_without_losing_its_parameters() {
    assert_eq!(
        database_url_named("mysql://root:secret@db:3306/laravel?ssl-mode=disabled", "other"),
        "mysql://root:secret@db:3306/other?ssl-mode=disabled"
    );
    assert_eq!(
        database_url_named("sqlite:///tmp/mcp-access.sqlite?mode=rwc", "other"),
        "sqlite:///tmp/other?mode=rwc"
    );
}

#[test]
fn only_a_prefix_and_a_process_id_name_a_test_database() {
    assert!(is_a_test_database("mcp_access_conflicts_", "mcp_access_conflicts_4242"));
    assert!(!is_a_test_database("mcp_access_conflicts_", "mcp_access_conflicts_"));
    assert!(!is_a_test_database(
        "mcp_access_conflicts_",
        "mcp_access_conflicts_1; DROP DATABASE laravel"
    ));
}
