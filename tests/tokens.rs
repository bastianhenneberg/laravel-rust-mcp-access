mod common;

use std::collections::HashMap;

use common::{ADMIN, Area, NOTES, User};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_mcp_access::{
    AREA_CLOSED, AREAS_REQUIRED, ARGUMENTS_UNREADABLE, Access, AreaState, ListedToken, MESSAGES, McpSettings, NewToken,
    OfferedArea, WRITE, WRITE_CLOSED, access_of, issue, last_clients_of, offered_to, reaches,
};

fn new_token(areas: &[Area], access: Access) -> NewToken<Area> {
    NewToken {
        name: "Laptop".to_owned(),
        access,
        areas: areas.to_vec(),
        expires_in_days: None,
    }
}

fn abilities(token: &ApiToken) -> Vec<&str> {
    let mut names: Vec<&str> = token.abilities.0.iter().map(String::as_str).collect();
    names.sort_unstable();
    names
}

#[test]
fn every_error_is_listed_once_under_a_name_of_its_own() {
    assert_eq!(
        MESSAGES,
        [
            ("mcp_access_areas_required", AREAS_REQUIRED),
            ("mcp_access_area_closed", AREA_CLOSED),
            ("mcp_access_write_closed", WRITE_CLOSED),
            ("mcp_access_arguments_unreadable", ARGUMENTS_UNREADABLE),
        ]
    );
}

