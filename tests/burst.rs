//! Tokens sent at once, counted by the queries they cost. Its own binary, as `db::listen` hears every query.

#[expect(dead_code, reason = "the shared test application; this binary takes only part of it")]
mod common;

use std::future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::time::{Duration, Instant};

use common::{Area, Overseers, SLOW_LOOKUP_WAITS, User};
use laravel::http::middleware::Timeout;
use laravel::task;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::ApiTokensServiceProvider;
use laravel_rust_mcp_access::Access;

async fn ping(app: &Application, plain: &str) -> u16 {
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    app.post("/mcp")
        .with_ip([203, 0, 113, 7])
        .header("authorization", format!("Bearer {plain}"))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "ping")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": { "_meta": meta } }))
        .await
        .status()
        .as_u16()
}

/// A wrong token for the id `id`, the `n`th, shaped as tokens before 0.2 were: the application that still takes them
/// looks every one of them up.
fn guess(id: &str, n: usize) -> String {
    format!("cm_{id}_{n:0>40}")
}

/// Counts the lookups of tokens from here on.
fn count_lookups() -> Arc<AtomicUsize> {
    let lookups = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&lookups);
    laravel::db::listen(move |query| {
        let sql = query.sql.replace('`', "\"");
        if sql.starts_with("select") && sql.contains(r#"from "api_tokens""#) {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });

    lookups
}

// The crowds below are only as large as what they show needs. The test's database has a single connection, so each
// query of a crowd wakes everyone who waits for it: twice the crowd takes four times as long, and a hundred at once ran
// into the application's timeout on a busy machine.

/// How many guesses may be looked up at once: above the 30 failures a minute, so that both limits show.
const GUESSES_AT_ONCE: u32 = 35;

/// How many working tokens may be looked up at once.
const TOKENS_AT_ONCE: u32 = 10;

/// How long a request of a crowd may take: each waits for the queries of those before it, on the test's one connection,
/// and on a machine under heavy load that took longer than the framework's 30 seconds.
fn unhurried(tokens: ApiTokensServiceProvider) -> Application {
    common::configure_within(
        |provider| provider.administered_by(Overseers::default()),
        tokens,
        common::usual_tools,
        Some(Timeout::after(2.minutes())),
    )
    .refresh_database()
    .create()
}

fn few_guesses_at_once() -> Application {
    unhurried(
        common::api_tokens()
            .accept_tokens_without_checksum()
            .max_lookups_at_once(GUESSES_AT_ONCE),
    )
}

fn few_tokens_at_once() -> Application {
    unhurried(common::api_tokens().max_lookups_at_once(TOKENS_AT_ONCE))
}

fn usual_tokens() -> Application {
    unhurried(common::api_tokens())
}

#[laravel::test(app = few_guesses_at_once)]
async fn guesses_sent_at_once_are_looked_up_only_as_many_at_once_as_allowed(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let id = token.split('_').nth(1).unwrap().to_owned();
    let lookups = count_lookups();
    let guesses = |count: usize| (0..count).map(|n| guess(&id, n)).collect::<Vec<_>>();

    // A guess keeps its place among the lookups, so no more than allowed are looked up, and those over it get 429.
    let statuses = task::map(guesses(50), 50, async |plain: String| {
        Ok::<_, laravel::Error>(ping(&app, &plain).await)
    })
    .await?;
    let looked_up = lookups.load(Ordering::SeqCst);
    assert!((30..=GUESSES_AT_ONCE as usize).contains(&looked_up), "{looked_up}");
    // A guess whose failure can't be counted in the crowd gets 429 after its lookup, too.
    assert!(
        statuses.iter().all(|status| [401, 429].contains(status)),
        "{statuses:?}"
    );
    assert!(statuses.iter().filter(|status| **status == 401).count() <= looked_up);

    // And once 30 have failed, nothing more is looked up, not even a working token.
    let statuses = task::map(guesses(20), 20, async |plain: String| {
        Ok::<_, laravel::Error>(ping(&app, &plain).await)
    })
    .await?;
    assert!(statuses.iter().all(|status| *status == 429));
    assert_eq!(ping(&app, &token).await, 429);
    assert_eq!(lookups.load(Ordering::SeqCst), looked_up);

    Ok(())
}

fn without_checksums() -> Application {
    common::configure_tokens(
        |provider| provider.administered_by(Overseers::default()),
        common::api_tokens().accept_tokens_without_checksum(),
    )
    .create()
}

#[laravel::test(app = without_checksums)]
async fn guesses_trickling_in_a_few_at_a_time_stay_within_the_limit_over_time(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let lookups = count_lookups();
    let guesses = (0..5).map(|n| guess("1", n)).collect::<Vec<_>>();

    // Five at once every two seconds for two minutes: the limit gives one attempt back every two seconds, so what
    // slips in together must be made up for by waiting, or 300 would be looked up.
    for _ in 0..60 {
        task::map(guesses.clone(), 5, async |plain: String| {
            Ok::<_, laravel::Error>(ping(&app, &plain).await)
        })
        .await?;
        app.travel(2.seconds());
    }
    let looked_up = lookups.load(Ordering::SeqCst);
    assert!(looked_up <= 30 + 60 + 5, "{looked_up}");

    Ok(())
}

#[laravel::test(app = usual_tokens)]
async fn working_tokens_sent_at_once_from_one_address_all_get_in(app: Application) -> laravel::Result<()> {
    let mut tokens = Vec::new();
    for n in 0..9 {
        let user = User::named(&format!("User {n}")).await?;
        for _ in 0..3 {
            tokens.push(user.token(&[Area::Notes], Access::ReadWrite).await?);
        }
    }
    // More than the 30 failures a minute one address may have, so that a working token counted as one would show.
    let sent: Vec<String> = (0..40).map(|n| tokens[n % tokens.len()].clone()).collect();

    let statuses = task::map(sent, 40, async |plain: String| {
        Ok::<_, laravel::Error>(ping(&app, &plain).await)
    })
    .await?;
    assert!(statuses.iter().all(|status| *status == 200), "{statuses:?}");

    Ok(())
}

#[laravel::test(app = few_tokens_at_once)]
async fn more_working_tokens_at_once_than_allowed_wait_rather_than_fail(app: Application) -> laravel::Result<()> {
    let mut tokens = Vec::new();
    for n in 0..7 {
        let user = User::named(&format!("User {n}")).await?;
        for _ in 0..3 {
            tokens.push(user.token(&[Area::Notes], Access::ReadWrite).await?);
        }
    }

    // Twice as many at once as allowed, so that the places keep changing under each other: those that get none are
    // told to wait, never an error.
    let statuses = task::map(tokens, 21, async |plain: String| {
        Ok::<_, laravel::Error>(ping(&app, &plain).await)
    })
    .await?;
    assert!(
        statuses.iter().all(|status| [200, 429].contains(status)),
        "{statuses:?}"
    );

    Ok(())
}

fn one_lookup_at_once() -> Application {
    common::configure_tokens(
        |provider| provider.administered_by(Overseers::default()),
        common::api_tokens().max_lookups_at_once(1),
    )
    .create()
}

#[laravel::test(app = one_lookup_at_once)]
async fn a_client_that_goes_away_during_its_lookup_leaves_its_place_free(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let slow = User::named("Slow")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let ada = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    // Dropped once its lookup is taking its time, not at a fixed moment: on a busy machine that moment may fall into a
    // query, and the test's one connection doesn't survive a query dropped halfway.
    let mut gone = Box::pin(ping(&app, &slow));
    future::poll_fn(|context| {
        assert!(
            gone.as_mut().poll(context).is_pending(),
            "the slow lookup ended before it was dropped"
        );
        if SLOW_LOOKUP_WAITS.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    drop(gone);

    // The dropped request gives its place back in a task of its own, which a busy machine may run a while later. The
    // clock stands still, so the minute that would hand the place out again on its own never passes: only giving it
    // back lets Ada in, and so does each lookup that ends.
    assert_eq!(first_answer_but_429(&app, &ada, Duration::from_secs(5)).await, 200);
    assert_eq!(ping(&app, &ada).await, 200);

    Ok(())
}

/// The first answer to `plain` that isn't `429`, asked again every few milliseconds until `within` has passed.
async fn first_answer_but_429(app: &Application, plain: &str, within: Duration) -> u16 {
    let deadline = Instant::now() + within;
    loop {
        let status = ping(app, plain).await;
        if status != 429 || Instant::now() >= deadline {
            return status;
        }
        task::sleep(20.milliseconds()).await;
    }
}
