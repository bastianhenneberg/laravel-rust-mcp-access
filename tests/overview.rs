//! Everyone's tokens and the log, as the application lets each person see them through `McpAdministration`.

mod common;

use common::{Area, User};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel_rust_api_tokens::{ApiToken, USER};
use laravel_rust_mcp_access::oversight::actions::{self, ActionFilter};
use laravel_rust_mcp_access::oversight::tokens::{self, TokenFilter};
use laravel_rust_mcp_access::{Access, ListedAction, McpAction, Outcome, OwnTokens, Visible, record_from_browser};
use serde_json::Value;

async fn admin(name: &str) -> laravel::Result<User> {
    let mut user = User::named(name).await?;
    update!(user { is_admin: true }).await?;

    Ok(user)
}

/// `user` with one more token, returning its id.
async fn token_of(user: &User) -> laravel::Result<i64> {
    user.token(&[Area::Notes], Access::ReadWrite).await?;

    ApiToken::query()
        .filter(ApiToken::holder_id.eq(user.id))
        .order_by(ApiToken::id.desc())
        .first_or_fail()
        .await
        .map(|token| token.id)
}

/// A call of `user`'s token "Laptop", since revoked.
async fn logged(user: &User, arguments: Value) -> laravel::Result<McpAction> {
    create!(McpAction {
        holder_type: USER.to_owned(),
        holder_id: user.id,
        holder_name: user.name.clone(),
        token_name: Some("Laptop".to_owned()),
        tool: "notes_add".to_owned(),
        arguments: Json(arguments),
        outcome: Outcome::Done,
        created_at: laravel::now().timestamp(),
    })
    .await
}

