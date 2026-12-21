//! The queries each page of the package costs, as a page and as JSON, with few and with many holders. Its own binary,
//! as `db::listen` hears every query.

#[expect(dead_code, reason = "the shared test application; this binary takes only part of it")]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Area, User};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::USER;
use laravel_rust_mcp_access::{Access, McpAction, Outcome, record_from_browser};

/// Counts the queries from now on.
fn counting_queries() -> Arc<AtomicUsize> {
    let queries = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&queries);
    laravel::db::listen(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    queries
}

/// The queries of `page` for `olga`, as JSON and, with the pages, as a page; each counted on a second visit, so what a
/// first visit stores doesn't count.
async fn cost(app: &Application, olga: &User, page: &str) -> Vec<(&'static str, usize)> {
    let mut costs = Vec::new();
    let json = async || {
        app.get(page)
            .header("accept", "application/json")
            .acting_as(olga)
            .await
            .assert_ok();
    };
    json().await;
    let queries = counting_queries();
    json().await;
    costs.push(("json", queries.load(Ordering::SeqCst)));

    #[cfg(feature = "ui")]
    costs.push(("page", page_cost(app, olga, page).await));

    costs
}

/// The queries of `page` as a page for `olga`, counted on a second visit.
#[cfg(feature = "ui")]
async fn page_cost(app: &Application, olga: &User, page: &str) -> usize {
    app.get(page).acting_as(olga).await.assert_inertia();
    let queries = counting_queries();
    app.get(page).acting_as(olga).await.assert_inertia();

    queries.load(Ordering::SeqCst)
}

/// `tokens` more tokens of `user`, each used by a client, with a call in the log and a change Olga made for `user` in
/// the browser.
async fn grow(olga: &User, user: &User, tokens: usize) -> laravel::Result<()> {
    for _ in 0..tokens {
        user.token(&[Area::Notes], Access::ReadWrite).await?;
        create!(McpAction {
            holder_type: USER.to_owned(),
            holder_id: user.id,
            holder_name: user.name.clone(),
            token_name: Some("Laptop".to_owned()),
            tool: "notes_add".to_owned(),
            arguments: Json(json!({ "body": "Milk" })),
            outcome: Outcome::Done,
            created_at: laravel::now().timestamp(),
        })
        .await?;
        record_from_browser(olga, user, "notes_add", json!({ "body": "Oil" })).await?;
    }
    let now = laravel::now().timestamp();
    laravel::db::query!(
        "INSERT INTO mcp_token_clients (token_id, name, created_at, updated_at)
            SELECT id, 'claude-code 2.1.0', {now}, {now} FROM api_tokens a
            WHERE NOT EXISTS (SELECT 1 FROM mcp_token_clients c WHERE c.token_id = a.id)"
    )
    .update()
    .await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn each_page_costs_the_same_queries_however_many_holders_and_tokens_it_lists(
    app: Application,
) -> laravel::Result<()> {
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    let ada = User::named("Ada").await?;
    grow(&olga, &ada, 1).await?;
    let pages = [
        "/oversight/mcp/tokens".to_owned(),
        format!("/oversight/mcp/tokens?holder=user:{}", ada.id),
        "/oversight/mcp/actions".to_owned(),
        format!("/oversight/mcp/actions?holder=user:{}", ada.id),
        "/admin/mcp/settings".to_owned(),
    ];
    let mut few = Vec::new();
    for page in &pages {
        few.push(cost(&app, &olga, page).await);
    }

    for (name, tokens) in [("Bob", 3), ("Cara", 3), ("Dan", 2)] {
        grow(&olga, &User::named(name).await?, tokens).await?;
    }
    grow(&olga, &ada, 2).await?;
    let mut many = Vec::new();
    for page in &pages {
        many.push(cost(&app, &olga, page).await);
    }

    assert_eq!(many, few);
    // A count and a page of tokens or entries, the holders to filter by and their names in one query each; the tokens
    // add their last clients, a holder filter on the log the holder's tokens. The settings are in the memory feature
    // store here.
    let budgets = [5, 5, 4, 5, 0];
    for (page, (costs, budget)) in pages.iter().zip(few.iter().zip(budgets)) {
        assert!(costs.iter().all(|(_, used)| *used == budget), "{page}: {costs:?}");
    }

    Ok(())
}
