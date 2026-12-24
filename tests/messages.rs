//! The package's messages and the German translation it brings.

mod common;

use std::collections::BTreeSet;

use common::User;
use laravel::lang;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_mcp_access::{AREAS_REQUIRED, Access, NewToken, issue};
use serde_json::{Map, Value};

/// A new message without a translation fails here, and so does the translation of one that is gone.
#[laravel::test]
fn every_message_is_translated_into_german() {
    let messages: BTreeSet<&str> = include_str!("../src/messages.rs")
        .split("pub const ")
        .skip(1)
        .map(|message| message.split('"').nth(1).expect("a message is one string"))
        .collect();
    let german: Map<String, Value> = serde_json::from_str(include_str!("../lang/de.json")).expect("valid JSON");

    assert!(messages.contains(AREAS_REQUIRED), "the messages were found");
    assert_eq!(german.keys().map(String::as_str).collect::<BTreeSet<_>>(), messages);
}

#[laravel::test(app = common::create)]
async fn a_refusal_is_told_in_the_current_language(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let none = || NewToken {
        name: "Laptop".to_owned(),
        access: Access::Read,
        areas: Vec::new(),
        expires_in_days: None,
    };

    for (language, message) in [("en", AREAS_REQUIRED), ("de", "Wähle mindestens einen Bereich.")] {
        lang::set_locale(language);
        let refused = issue(&ada, none()).await;
        let refused = refused.map(|_| ()).expect_err("it is refused");
        assert_eq!(
            refused.downcast_ref::<InvalidInput>(),
            Some(&InvalidInput::new().with("areas", message)),
            "{language}"
        );
    }

    Ok(())
}