#[laravel::test(app = common::create)]
async fn a_guest_gets_nothing(app: Application) -> laravel::Result<()> {
    for page in ["/oversight/mcp/tokens", "/oversight/mcp/actions"] {
        app.get(page)
            .header("accept", "application/json")
            .await
            .assert_status(401);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn whoever_looks_after_mcp_sees_everyone_the_application_lets_them(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    let bob = admin("Bob").await?;
    let root = User::named("Root").await?;
    let ada_token = token_of(&ada).await?;
    token_of(&bob).await?;
    token_of(&root).await?;

    let list = app
        .get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&olga)
        .await;
    list.assert_ok()
        .assert_json_count_at("tokens", 2)
        .assert_json_path("pages.total", 2)
        .assert_json_path(
            "holders",
            json!([
                { "id": format!("user:{}", ada.id), "name": "Ada" },
                { "id": format!("user:{}", bob.id), "name": "Bob" },
            ]),
        )
        .assert_json_path("revoke_all", Value::Null);
    let tokens: Vec<Value> = list.json()["tokens"].as_array().cloned().unwrap_or_default();
    let of = |name: &str| tokens.iter().find(|token| token["holder"]["name"] == name).cloned();
    let ada_listed = of("Ada").expect("Ada's token");
    assert!(
        ada_listed["revoke"]
            .as_str()
            .is_some_and(|href| href.ends_with(&format!("/{ada_token}")))
    );
    assert_eq!(ada_listed["holder"]["href"], format!("/users/{}", ada.id));
    // Bob is an administrator too, so Olga sees his token but may not end it.
    assert_eq!(of("Bob").expect("Bob's token")["revoke"], Value::Null);

    app.get(format!("/oversight/mcp/tokens?holder=user:{}", ada.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_json_count_at("tokens", 1)
        .assert_json_path("holder_name", "Ada")
        .assert_json_path(
            "revoke_all",
            json!(format!("http://localhost/oversight/mcp/holders/user/{}/tokens", ada.id)),
        );

    Ok(())
}

/// A token of a device, a kind of holder the application's answers don't describe, used just now as no user's is.
async fn token_of_a_device(number: i64) -> laravel::Result<()> {
    let issued_to = User::named(&format!("Device {number}")).await?;
    let mut token = ApiToken::query().find_or_fail(token_of(&issued_to).await?).await?;
    update!(token {
        holder_type: "device".to_owned(),
        last_used_at: Some(laravel::now().timestamp())
    })
    .await
}

fn of_users_alone() -> Application {
    common::configure_with(|provider| provider.administered_by(common::Overseers { kinds: Some(&[USER]) })).create()
}

// 26 devices fill the first page and more, and the one token of a user comes after all of them.
#[laravel::test(app = of_users_alone)]
async fn holders_of_a_kind_the_application_does_not_know_neither_count_nor_fill_a_page(
    app: Application,
) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    token_of(&ada).await?;
    for id in 1..=26 {
        token_of_a_device(id).await?;
    }

    app.get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_count_at("tokens", 1)
        .assert_json_path("tokens.0.holder.name", "Ada")
        .assert_json_path("pages.total", 1)
        .assert_json_path("pages.last", 1)
        .assert_json_path("holders", json!([{ "id": format!("user:{}", ada.id), "name": "Ada" }]));
    app.get("/oversight/mcp/tokens?holder=device:1")
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_path("pages.total", 0);

    // The application's own uses, such as an MCP tool, count the same.
    let listed = tokens::list(Visible::Everyone, &TokenFilter::default()).await?;
    assert_eq!(listed.total(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_of_every_kind_count_unless_the_application_names_those_it_knows(
    _app: Application,
) -> laravel::Result<()> {
    token_of(&User::named("Ada").await?).await?;
    token_of_a_device(1).await?;

    let listed = tokens::list(Visible::Everyone, &TokenFilter::default()).await?;
    assert_eq!(listed.total(), 2);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_hidden_holder_is_left_out_everywhere_even_by_id(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let root = User::named("Root").await?;
    let root_token = token_of(&root).await?;
    logged(&root, json!({})).await?;

    app.get(format!("/oversight/mcp/tokens?holder=user:{}", root.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_count_at("tokens", 0)
        .assert_json_path("pages.total", 0)
        .assert_json_path("holders", json!([]))
        .assert_json_path("holder_name", Value::Null);
    app.get(format!("/oversight/mcp/actions?holder=user:{}", root.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_count_at("actions", 0)
        .assert_json_path("holders", json!([]))
        .assert_json_path("tokens", json!([]));
    app.delete(format!("/oversight/mcp/tokens/{root_token}"))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_status(404);
    app.delete(format!("/oversight/mcp/holders/user/{}/tokens", root.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_status(404);

    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn anyone_else_sees_and_revokes_only_their_own(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let ada_token = token_of(&ada).await?;
    let bob_token = token_of(&bob).await?;

    app.get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_json_count_at("tokens", 1)
        .assert_json_path("tokens.0.holder.name", "Bob")
        .assert_json_path("holders", json!([{ "id": format!("user:{}", bob.id), "name": "Bob" }]));
    app.get(format!("/oversight/mcp/tokens?holder=user:{}", ada.id))
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_json_count_at("tokens", 0)
        .assert_json_path("holder_name", Value::Null);
    app.delete(format!("/oversight/mcp/tokens/{ada_token}"))
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_status(404);

    app.delete(format!("/oversight/mcp/tokens/{bob_token}"))
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_no_content();
    assert_eq!(
        ApiToken::query()
            .get()
            .await?
            .into_iter()
            .map(|token| token.id)
            .collect::<Vec<_>>(),
        [ada_token]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn seeing_only_ones_own_leaves_out_another_kind_of_holder_with_the_same_key(
    app: Application,
) -> laravel::Result<()> {
    let bob = User::named("Bob").await?;
    token_of(&bob).await?;
    let mut robots = ApiToken::query().find_or_fail(token_of(&bob).await?).await?;
    update!(robots {
        holder_type: "robot".to_owned()
    })
    .await?;
    logged(&bob, json!({ "body": "Milk" })).await?;
    let mut robots_call = logged(&bob, json!({ "body": "Oil" })).await?;
    update!(robots_call {
        holder_type: "robot".to_owned()
    })
    .await?;

    app.get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_json_count_at("tokens", 1)
        .assert_json_path("tokens.0.holder.name", "Bob");
    app.get("/oversight/mcp/actions")
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_json_count_at("actions", 1)
        .assert_json_path("actions.0.arguments", json!({ "body": "Milk" }));
    app.delete(format!("/oversight/mcp/tokens/{}", robots.id))
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_what_one_may_see_but_not_change_is_forbidden(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let bob = admin("Bob").await?;
    let bob_token = token_of(&bob).await?;

    app.delete(format!("/oversight/mcp/tokens/{bob_token}"))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_status(403);
    app.delete(format!("/oversight/mcp/holders/user/{}/tokens", bob.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_status(403);
    app.delete("/oversight/mcp/holders/user/0/tokens")
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_status(404);

    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

/// What the application noted of the revocations, in their order.
async fn noted() -> laravel::Result<Vec<Value>> {
    let actions = McpAction::query()
        .filter(McpAction::tool.eq("tokens_revoke"))
        .order_by(McpAction::id.asc())
        .get()
        .await?;

    Ok(actions.into_iter().map(|action| action.arguments.0).collect())
}

#[laravel::test(app = common::create)]
async fn the_application_hears_of_what_was_revoked_and_of_nothing_else(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    let first = token_of(&ada).await?;
    token_of(&ada).await?;
    token_of(&ada).await?;
    let all = format!("/oversight/mcp/holders/user/{}/tokens", ada.id);

    for path in [&format!("/oversight/mcp/tokens/{first}"), &all, &all] {
        app.delete(path)
            .header("accept", "application/json")
            .acting_as(&olga)
            .await
            .assert_no_content();
    }

    assert_eq!(ApiToken::query().count().await?, 0);
    // The last time there was nothing left to revoke.
    assert_eq!(noted().await?, [json!({ "name": "Laptop" }), json!({ "count": 2 })]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_keep_working_when_the_application_cant_note_that_they_were_revoked(
    app: Application,
) -> laravel::Result<()> {
    let unlogged = admin("Unlogged").await?;
    let ada = User::named("Ada").await?;
    let token = token_of(&ada).await?;

    for path in [
        format!("/oversight/mcp/tokens/{token}"),
        format!("/oversight/mcp/holders/user/{}/tokens", ada.id),
    ] {
        app.delete(path)
            .header("accept", "application/json")
            .acting_as(&unlogged)
            .await
            .assert_status(500);
    }

    assert!(ApiToken::query().find(token).await?.is_some());
    assert_eq!(noted().await?, Vec::<Value>::new());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_that_is_no_holder_is_not_found(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    token_of(&ada).await?;
    logged(&ada, json!({})).await?;

    for path in [
        "/oversight/mcp/holders/user/abc/tokens".to_owned(),
        format!("/oversight/mcp/holders/robot/{}/tokens", ada.id),
        format!("/oversight/mcp/holders/user/{}/tokens", ada.id + 1000),
        // A kind is no holder's when it holds the `:` that ends it in `<kind>:<id>`.
        format!("/oversight/mcp/holders/us:er/{}/tokens", ada.id),
        format!("/oversight/mcp/holders/user:{}/{}/tokens", ada.id, ada.id),
    ] {
        app.delete(path)
            .header("accept", "application/json")
            .acting_as(&olga)
            .await
            .assert_status(404);
    }
    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_filter_that_names_no_holder_is_dropped_like_every_unreadable_filter(
    app: Application,
) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    token_of(&ada).await?;
    logged(&ada, json!({})).await?;

    for (list, rows) in [("tokens", "tokens"), ("actions", "actions")] {
        app.get(format!("/oversight/mcp/{list}?holder=user:abc"))
            .header("accept", "application/json")
            .acting_as(&olga)
            .await
            .assert_ok()
            .assert_json_count_at(rows, 1)
            .assert_json_path("query.holder", Value::Null);
    }

    Ok(())
}

// No holder's kind nor tool's name holds a control character, and the database refuses a NUL: such a filter is
// dropped as one that doesn't parse, rather than ending in an error.
#[laravel::test(app = common::create)]
async fn a_filter_with_a_control_character_is_dropped_like_every_unreadable_filter(
    app: Application,
) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    token_of(&ada).await?;
    logged(&ada, json!({})).await?;

    for holder in [
        format!("us%00er:{}", ada.id),
        format!("%07:{}", ada.id),
        format!(":{}", ada.id),
    ] {
        for (list, rows) in [("tokens", "tokens"), ("actions", "actions")] {
            app.get(format!("/oversight/mcp/{list}?holder={holder}"))
                .header("accept", "application/json")
                .acting_as(&olga)
                .await
                .assert_ok()
                .assert_json_count_at(rows, 1)
                .assert_json_path("query.holder", Value::Null);
        }
    }
    app.get("/oversight/mcp/actions?tool=notes%00list")
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_count_at("actions", 1)
        .assert_json_path("query.tool", Value::Null);

    let with_control_character = ActionFilter {
        tool: Some("notes\0list".to_owned()),
        ..ActionFilter::default()
    };
    assert_eq!(
        actions::list(Visible::Everyone, &with_control_character).await?.total(),
        1
    );

    // And a holder's kind in the path names nobody.
    app.delete(format!("/oversight/mcp/holders/us%00er/{}/tokens", ada.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_status(404);
    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_nobody_may_see_or_nobody_is_lists_nothing_and_keeps_the_filter(
    app: Application,
) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    let root = User::named("Root").await?;
    token_of(&ada).await?;
    token_of(&root).await?;
    logged(&ada, json!({})).await?;
    logged(&root, json!({})).await?;

    for holder in [
        format!("robot:{}", ada.id),
        format!("user:{}", ada.id + 1000),
        format!("user:{}", root.id),
    ] {
        for (list, rows) in [("tokens", "tokens"), ("actions", "actions")] {
            app.get(format!("/oversight/mcp/{list}?holder={holder}"))
                .header("accept", "application/json")
                .acting_as(&olga)
                .await
                .assert_ok()
                .assert_json_count_at(rows, 0)
                .assert_json_path("query.holder", json!(holder));
        }
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_takes_days_up_to_the_last_a_timestamp_holds(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    logged(&ada, json!({})).await?;

    for (days, found) in [
        ("from=9999-12-30", 0),
        ("from=9999-12-31", 0),
        ("to=9999-12-30", 1),
        ("to=9999-12-31", 1),
        ("from=2000-01-01&to=9999-12-31", 1),
    ] {
        app.get(format!("/oversight/mcp/actions?{days}"))
            .header("accept", "application/json")
            .acting_as(&olga)
            .await
            .assert_ok()
            .assert_json_count_at("actions", found);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_for_an_applications_own_uses_takes_the_same_days(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    logged(&ada, json!({})).await?;
    let last = Date::constant(9999, 12, 31);

    let from_last = ActionFilter {
        from: Some(last),
        ..ActionFilter::default()
    };
    let up_to_last = ActionFilter {
        to: Some(last),
        ..ActionFilter::default()
    };

    assert_eq!(actions::list(Visible::Everyone, &from_last).await?.total(), 0);
    assert_eq!(actions::list(Visible::Everyone, &up_to_last).await?.total(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn every_token_of_a_holder_is_revoked_at_once(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    token_of(&ada).await?;
    token_of(&ada).await?;
    let bob_token = token_of(&bob).await?;

    app.delete(format!("/oversight/mcp/holders/user/{}/tokens", ada.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_no_content();

    assert_eq!(
        ApiToken::query()
            .get()
            .await?
            .into_iter()
            .map(|token| token.id)
            .collect::<Vec<_>>(),
        [bob_token]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_lists_what_tokens_changed_with_its_filters(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    let ada_token = token_of(&ada).await?;
    logged(&ada, json!({ "body": "Milk" })).await?;
    record_from_browser(&olga, &ada, "notes_add", json!({ "name": "New" })).await?;

    app.get(format!("/oversight/mcp/actions?holder=user:{}", ada.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_count_at("actions", 2)
        .assert_json_path("actions.0.via_browser", true)
        .assert_json_path("actions.0.by", "Olga")
        .assert_json_path("actions.0.arguments", json!({ "name": "New" }))
        .assert_json_path("actions.0.holder_href", json!(format!("/users/{}", ada.id)))
        .assert_json_path("actions.1.via_browser", false)
        .assert_json_path("holders", json!([{ "id": format!("user:{}", ada.id), "name": "Ada" }]))
        .assert_json_path("tokens", json!([{ "id": ada_token, "name": "Laptop" }]))
        // The tools that write, the entrances' among them.
        .assert_json_path(
            "tools",
            json!(["notes_add", "notes_suggest", "notes_add_slowly", "notes_add_then_panic"]),
        )
        .assert_json_path("outcomes", json!(["done", "suggested", "invalid", "denied", "failed"]));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_change_made_in_the_browser_is_logged_without_its_secrets(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    let arguments = json!({
        "name": "Deploy",
        "password": "hunter2",
        "token": { "ada@example.com": "tok_1" },
        "note": "x".repeat(250),
    });
    record_from_browser(&olga, &ada, "tokens_issue", arguments).await?;

    app.get(format!("/oversight/mcp/actions?holder=user:{}", ada.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_path(
            "actions.0.arguments",
            json!({
                "name": "Deploy",
                "password": "[removed]",
                "token": { "[removed] 1": "[removed]" },
                "note": format!("{}… [50 more characters]", "x".repeat(200)),
            }),
        );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn only_a_change_made_in_the_browser_names_who_made_it(app: Application) -> laravel::Result<()> {
    let olga = admin("Olga").await?;
    let ada = User::named("Ada").await?;
    record_from_browser(&olga, &ada, "tokens_issue", json!({ "name": "New" })).await?;
    // A tool that takes a field `by`, called through a token: the client chose it.
    let forged = json!({ "by": { "kind": USER, "id": olga.id, "name": "Olga" }, "body": "Milk" });
    let from_token = logged(&ada, forged.clone()).await?;

    app.get(format!("/oversight/mcp/actions?holder=user:{}", ada.id))
        .header("accept", "application/json")
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_json_count_at("actions", 2)
        .assert_json_path("actions.0.via_browser", false)
        .assert_json_path("actions.0.by", Value::Null)
        .assert_json_path("actions.0.arguments", forged.clone())
        .assert_json_path("actions.1.via_browser", true)
        .assert_json_path("actions.1.by", "Olga")
        .assert_json_path("actions.1.tool", "tokens_issue")
        .assert_json_path("actions.1.arguments", json!({ "name": "New" }));

    let own = serde_json::to_value(ListedAction::own(from_token))?;
    assert_eq!((&own["by"], &own["arguments"]), (&Value::Null, &forged));

    Ok(())
}

fn unanswered() -> Application {
    common::configure_with(|provider| provider).create()
}

fn own_tokens() -> Application {
    common::configure_with(|provider| provider.administered_by(OwnTokens::<User>::new())).create()
}

#[laravel::test(app = common::create)]
async fn someone_the_application_turns_away_finds_no_page_and_revokes_nothing(app: Application) -> laravel::Result<()> {
    let ada = admin("Ada").await?;
    let ada_token = token_of(&ada).await?;
    let mut former = admin("Former").await?;
    update!(former { is_active: false }).await?;

    for path in ["/oversight/mcp/tokens", "/oversight/mcp/actions"] {
        app.get(path)
            .header("accept", "application/json")
            .await
            .assert_unauthorized();
        app.get(path)
            .header("accept", "application/json")
            .acting_as(&former)
            .await
            .assert_not_found();
    }
    app.delete(format!("/oversight/mcp/tokens/{ada_token}"))
        .header("accept", "application/json")
        .acting_as(&former)
        .await
        .assert_not_found();
    app.delete(format!("/oversight/mcp/holders/user/{}/tokens", ada.id))
        .header("accept", "application/json")
        .acting_as(&former)
        .await
        .assert_not_found();

    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = unanswered)]
async fn without_the_applications_answers_the_pages_are_not_there(app: Application) -> laravel::Result<()> {
    let ada = admin("Ada").await?;
    let ada_token = token_of(&ada).await?;
    logged(&ada, json!({})).await?;

    for path in ["/oversight/mcp/tokens", "/oversight/mcp/actions", "/admin/mcp/settings"] {
        app.get(path)
            .header("accept", "application/json")
            .acting_as(&ada)
            .await
            .assert_not_found();
    }
    app.delete(format!("/oversight/mcp/tokens/{ada_token}"))
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_not_found();

    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = own_tokens)]
async fn an_application_of_users_alone_shows_each_their_own_tokens(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = admin("Bob").await?;
    let ada_token = token_of(&ada).await?;
    let bob_token = token_of(&bob).await?;

    app.get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_json_count_at("tokens", 1)
        .assert_json_path("tokens.0.holder.name", "Bob")
        .assert_json_path("holders", json!([{ "id": format!("user:{}", bob.id), "name": "Bob" }]));
    app.delete(format!("/oversight/mcp/tokens/{ada_token}"))
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_status(404);
    app.delete(format!("/oversight/mcp/tokens/{bob_token}"))
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_no_content();

    assert_eq!(
        ApiToken::query()
            .get()
            .await?
            .into_iter()
            .map(|token| token.id)
            .collect::<Vec<_>>(),
        [ada_token]
    );

    Ok(())
}