#[laravel::test(app = common::create)]
async fn a_token_is_an_api_token_with_its_areas_and_writing_as_abilities(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let writing = issue(&ada, new_token(&[Area::Notes], Access::ReadWrite)).await?;
    let reading = issue(
        &ada,
        NewToken {
            expires_in_days: Some(30),
            ..new_token(&[Area::Notes], Access::Read)
        },
    )
    .await?;

    assert!(
        writing
            .plain_text_token
            .expose()
            .starts_with(&format!("cm_{}_", writing.token.id))
    );
    let writing = ApiToken::find_or_fail(writing.token.id).await?;
    assert_eq!(abilities(&writing), [WRITE.name(), NOTES.name()]);
    assert_eq!(access_of(&writing), Access::ReadWrite);
    assert!(reaches(&ada, &writing, Area::Notes).await?);
    assert!(!reaches(&ada, &writing, Area::Admin).await?);
    let reading = ApiToken::find_or_fail(reading.token.id).await?;
    assert_eq!(abilities(&reading), [NOTES.name()]);
    assert_eq!(access_of(&reading), Access::Read);
    let lasts = (reading.expires_at.as_second() - laravel::now().timestamp().as_second() + 60) / 86_400;
    assert_eq!(lasts, 30);
    assert_eq!(ada.tokens().await?.len(), 2);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_reaches_only_areas_its_holder_may_reach(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for areas in [&[][..], &[Area::Admin][..], &[Area::Notes, Area::Admin][..]] {
        let refused = issue(&ada, new_token(areas, Access::Read)).await.unwrap_err();
        let error = if areas.is_empty() { AREAS_REQUIRED } else { AREA_CLOSED };

        assert_eq!(
            refused.downcast_ref::<InvalidInput>(),
            Some(&InvalidInput::new().with("areas", error)),
            "{areas:?}"
        );
    }
    assert!(ada.tokens().await?.is_empty());
    assert_eq!(
        offered_to(&ada).await?,
        [OfferedArea {
            name: NOTES.name(),
            label: NOTES.label(),
            preselected: true,
            closed: false
        }]
    );

    let mut ada = ada;
    update!(ada { is_admin: true }).await?;
    issue(&ada, new_token(&[Area::Notes, Area::Admin], Access::Read)).await?;
    let admin = OfferedArea {
        name: ADMIN.name(),
        label: ADMIN.label(),
        preselected: false,
        closed: false,
    };
    assert_eq!(offered_to(&ada).await?[1], admin);

    // Switched off, an area is still shown, but no new token reaches it...
    McpSettings::current()
        .await?
        .with_state(Area::Admin, AreaState::Off)
        .save()
        .await?;
    assert_eq!(offered_to(&ada).await?[1], OfferedArea { closed: true, ..admin });
    let refused = issue(&ada, new_token(&[Area::Notes, Area::Admin], Access::Read))
        .await
        .unwrap_err();
    assert_eq!(
        refused.downcast_ref::<InvalidInput>(),
        Some(&InvalidInput::new().with("areas", AREA_CLOSED))
    );
    issue(&ada, new_token(&[Area::Notes], Access::Read)).await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_who_may_not_write_issues_only_tokens_that_read(_app: Application) -> laravel::Result<()> {
    let reader = User::named("Reader").await?;

    let refused = issue(&reader, new_token(&[Area::Notes], Access::ReadWrite))
        .await
        .unwrap_err();

    assert_eq!(
        refused.downcast_ref::<InvalidInput>(),
        Some(&InvalidInput::new().with("access", WRITE_CLOSED))
    );
    assert!(reader.tokens().await?.is_empty());
    issue(&reader, new_token(&[Area::Notes], Access::Read)).await?;

    Ok(())
}

/// Notes that the client `name` used the token `id`, as the server does when it introduces itself.
async fn used_by(id: i64, name: &str) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    laravel::db::query!(
        "INSERT INTO mcp_token_clients (token_id, name, created_at, updated_at) VALUES ({id}, {name}, {now}, {now})"
    )
    .update()
    .await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_are_listed_all_at_once_in_their_order_each_with_its_client(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let reading = issue(&ada, new_token(&[Area::Notes], Access::Read)).await?.token.id;
    let writing = issue(&ada, new_token(&[Area::Notes], Access::ReadWrite))
        .await?
        .token
        .id;
    used_by(writing, "claude-code 2.1.0").await?;
    let tokens = vec![
        ApiToken::find_or_fail(writing).await?,
        ApiToken::find_or_fail(reading).await?,
    ];

    assert_eq!(
        last_clients_of(&tokens).await?,
        HashMap::from([(writing, "claude-code 2.1.0".to_owned())])
    );
    assert!(last_clients_of(&[]).await?.is_empty());

    let listed = ListedToken::all::<Area>(tokens.clone(), |token| Ok(format!("/revoke/{}", token.id))).await?;
    let listed = serde_json::to_value(listed)?;
    let shown = |field: &str| {
        listed
            .as_array()
            .unwrap()
            .iter()
            .map(|token| token[field].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown("id"), [json!(writing), json!(reading)]);
    assert_eq!(shown("access"), [json!("read_write"), json!("read")]);
    assert_eq!(shown("last_client"), [json!("claude-code 2.1.0"), json!(null)]);
    assert_eq!(
        shown("revoke"),
        [json!(format!("/revoke/{writing}")), json!(format!("/revoke/{reading}"))]
    );
    // ...as the one by one listing does,
    assert_eq!(
        listed[0],
        serde_json::to_value(ListedToken::new::<Area>(tokens[0].clone(), format!("/revoke/{writing}")).await?)?
    );
    assert!(
        ListedToken::all::<Area>(Vec::new(), |_| unreachable!())
            .await?
            .is_empty()
    );

    // ...and a URL that can't be made fails the list.
    let refused = ListedToken::all::<Area>(tokens, |_| laravel::abort!(500, "No route"))
        .await
        .unwrap_err();
    assert_eq!(refused.to_string(), "No route");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_clients_of_a_holders_tokens_leave_out_everyone_elses(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let adas = issue(&ada, new_token(&[Area::Notes], Access::Read)).await?.token.id;
    let bobs = issue(&bob, new_token(&[Area::Notes], Access::Read)).await?.token.id;
    used_by(adas, "claude-code 2.1.0").await?;
    used_by(bobs, "cursor 1.7").await?;

    assert_eq!(
        last_clients_of(&ada.tokens().await?).await?,
        HashMap::from([(adas, "claude-code 2.1.0".to_owned())])
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_given_every_ability_is_listed_as_reaching_every_area(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let everything = ada.create_token("Console").every_ability().await?.token;

    let listed = serde_json::to_value(ListedToken::new::<Area>(everything, "/revoke".to_owned()).await?)?;

    assert_eq!(
        (
            listed["every_area"].clone(),
            listed["areas"].clone(),
            listed["access"].clone()
        ),
        (json!(true), json!([]), json!("read_write"))
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_are_listed_with_what_they_reach_and_how_far(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = issue(&ada, new_token(&[Area::Notes], Access::Read)).await?;
    let token = ApiToken::find_or_fail(issued.token.id).await?;

    let listed = serde_json::to_value(ListedToken::new::<Area>(token.clone(), "/revoke".to_owned()).await?)?;
    assert_eq!(listed["areas"], json!([{ "name": "notes", "label": "Notes" }]));
    assert_eq!(listed["every_area"], false);
    assert_eq!(listed["access"], "read");
    assert_eq!(listed["expired"], false);
    assert_eq!(listed["revoke"], "/revoke");
    assert_eq!(
        (listed["connected"].clone(), listed["last_client"].clone()),
        (json!(false), json!(null))
    );
    assert!(listed.get("secret_hash").is_none());
    assert!(listed.get("holder").is_none());

    // Among everyone's tokens it says whose it is, and whoever may only look gets no way to revoke it...
    let theirs = ListedToken::new::<Area>(token, "/revoke".to_owned())
        .await?
        .held_by(
            "Importer".to_owned(),
            Some("/service-accounts/1".to_owned()),
            Some("Service account".to_owned()),
        )
        .locked();
    let theirs = serde_json::to_value(theirs)?;
    assert_eq!(
        theirs["holder"],
        json!({ "name": "Importer", "href": "/service-accounts/1", "kind": "Service account" })
    );
    assert_eq!(theirs["revoke"], json!(null));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_area_is_given_only_to_who_may_reach_it(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let mut root = User::named("Root").await?;
    update!(root { is_admin: true }).await?;

    let given = async |user: &User| -> laravel::Result<Vec<bool>> {
        let mut given = Vec::new();
        for ability in [NOTES, ADMIN, WRITE] {
            given.push(laravel_rust_mcp_access::may_grant(user, &ability).await?);
        }
        Ok(given)
    };

    assert_eq!(given(&ada).await?, [true, false, true]);
    assert_eq!(given(&root).await?, [true, true, true]);

    Ok(())
}
