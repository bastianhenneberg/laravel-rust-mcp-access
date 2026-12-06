//! Lists of tokens, counted by the queries they cost. Its own binary, as `db::listen` hears every query.

#[expect(
    dead_code,
    reason = "this binary needs room for more tokens than the shared application, so it builds one of its own"
)]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::{Area, User};
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_mcp_access::McpAccessServiceProvider;
use laravel_rust_mcp_access::{Access, ListedToken, last_clients_of};

/// Counts the queries from here on, while `counting` is set.
fn count_queries() -> (Arc<AtomicUsize>, Arc<AtomicBool>) {
    let queries = Arc::new(AtomicUsize::new(0));
    let counting = Arc::new(AtomicBool::new(false));
    let (counter, listening) = (Arc::clone(&queries), Arc::clone(&counting));
    laravel::db::listen(move |_| {
        if listening.load(Ordering::SeqCst) {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });

    (queries, counting)
}

/// Room for the twenty tokens below, above the tests' usual three.
fn twenty_tokens_each() -> Application {
    common::configure_tokens(
        |provider: McpAccessServiceProvider<User>| provider,
        common::api_tokens().max_tokens_per_holder(20),
    )
    .create()
}

/// Ada's tokens after she has `count` of them, each used by a client.
async fn tokens(ada: &User, count: usize) -> laravel::Result<Vec<ApiToken>> {
    while ada.tokens().await?.len() < count {
        ada.token(&[Area::Notes], Access::Read).await?;
    }
    let now = laravel::now().timestamp();
    laravel::db::query!(
        "INSERT INTO mcp_token_clients (token_id, name, created_at, updated_at)
            SELECT id, 'claude-code 2.1.0', {now}, {now} FROM api_tokens a
            WHERE NOT EXISTS (SELECT 1 FROM mcp_token_clients c WHERE c.token_id = a.id)"
    )
    .update()
    .await?;

    ada.tokens().await
}

#[laravel::test(app = twenty_tokens_each)]
async fn a_list_of_tokens_costs_the_same_queries_however_many_tokens_it_has(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let (queries, counting) = count_queries();
    let cost = async |tokens: Vec<ApiToken>| -> laravel::Result<usize> {
        queries.store(0, Ordering::SeqCst);
        counting.store(true, Ordering::SeqCst);
        let listed = ListedToken::all::<Area>(tokens.clone(), |token| Ok(format!("/revoke/{}", token.id))).await?;
        let clients = last_clients_of(&tokens).await?;
        counting.store(false, Ordering::SeqCst);
        assert_eq!((listed.len(), clients.len()), (tokens.len(), tokens.len()));

        Ok(queries.load(Ordering::SeqCst))
    };

    assert_eq!(cost(Vec::new()).await?, 0);
    let one = cost(tokens(&ada, 1).await?).await?;
    let twenty = cost(tokens(&ada, 20).await?).await?;
    assert_eq!((one, twenty), (2, 2));

    // The counter sees what it should: listed one by one, every token costs a query of its own.
    let twenty_tokens = tokens(&ada, 20).await?;
    queries.store(0, Ordering::SeqCst);
    counting.store(true, Ordering::SeqCst);
    for token in twenty_tokens {
        ListedToken::new::<Area>(token, String::new()).await?;
    }
    counting.store(false, Ordering::SeqCst);
    assert_eq!(queries.load(Ordering::SeqCst), 20);

    Ok(())
}
