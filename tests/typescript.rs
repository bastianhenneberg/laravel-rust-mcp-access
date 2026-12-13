//! With the `typescript` feature: the TypeScript ts-rs writes for the types pages show, compared with
//! `tests/fixtures/typescript.ts`, and checked against what serde sends. Run with `MCP_ACCESS_BLESS=1` to rewrite the
//! fixture after an intended change.
#![cfg(feature = "typescript")]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use common::{Area, User};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::oversight::Direction;
use laravel_rust_mcp_access::oversight::actions::ActionSort;
use laravel_rust_mcp_access::oversight::tokens::{TokenSort, TokenStatus};
use laravel_rust_mcp_access::{
    Access, AreaState, ListedAction, ListedToken, McpAction, OfferedArea, record_from_browser,
};
use serde::Serialize;
use serde_json::Value;
use ts_rs::{Config, TS, TypeVisitor};

/// Every named type a type uses, by its TypeScript name, as laravel-rust-wayfinder collects them.
struct Declarations {
    config: Config,
    found: BTreeMap<String, String>,
}

impl TypeVisitor for Declarations {
    fn visit<T: TS + ?Sized + 'static>(&mut self) {
        if T::output_path().is_none() {
            return;
        }
        let declaration = format!("{}export {}", T::docs().unwrap_or_default(), T::decl(&self.config));
        if self.found.insert(T::ident(&self.config), declaration).is_none() {
            T::visit_dependencies(self);
        }
    }
}

fn declarations() -> Declarations {
    let mut declarations = Declarations {
        config: Config::new().with_large_int("number"),
        found: BTreeMap::new(),
    };
    declarations.visit::<ListedToken>();
    declarations.visit::<ListedAction>();
    declarations.visit::<OfferedArea>();
    declarations.visit::<Access>();
    declarations.visit::<AreaState>();
    declarations.visit::<TokenStatus>();
    declarations.visit::<TokenSort>();
    declarations.visit::<ActionSort>();
    declarations.visit::<Direction>();
    declarations
}

/// `declaration` without its documentation comments.
fn without_comments(declaration: &str) -> String {
    let mut rest = declaration;
    let mut kept = String::new();
    while let Some((before, after)) = rest.split_once("/**") {
        kept.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, after)| after);
    }
    kept + rest
}

/// Every field serde sends is declared, and every declared field that isn't optional is sent.
fn assert_declares_what_serde_sends<T: Serialize + TS>(value: &T) {
    assert_declares::<T>(&json!(value));
}

fn assert_declares<T: TS>(sent: &Value) {
    let sent: Vec<&String> = sent.as_object().into_iter().flat_map(|fields| fields.keys()).collect();
    let declaration = without_comments(&T::decl(&Config::new()));
    let fields = declaration.split_once('{').map_or("", |(_, fields)| fields);
    let declared: Vec<&str> = fields
        .split(',')
        .filter_map(|field| field.trim().split_once(": "))
        .map(|(name, _)| name)
        .collect();
    for field in &sent {
        assert!(
            declared.contains(&field.as_str()) || declared.contains(&format!("{field}?").as_str()),
            "{field} is sent but missing in {declaration}"
        );
    }
    for name in declared {
        assert!(
            name.ends_with('?') || sent.iter().any(|field| *field == name),
            "{name} is declared but not sent: {declaration}"
        );
    }
}

#[test]
fn the_typescript_of_the_types_pages_show_stays_as_it_was() {
    let written: String = declarations()
        .found
        .into_values()
        .map(|declaration| declaration + "\n\n")
        .collect();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/typescript.ts");
    if std::env::var_os("MCP_ACCESS_BLESS").is_some() {
        fs::write(&fixture, &written).unwrap();
    }

    assert_eq!(
        written,
        fs::read_to_string(&fixture).unwrap(),
        "run with MCP_ACCESS_BLESS=1"
    );
}

#[test]
fn typescript_knows_the_types_by_these_names() {
    let names: Vec<String> = declarations().found.into_keys().collect();

    assert_eq!(
        names,
        [
            "JsonValue",
            "McpActionEntry",
            "McpActionOutcome",
            "McpActionSort",
            "McpArea",
            "McpAreaState",
            "McpDirection",
            "McpToken",
            "McpTokenAccess",
            "McpTokenArea",
            "McpTokenHolder",
            "McpTokenSort",
            "McpTokenStatus",
        ]
    );
}

#[laravel::test(app = common::create)]
async fn the_typescript_names_the_fields_serde_sends(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    ada.token(&[Area::Notes], Access::Read).await?;
    let listed = ListedToken::all::<Area>(ada.tokens().await?, |token| Ok(format!("/revoke/{}", token.id))).await?;
    for token in listed {
        assert_declares_what_serde_sends(&token);
    }
    let everyones = app
        .get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .json();
    assert_declares::<ListedToken>(&everyones["tokens"][0]);

    record_from_browser(&ada, &ada, "notes_update", json!({ "id": 1 })).await?;
    let action = McpAction::query().first().await?.or_abort(500)?;
    assert_declares_what_serde_sends(&ListedAction::own(action));

    Ok(())
}
