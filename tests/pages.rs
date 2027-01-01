//! The settings page and `laravel mcp-access:ui`, which writes the package's pages into the application.
#![cfg(feature = "ui")]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Area, User};
use laravel::axum::http::Method;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_mcp_access::{Access, AreaState, McpSettings, assert_ui_current};

/// The test application where the pages are, so the types are generated for them.
fn in_the_crates_directory() -> Application {
    common::configure()
        .with_env("APP_BASE_PATH", env!("CARGO_MANIFEST_DIR"))
        .create()
}

/// The TypeScript the pages read their props from, as `wayfinder:generate` writes it into an application: checked in
/// at `resources/js/wayfinder`, so the pages are type-checked here. `MCP_ACCESS_BLESS=1` writes it anew.
#[laravel::test(app = in_the_crates_directory)]
async fn the_types_of_the_pages_are_current(app: Application) -> laravel::Result<()> {
    let command = if std::env::var_os("MCP_ACCESS_BLESS").is_some() {
        "wayfinder:generate"
    } else {
        "wayfinder:generate --check"
    };

    app.command(command).await.assert_successful();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_page_shows_the_switches(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    app.get("/admin/mcp/settings")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("enabled", true)
        .has_count("areas", 2)
        .equals("areas.0.name", "notes")
        .equals("areas.0.label", "Notes")
        .equals("states", json!(["on", "read_only", "off"]))
        .satisfies("action", |action: String| action.ends_with("/admin/mcp/settings"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_on_the_page_leads_back_to_it_with_a_toast(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    // As Inertia's router sends it: a JSON body from a page that wants a page back.
    app.put("/admin/mcp/settings")
        .acting_as(&ada)
        .json(json!({ "enabled": true, "areas": { "admin": "off" } }))
        .header("accept", "text/html, application/xhtml+xml")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("areas.1.state", "off")
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp-access.settings.saved" }),
        );

    assert_eq!(McpSettings::current().await?.state(Area::Admin), AreaState::Off);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_switch_moved_on_the_page_leads_back_to_it_with_a_toast(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let click = async |state: &str| {
        app.patch("/admin/mcp/settings")
            .acting_as(&ada)
            .json(json!({ "areas": { "admin": state }, "areas_seen": { "admin": "on" } }))
            .header("accept", "text/html, application/xhtml+xml")
            .follow_redirects()
            .await
    };

    click("off")
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("areas.1.state", "off")
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp-access.settings.saved" }),
        );
    // From a second page still open from before.
    click("read_only")
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("areas.1.state", "off")
        .flash(
            "toast",
            json!({ "type": "error", "message": "mcp-access.settings.changed_meanwhile" }),
        );

    Ok(())
}

// As Inertia's router sends it: the page comes back with the reason, which it shows at the switch.
#[laravel::test(app = common::create)]
async fn opening_on_the_page_leads_back_to_it_with_what_the_application_asks_for(
    app: Application,
) -> laravel::Result<()> {
    let mut cautious = User::named("Cautious").await?;
    update!(cautious { is_admin: true }).await?;
    McpSettings::current().await?.with_enabled(false).save().await?;

    for method in [Method::PATCH, Method::PUT] {
        app.request(method, "/admin/mcp/settings")
            .acting_as(&cautious)
            .json(json!({ "enabled": true }))
            .header("accept", "text/html, application/xhtml+xml")
            .header("referer", "http://localhost/admin/mcp/settings")
            .follow_redirects()
            .await
            .assert_inertia()
            .component("vendor/mcp-access/Settings")
            .equals("enabled", false)
            .equals("errors.password", common::CONFIRM_FIRST);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_token_pages_render_in_the_browser(app: Application) -> laravel::Result<()> {
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    let ada = User::named("Ada").await?;
    ada.token(&[Area::Notes], Access::ReadWrite).await?;

    app.get("/oversight/mcp/tokens")
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Tokens")
        .has_count("tokens", 1)
        .equals("tokens.0.holder.name", "Ada")
        .equals("statuses", json!(["connected", "idle", "expired"]))
        .satisfies("log", |log: String| log.ends_with("/oversight/mcp/actions"));
    app.get("/oversight/mcp/actions")
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Actions")
        .has_count("actions", 0)
        .satisfies("token_list", |list: String| list.ends_with("/oversight/mcp/tokens"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_in_the_browser_leads_back_with_a_toast(app: Application) -> laravel::Result<()> {
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    let ada = User::named("Ada").await?;
    ada.token(&[Area::Notes], Access::ReadWrite).await?;
    ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let first = ApiToken::query().order_by(ApiToken::id.asc()).first_or_fail().await?;

    app.delete(format!("/oversight/mcp/tokens/{}", first.id))
        .acting_as(&olga)
        .header("accept", "text/html, application/xhtml+xml")
        .header("referer", "http://localhost/oversight/mcp/tokens")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Tokens")
        .has_count("tokens", 1)
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp-access.tokens.revoked" }),
        );
    app.delete(format!("/oversight/mcp/holders/user/{}/tokens", ada.id))
        .acting_as(&olga)
        .header("accept", "text/html, application/xhtml+xml")
        .header("referer", "http://localhost/oversight/mcp/tokens")
        .follow_redirects()
        .await
        .assert_inertia()
        .has_count("tokens", 0)
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp-access.tokens.revoked_all", "replace": { "count": 1 } }),
        );

    Ok(())
}

/// The shadcn/ui components the pages use, as an application that has them keeps them.
const SHADCN: [&str; 9] = [
    "badge",
    "button",
    "checkbox",
    "dialog",
    "field",
    "input",
    "label",
    "radio-group",
    "switch",
];

fn base_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// An application in a folder of its own, emptied at the start of each run (a folder that can't be emptied fails
/// the test that finds files in it).
fn in_folder(name: &str) -> Application {
    let _ = fs::remove_dir_all(base_path(name));
    common::configure()
        .with_envs([("APP_BASE_PATH", base_path(name).to_string_lossy().into_owned())])
        .create()
}

fn with_shadcn() -> Application {
    in_folder("mcp-ui")
}

fn without_switches() -> Application {
    in_folder("mcp-ui-without-switches")
}

fn shadcn_components(js: &Path, names: &[&str]) -> std::io::Result<()> {
    fs::create_dir_all(js.join("components/ui"))?;
    for name in names {
        fs::write(js.join(format!("components/ui/{name}.tsx")), "export {};")?;
    }

    Ok(())
}

#[laravel::test(app = with_shadcn)]
async fn the_command_writes_the_pages_and_replaces_an_older_copy(app: Application) -> laravel::Result<()> {
    let js = base_path("mcp-ui").join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let left_over = js.join("vendor/mcp-access/old/Removed.tsx");
    fs::create_dir_all(left_over.parent().expect("a folder"))?;
    fs::write(
        &left_over,
        "// Generated by laravel-rust-mcp-access 0.0.1. Don't edit this file.\n",
    )?;
    fs::write(js.join("app.tsx"), "// the application's own")?;

    app.command("mcp-access:ui").await.assert_successful();

    assert!(!left_over.exists());
    assert!(!js.join("vendor/mcp-access/old").exists());
    assert_eq!(fs::read_to_string(js.join("app.tsx"))?, "// the application's own");
    let index = fs::read_to_string(js.join("pages/vendor/mcp-access/Settings.tsx"))?;
    assert!(index.starts_with("// Generated by laravel-rust-mcp-access "), "{index}");
    assert_ui_current(&js);

    fs::write(js.join("vendor/mcp-access/i18n.ts"), "// changed by hand")?;
    let outdated = std::panic::catch_unwind(|| assert_ui_current(&js)).expect_err("a changed file");
    let message = outdated.downcast_ref::<String>().expect("a message");
    assert!(message.contains("vendor/mcp-access/i18n.ts"), "{message}");
    assert!(message.ends_with("Run `laravel mcp-access:ui`."), "{message}");

    Ok(())
}

#[laravel::test(app = without_switches)]
async fn the_command_names_the_missing_shadcn_components_and_writes_nothing(app: Application) -> laravel::Result<()> {
    let js = base_path("mcp-ui-without-switches").join("resources/js");
    shadcn_components(
        &js,
        &["badge", "button", "checkbox", "dialog", "field", "input", "label"],
    )?;

    app.command("mcp-access:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("radio-group, switch")
        .assert_error_output_contains("`npx shadcn@latest add radio-group switch`");

    assert!(!js.join("pages/vendor/mcp-access").exists());

    Ok(())
}

fn with_own_files() -> Application {
    in_folder("mcp-ui-own-files")
}

#[laravel::test(app = with_own_files)]
async fn the_command_replaces_no_file_of_the_applications_own(app: Application) -> laravel::Result<()> {
    let js = base_path("mcp-ui-own-files").join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let own_page = js.join("pages/vendor/mcp-access/Settings.tsx");
    fs::create_dir_all(own_page.parent().expect("a folder"))?;
    fs::write(&own_page, "// my own settings page")?;
    let own_note = js.join("vendor/mcp-access/notes.md");
    fs::create_dir_all(own_note.parent().expect("a folder"))?;
    fs::write(&own_note, "mine")?;

    app.command("mcp-access:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("pages/vendor/mcp-access/Settings.tsx")
        .assert_error_output_contains("doesn't start with the line that says the command wrote it")
        .assert_error_output_contains("Move or delete it, then run `laravel mcp-access:ui` again.");

    assert_eq!(fs::read_to_string(&own_page)?, "// my own settings page");
    assert!(!js.join("vendor/mcp-access/i18n.ts").exists());

    fs::remove_file(&own_page)?;
    app.command("mcp-access:ui").await.assert_successful();
    assert_eq!(fs::read_to_string(&own_note)?, "mine");

    Ok(())
}

fn with_links() -> Application {
    in_folder("mcp-ui-links")
}

#[cfg(unix)]
#[laravel::test(app = with_links)]
async fn the_command_writes_through_no_symbolic_link(app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::symlink;

    let base = base_path("mcp-ui-links");
    let js = base.join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let elsewhere = base.join("elsewhere");
    fs::create_dir_all(&elsewhere)?;
    fs::create_dir_all(js.join("vendor"))?;
    symlink(&elsewhere, js.join("vendor/mcp-access"))?;

    app.command("mcp-access:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("vendor/mcp-access (a symbolic link");

    assert_eq!(fs::read_dir(&elsewhere)?.count(), 0);
    assert!(!js.join("pages/vendor/mcp-access").exists());

    fs::remove_file(js.join("vendor/mcp-access"))?;
    let index = js.join("pages/vendor/mcp-access/Settings.tsx");
    fs::create_dir_all(index.parent().expect("a folder"))?;
    let target = elsewhere.join("target.tsx");
    fs::write(&target, "// elsewhere")?;
    symlink(&target, js.join("pages/vendor/mcp-access/Settings.tsx.mcp-access-tmp"))?;

    app.command("mcp-access:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("Settings.tsx.mcp-access-tmp (a symbolic link");

    assert_eq!(fs::read_to_string(&target)?, "// elsewhere");
    assert!(!index.exists());

    Ok(())
}
