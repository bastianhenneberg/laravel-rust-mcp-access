# Laravel Rust MCP Access

MCP für Anwendungen mit [Laravel for Rust](https://laravel.com/rust/docs): Clients wie Claude Code melden sich mit einem API-Token aus [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens) an und handeln als dessen Inhaber. Ein Token tut nie mehr als sein Inhaber, erreicht nur die Bereiche, die sein Inhaber gewählt hat, und jeder Aufruf, der etwas ändert, steht im Protokoll.

Das ist ein Community-Paket. Laravel stellt es nicht her, pflegt es nicht und empfiehlt es nicht. English: [README.md](https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/README.md).

**Frühe Version.** Dieses Paket ist jung, seine API kann sich bis 1.0 noch ändern. Die Versionen folgen semver: Eine Änderung, die bestehenden Code bricht, kommt mit einer neuen Minor-Version (0.x) und einem Eintrag in CHANGELOG.md. Es ist bereits in einer echten Anwendung im Einsatz. Sicherheitslücken bitte vertraulich melden, wie in [SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/SECURITY.md) beschrieben.

```rust,no_run
use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
use laravel_rust_mcp_access::McpAccessServiceProvider;

# fn example() { laravel::Application::configure().with_providers(|providers| {
providers.add(ApiTokensServiceProvider::new::<User>().abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())));
providers.add(McpAccessServiceProvider::<User>::new(tools()));
# }).with_routing(|routing, _| {
routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
# }); }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

- **Ein Token ist sein Inhaber.** Es erreicht nur die Bereiche, die sein Inhaber gewählt hat und noch erreichen und vergeben darf, und dort nur, was der Inhaber selbst darf. Das entscheidet deine Anwendung mit ihren eigenen Rechten.
- **API-Tokens.** Ausgestellt, gespeichert, geprüft und begrenzt von `laravel-rust-api-tokens`: gehasht, mit Prüfsumme, Ablauf und Grenzen gegen Raten. Jeder Bereich ist eine ihrer Fähigkeiten, Ändern eine weitere, `mcp:write`.
- **Werkzeuge sind deine Seiten.** Jedes Werkzeug tut, was eine Seite deiner Anwendung tut, mit demselben Code und derselben Policy; das Schema seiner Argumente kommt aus ihrem Typ, und was nicht passt, wird Feld für Feld benannt.
- **Alles, was sich ändert, steht im Protokoll,** in derselben Transaktion, ohne Passwörter, Schlüssel und andere Geheimnisse.
- **Schalter für die Installation.** MCP als Ganzes und jeder Bereich an, nur lesen oder aus, auf der Einstellungsseite des Pakets, als JSON oder in der Konsole.
- **Alle Tokens im Blick.** Seiten mit jedem Token und dem Protokoll, vom Server gefiltert, sortiert und geblättert. Jeder sieht nur die Inhaber, die deine Anwendung ihn sehen lässt. Die Token-Seite listet jedes API-Token der Anwendung, nicht nur die für MCP ausgestellten, denn `laravel-rust-api-tokens` speichert alle gleich: Wer MCP betreut, sieht und widerruft auch die anderen.

## Voraussetzungen

- Rust 1.99 oder neuer
- `laravel-rust` 0.3 mit einem Datenbanktreiber und die Tabelle `features` (`laravel::feature::table!()`), in der die Schalter liegen
- `laravel-rust-api-tokens` 0.6, eingerichtet wie in seiner README, für denselben Inhaber-Typ
- Mit `ui`: `laravel-rust-wayfinder` 0.3.2 oder neuer in der Anwendung, mit seinem `WayfinderServiceProvider`, für die Typen der Seiten
- `schemars` 1, um das Schema der Argumente deiner Werkzeuge abzuleiten
- Eine Tabelle `users`, oder was sonst deine Tokens hält. Getestet sind PostgreSQL, MySQL 8.4, MariaDB 11.8 und SQLite.

| Feature | Standard | Was es tut |
| --- | --- | --- |
| `ui` | nein | Die Seiten für Tokens, Protokoll und Einstellungen, mit Inertia gerendert, ihre Props in Rust typisiert für `wayfinder:generate`, und `laravel mcp-access:ui`. Ohne es antworten dieselben Routen mit JSON. Bringt `typescript` mit. |
| `typescript` | nein | `ts_rs::TS` für die Typen, die Seiten zeigen, etwa `ListedToken`, damit auch eine eigene Seite getypt ist, die sie weiterreicht (siehe [TypeScript](#typescript)). |

## 1. Installieren

```sh
cargo add laravel-rust-mcp-access                # Endpunkt, Tokens, Protokoll und JSON-Routen
cargo add laravel-rust-mcp-access --features ui  # mit den Seiten
```

Mit `ui` danach `laravel mcp-access:ui` ausführen: Der Befehl schreibt die Seiten nach `resources/js` (siehe [Seiten](#seiten)).

Die Seiten bauen auf den [shadcn/ui](https://ui.shadcn.com)-Komponenten deiner Anwendung auf: `badge`, `button`, `checkbox`, `dialog`, `field`, `input`, `label`, `radio-group` und `switch`. Fehlt eine, schreibt der Befehl nichts und nennt die, die du hinzufügen musst:

```sh
npx shadcn@latest add badge button checkbox dialog field input label radio-group switch
```

## 2. Provider registrieren

Deklariere die Bereiche, auf die ein Token beschränkt werden kann, als Enum, in der Reihenfolge deiner Seiten. Jeder Bereich ist eine Fähigkeit der API-Tokens, ein vertippter Name hält also den Build an:

```rust,no_run
# use laravel::Application;
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider};
use laravel_rust_mcp_access::{McpAccessServiceProvider, McpArea};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Notes,
    Admin,
}

impl McpArea for Area {
    const ALL: &'static [Self] = &[Area::Notes, Area::Admin];

    fn ability(self) -> Ability {
        // Für ein neues Token angekreuzt, außer er ist freiwillig, wie die Verwaltung...
        const NOTES: Ability = Ability::new("notes", "Notes").preselected();
        const ADMIN: Ability = Ability::new("admin", "Administration");

        match self {
            Area::Notes => NOTES,
            Area::Admin => ADMIN,
        }
    }
}

# fn example() {
Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .prefix("cm")
                .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())),
        );
        providers.add(McpAccessServiceProvider::<User>::new(tools()));
    })
# ; }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

`abilities::<Area>()` gibt den API-Tokens jeden Bereich und `WRITE` (`mcp:write`), das ein Token ändern lässt; die eigenen Fähigkeiten deiner Anwendung kommen daneben. Die Beschriftungen dürfen Schlüssel deiner Übersetzungen sein. `secret_fields(["iban"])` hält weitere Felder aus dem Protokoll. Wie viele Tokens ein Inhaber haben darf, wie lange sie gelten und wie oft eine Adresse raten darf, sind Einstellungen der API-Tokens. Mit zwei Bereichen oder zwei Werkzeugen gleichen Namens startet die Anwendung nicht.

## 3. Migrieren

```sh
laravel migrate
```

Das legt `mcp_actions` und `mcp_token_clients` an, das den Client festhält, der ein Token zuletzt genutzt hat; die Tokens liegen in `api_tokens` der API-Tokens. Wer von 0.1 kommt, liest zuerst [Von 0.1 aktualisieren](#von-01-aktualisieren).

## 4. Benutzer anbinden

Implementiere `HasApiTokens` für den, der Tokens hält, meist dein Benutzermodell, wie die README der API-Tokens zeigt, und `McpHolder` darauf:

```rust,no_run
use laravel_rust_api_tokens::{Ability, HasApiTokens};
use laravel_rust_mcp_access::{McpHolder, Reach, WRITE};

impl HasApiTokens for User {
#     type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) }
    // find_token_holder, token_holder_id, may_use_tokens... wie für jedes API-Token, und ob der Benutzer einem Token eine
    // Fähigkeit geben darf: das Ändern, wenn er kein Gast ist, einen Bereich, wenn er ihn erreicht.
    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        if ability.name() == WRITE.name() {
            return Ok(!self.is_guest);
        }

        laravel_rust_mcp_access::may_grant(self, ability).await
    }
}

impl McpHolder for User {
    type Area = Area;

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    // Bei jeder Anfrage geprüft: Was den Benutzer aus dem Browser aussperrt, sperrt auch seine Tokens aus.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    // Jeder Bereich beim Namen, damit einer, der später dazukommt, zu bleibt, bis du entscheidest, wer ihn erreicht.
    fn may_reach(&self, area: Area, _reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(match area {
            Area::Notes => true,
            Area::Admin => self.is_admin,
        }))
    }
}
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# fn main() {}
```

Ein Token erreicht einen Bereich, solange es dessen Fähigkeit hat und sein Inhaber den Bereich noch erreichen und die Fähigkeit noch vergeben darf, beides gefragt bei jeder Anfrage: Nimmst du ein Recht weg, nimmst du es auch den Tokens des Benutzers, sofort. `may_reach` hat keine Vorgabe: `may_grant` vergibt alles, solange du nichts anderes sagst, und eine Anwendung, die es vergäße, öffnete jeden Bereich für jeden. Ebenso `mcp:write`: Ein Inhaber, dessen `may_grant` es ablehnt, stellt nur lesende Tokens aus, und seine Tokens hören auf zu schreiben. `laravel_rust_mcp_access::may_grant` beantwortet die Bereiche mit `may_reach`, so bietet alles, was Fähigkeiten aus `grantable` anbietet, etwa die Zustimmungsseite eines Autorisierungsservers, nur die Bereiche an, die der Inhaber erreicht.

`Reach` sagt `may_reach`, wie gefragt wird: `Reach::Granting`, um den Bereich zu vergeben, im Token-Formular, auf einer Zustimmungsseite und auf den Seiten, die die Bereiche aufzählen, und `Reach::Through(token)` für eine Anfrage, die mit diesem Token kam. Eine Anwendung, die manche Tokens auf weniger hält als ihren Inhaber, antwortet nach dem Token, etwa so, dass ein Token aus der Zeit, bevor sein Inhaber Administrator wurde, der Verwaltung fernbleibt:

```rust,no_run
# use laravel_rust_mcp_access::Reach;
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) }
fn may_reach(&self, area: Area, reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
    let since_admin = match reach {
        Reach::Granting => true,
        Reach::Through(token) => self.admin_since.is_some_and(|since| token.created_at >= since),
    };
    std::future::ready(Ok(match area {
        Area::Notes => true,
        Area::Admin => self.is_admin && since_admin,
    }))
}
# }
# fn main() {}
```

Jedes API-Token der Anwendung zählt, wofür es auch ausgestellt wurde: Eines mit der Fähigkeit eines Bereichs oder mit `*` erreicht den Bereich, soweit sein Inhaber darf, und eines ohne erreicht nichts. Eine Fähigkeit erkennt man allein an ihrem Namen; vergibt die Anwendung später eine eigene Fähigkeit unter dem Namen eines gestrichenen Bereichs, lebt sie in den Tokens wieder auf, die ihn noch tragen.

`speaking`, `translate` und `translate_errors` sind freiwillig: Sie führen eine Anfrage in der Sprache des Benutzers aus und übersetzen, was das Paket einem Client sagt (`Notice`, mit Schlüsseln wie `mcp-access.not_found`, darunter `mcp-access.needs_write`, die Bitte, sich mit Schreibrecht neu anzumelden), und die Meldungen der Validierung. `Notice::ALL` führt eine von jeder auf, für einen Test von dir, dass jede übersetzt ist. `mcp-access.try_again_in`, die Wartezeit, ist eine Plural-Meldung: Übersetze eine Notice mit `count()` danach, etwa mit `trans_choice(notice.key(), count, ())` aus `laravel-rust-localization` 0.4 oder 0.5, das `:count` einsetzt (`{"one": "… in :count Sekunde.", "other": "… in :count Sekunden."}`).

Protokolleinträge halten Art und Schlüssel des Inhabers statt eines Fremdschlüssels, damit das Protokoll lesbar bleibt, wenn ein Konto weg ist. Widerrufe die Tokens eines Kontos mit ihm, wie die README der API-Tokens sagt.

Benutzer müssen nicht die einzigen Inhaber sein. Eine andere Art, etwa ein Dienstkonto, das nur über Tokens arbeitet, implementiert beide Traits ebenfalls, mit eigenem `holder_kind`. Ein Enum über beide Arten, das sie implementiert, indem es fragt, welche es ist, ist dann das, womit Endpunkt und Werkzeuge arbeiten (`routes::<Actor>`, `Tool<Actor>`).

## 5. Was nur deine Anwendung weiß

Deine Werkzeuge, wer sich um MCP kümmern darf, und wessen Tokens er sieht. Hänge den Endpunkt zu den API-Routen, die keine Sitzung halten und kein CSRF-Token prüfen, und die Token-Seiten und die Einstellungen unter die Präfixe deiner Wahl. Sie bringen ihre Prüfung mit: `Authenticate`, und `404` für alle, die deine `McpAdministration` abweist:

```rust,no_run
# fn example() { laravel::Application::configure()
.with_routing(|routing, _| {
    routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
    routing.web(|route| {
        route.prefix("/admin").group(laravel_rust_mcp_access::admin_routes);
        route.prefix("/super-admin").group(laravel_rust_mcp_access::settings_routes);
    });
})
# ; }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

Wer die Token-Seiten (`may_oversee`) und die Einstellungen (`may_switch`) öffnen darf, wessen Tokens und Protokolleinträge jemand dort sieht und wessen Tokens er widerrufen darf, beantwortet deine Anwendung über `McpAdministration` (siehe [Tokens verwalten](#tokens-verwalten)). Eine Anwendung, deren einzige Inhaber ihre Benutzer sind und in der jeder nur seine eigenen Tokens verwaltet, gibt `OwnTokens` an:

```rust,no_run
# use laravel_rust_mcp_access::{McpAccessServiceProvider, OwnTokens};
# fn example() { let _ =
McpAccessServiceProvider::<User>::new(tools()).administered_by(OwnTokens::<User>::new())
# ; }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

Ohne eines von beiden antworten die Token-Seiten und die Einstellungen allen mit `404`.

## 6. Einschalten

Der Endpunkt antwortet, solange das Feature-Flag `mcp-access` an ist, und das ist es von Anfang an. Schaltest du es aus, ist MCP weg: Endpunkt und Token-Seiten antworten mit `404`, als gäbe es den Pfad nicht, `menu()` liefert nur die Einstellungen, die zum Wiedereinschalten bleiben, und das Protokoll zeichnet nichts auf. Was gespeichert ist, bleibt: Tokens, Protokoll und Bereiche sind alle wieder da, sobald es wieder an ist:

```rust,no_run
# async fn example() -> laravel::Result<()> {
laravel::feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
# Ok(()) }
# fn main() {}
```

`laravel mcp-access:disable` und `laravel mcp-access:enable` tun dasselbe, ebenso die Einstellungsseite, die einzige Seite des Pakets, die bei ausgeschaltetem MCP bleibt, damit sie es wieder einschalten kann. Ein Token widerrufst du bei ausgeschaltetem MCP auf der Seite der API-Tokens.

Neben dem Schalter halten die Einstellungen jeden Bereich an, nur lesend oder aus (`McpSettings`, gespeichert unter `mcp-access_areas`). Aus- und wieder Einschalten lässt sie, wie sie waren. Die Einstellungsseite zeigt die Bereiche, die die Anwendung deklariert; ihr Speichern behält den gespeicherten Zustand eines Bereichs, den sie nicht deklariert, etwa eines Moduls, das ein Bau der Anwendung weglässt, sodass ein späterer Bau mit diesem Bereich ihn vorfindet, wie er war. Ein Zustand, den diese Version nicht lesen kann, etwa von einer neueren Version oder von Hand geschrieben, schaltet seinen Bereich aus, und Zustände, die nicht als Zuordnung, als ausgeschaltetes Flag, nicht als JSON oder gar nicht mehr gespeichert sind, schalten jeden Bereich aus, mit einer Warnung im Log, bis die Einstellungen gespeichert werden. Ihr Speichern behält dann nur die Bereiche, die die Seite zeigt: Die Zustände der Bereiche, die der Bau nicht deklariert, sind ebenso unlesbar, also findet ein späterer Bau diese Bereiche an, wie schon in 0.6.0. Zustände, die nicht als JSON oder gar nicht mehr gespeichert sind, ersetzt das erste Lesen durch `"unreadable"`, das jeden Bereich aus hält; die anderen bleiben, wie sie sind. Nur wo nie Zustände gespeichert wurden, ist jeder Bereich an. `mcp-access_areas_stored` hält fest, dass welche gespeichert wurden, gesetzt beim ersten Lesen über `McpSettings` (Einstellungsseite, Ausgeben eines Tokens, jede MCP-Anfrage), auch für Zustände einer früheren Version. Bis dahin gelten Zustände, die kaputtgehen oder gelöscht werden, als nie gespeichert, und jeder Bereich ist an: Eine Anwendung, die nur `feature::all()` liest, etwa für ihre geteilten Features, speichert die Zustände ohne diesen Vermerk.

`laravel_rust_mcp_access::menu().await?` liefert die Seiten des Pakets, die du eingehängt hast, für dein Menü, mit Textschlüssel, Link und Flag, und nur die Einstellungen, solange MCP aus ist. Zeige die Token-Seiten dem, den `may_oversee` einlässt, und die Einstellungen dem, den `may_switch` einlässt.

## Seiten

Mit dem Feature `ui` kommen die Seiten mit der Crate. Führe `laravel mcp-access:ui` nach der Installation und nach jedem Update aus: Der Befehl schreibt sie nach `resources/js/pages/vendor/mcp-access` und `resources/js/vendor/mcp-access`, ersetzt, was eine frühere Version dort geschrieben hat, und Vite baut sie mit deinen eigenen Seiten. Checke die Dateien ein.

Der Befehl ersetzt und entfernt nur Dateien, die mit seiner Zeile `// Generated by laravel-rust-mcp-access …` beginnen. Eine eigene Datei, wo eine Seite hingehört, oder ein symbolischer Link auf dem Weg dorthin hält ihn an, bevor er etwas schreibt, mit einer Meldung, die den Pfad nennt; eine eigene Datei in diesen Ordnern bleibt, wo sie ist.

Damit kein Update unbemerkt bleibt, schreib einen Test:

```rust,no_run
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_mcp_access::assert_ui_current("resources/js");
}
# fn main() {}
```

Solange die Kopie nicht zur Crate passt, scheitert er mit einer Meldung, die die Dateien nennt und mit ``Run `laravel mcp-access:ui`.`` endet.

Die Seiten lesen ihre Props aus `@/wayfinder/pages`, das `laravel wayfinder:generate` aus den Rust-Typen des Pakets schreibt; ihre Namen beginnen mit `Mcp`. Führe es nach `laravel mcp-access:ui` aus, und nach jedem Update.

Die Seiten importieren die Komponenten von shadcn/ui aus `@/components/ui`, wo shadcn sie in jeder Anwendung ablegt, und bringen Seitenkopf, Formularabschnitte und Dialoge selbst mit. Ihre Listen zeichnet die Tabelle deiner Anwendung, damit sie aussehen wie alle deine Listen: Rendere die Seiten und Komponenten des Pakets in `McpAccessUi` und gib ihm deine Tabelle.

```tsx
import { McpAccessUi } from '@/vendor/mcp-access/ui';

<McpAccessUi DataTable={DataTable}>{page}</McpAccessUi>
```

`DataTable` bekommt `McpTableProps` aus derselben Datei: Spalten, Zeilen, eine Beschriftung, den Text für keine Zeilen, und mit `query` und `pages` sortiert, filtert und blättert der Server die Liste. Ihre `filters` kommen als Daten, `McpTableFilter`, eine Auswahl unter Optionen oder ein Tag, damit deine Tabelle sie mit ihren eigenen Filtern zeichnet. Außerdem brauchen die Seiten `react` 19 und `@inertiajs/react` 3.

Nach einer Änderung flasht das Paket einen Toast, `flash.toast`, dessen `message` ein Schlüssel seiner Texte ist, etwa `mcp-access.tokens.revoked`. Ein Toast erscheint auf der Seite, zu der die Änderung führt, deshalb liegen nur die Texte der Toasts in `@/vendor/mcp-access/toasts` (`toasts`, nach Sprache), klein genug, um mit jeder Seite zu laden; die übrigen Texte kommen mit den Seiten. Schlag den Schlüssel eines Toasts dort nach, wenn deine Übersetzungen keinen haben.

Neben den Seiten für Tokens, Protokoll und Einstellungen hat `vendor/mcp-access/components/McpTokens` den `McpTokensSection`, die eigenen Tokens eines Benutzers mit einem Dialog für ein neues und dem neuen, einmal gezeigt, und `McpTokenList` für die Liste eines Administrators. `vendor/mcp-access/components/McpActions` hat `McpActionLog`, das Protokoll dessen, was Tokens getan haben, und `McpActionsSection`, die letzten eigenen Einträge eines Benutzers. Das Paket bringt seine Texte auf Deutsch und Englisch mit (`vendor/mcp-access/i18n`); jeden Text kannst du unter demselben Schlüssel in den Übersetzungen überschreiben, die deine Seiten teilen.

## Der Endpunkt

`POST /mcp` spricht Streamable HTTP ohne Sitzungen und antwortet immer mit JSON. Er bietet `tools/list` und `tools/call` in Protokollversion 2026-07-28 und, für ältere Clients, in 2025-11-25 und 2025-06-18. Jede Anfrage wird nach den Regeln ihrer Version geprüft:

- 2026-07-28 (`server/discover`): Jede Anfrage nennt im `_meta` ihre Version und die Fähigkeiten des Clients, und ihre Header `MCP-Protocol-Version`, `Mcp-Method` und, bei `tools/call`, `Mcp-Name` (im Klartext oder als `=?base64?…?=`) sagen dasselbe wie der Body, jeder einmal. Sonst bekommt sie `400`: `-32020` für einen Header, `-32602` für `_meta`. Jedes Ergebnis nennt im `_meta` den Server, als `APP_NAME` deiner Anwendung, und `tools/list` darf nur der Client dieses Tokens behalten und nicht über den Augenblick hinaus (`ttlMs: 0`, `cacheScope: "private"`), weil Bereiche und Schalter entscheiden, was darin steht.
- 2025-11-25 und 2025-06-18 beginnen mit `initialize`; jede Anfrage danach nennt ihre Version in `MCP-Protocol-Version`.
- Eine Version, die der Server nicht spricht, bekommt `400` mit `-32022`, den Versionen, die er spricht, und der verlangten. Ein Body, der kein JSON ist, bekommt `400` mit `-32700`.

- Das Token prüfen die API-Tokens, mit ihren Grenzen: höchstens 30 falsche Tokens je Minute und Adresse und 100 gleichzeitig nachgeschlagene, ein Token in der URL oder mehr als ein `Authorization`-Header abgelehnt. Ein fehlendes Token bekommt `401` mit `WWW-Authenticate: Bearer`; ein falsches oder abgelaufenes, oder eines, dessen Inhaber MCP nicht mehr nutzen darf, `401` mit `Bearer error="invalid_token"`, gleich aus jedem Grund.
- Eine Anfrage über einer Grenze bekommt `429` mit `Retry-After` und als Body einen JSON-RPC-Fehler für die `id` der Anfrage mit Code `-32000`, einer Meldung wie „Too many attempts. Try again in 2 seconds.“ und den Sekunden als `data.retryAfter`, damit auch Clients, die nur den Body lesen, wissen, wie lange sie warten sollen. MCP lässt den Body eines HTTP-Fehlers offen.
- Die Tokens eines Inhabers stellen zusammen bis zu 50 Anfragen je Minute, notfalls die ganze Minute auf einmal; darüber bekommen sie `429` mit `Retry-After`, den Sekunden, bis es weitergehen darf. Bodies sind auf 256 KB begrenzt, und die Anfrage eines Browsers von einem anderen Ursprung bekommt `403`.
- Ein abgewiesener Host oder Ursprung bekommt `403` mit einem JSON-RPC-Fehler für die `id` der Anfrage: `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"The MCP endpoint doesn't answer for this host."}}`, oder `origin`. In beiden ist die `id` `null`, wenn der Body nicht lesbar ist oder seine `id` weder Text noch eine ganze Zahl im Bereich einer vorzeichenbehafteten 64-Bit-Zahl (`i64`) ist; die `401`, die nach einem Token fragt, und die `404` eines abgeschalteten Endpunkts sind keine JSON-RPC-Antworten.
- Eine Anfrage, deren `Host` weder den Host in `APP_URL` noch `localhost`, `127.0.0.1` oder `::1` nennt, bekommt `403`, in jeder Umgebung und bevor sich jemand anmeldet: Eine Seite auf einer anderen Website, die ihren Namen auf den Server zeigen lässt (DNS-Rebinding), wird abgewiesen. Weitere Hosts nennst du mit `.trust_hosts(["mcp.example.com", "*.example.org"])`, wie beim `trust_hosts` des Frameworks: ein Name, `*.` und ein Name für seine Subdomains, oder `*` für jeden Host; ein Port fällt weg, und einen Namen außerhalb von ASCII schreibst du in Punycode (`xn--…`), wie Clients ihn senden. Hinter einem Proxy, dem das Framework vertraut (`trust_proxies`), zählt der Host, den er weiterreicht; jedem Absender vertraust du mit `trust_proxies(["*"])` nur, wenn die Anwendung ausschließlich über den Proxy erreichbar ist, denn sonst kann jeder einen Host weiterreichen. Eine abgewiesene Anfrage steht mit ihrem Host, oder als unlesbar, als Warnung im Log.
- Ein Werkzeug, das das Token nicht nutzen darf, antwortet genau wie eines, das es nicht gibt.

### Anmelden über OAuth

Ein Agent kann sich im Browser anmelden statt mit einem kopierten Token, wie es die MCP-Autorisierung verlangt, über einen Autorisierungsserver wie [laravel-rust-oauth](https://github.com/bastianhenneberg/laravel-rust-oauth). Nenne ihn und hänge `routes` ohne Präfix unter die API-Routen:

```rust,no_run
# use laravel_rust_mcp_access::McpAccessServiceProvider;
# fn example() { laravel::Application::configure().with_providers(|providers| {
providers.add(McpAccessServiceProvider::<User>::new(tools()).authorized_by("https://example.com"));
# }).with_routing(|routing, _| {
routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
# }); }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

Der Endpunkt veröffentlicht dann seine Beschreibung unter `/.well-known/oauth-protected-resource/mcp` (RFC 9728), mit dem Server und den Scopes, um die ein Client zuerst bittet, und eine Anfrage ohne gültiges Token bekommt `WWW-Authenticate: Bearer resource_metadata="…", scope="…"`. Die Beschreibung nennt die Fähigkeiten der mit `.preselected()` markierten Bereiche und `mcp:write`; die Challenge nur diese Bereiche, zum Lesen, denn MCP verlangt das Wenigste, das ein Client braucht. Ein Bereich, den eine Person bewusst ankreuzt, etwa einer für die Verwaltung, wird nicht genannt, und ein Client bekommt ihn nur, wenn er darum bittet und sein Inhaber ihn geben darf. Ist kein Bereich mit `.preselected()` markiert, nennt die Beschreibung nur `mcp:write` und die Challenge keinen Scope, und das Token eines Clients erreicht keinen Bereich, bis sein Inhaber einen ankreuzt.

Ums Schreiben bittet ein Client, wenn er es braucht (MCP-Autorisierung, Step-up). Sein an den Endpunkt gebundenes Token ohne `mcp:write` listet auch die schreibenden Werkzeuge eines ganz eingeschalteten Bereichs, wenn sein Inhaber `mcp:write` vergeben darf; ruft er eines auf, bekommt er `403` und `WWW-Authenticate: Bearer error="insufficient_scope", scope="<die Fähigkeiten des Tokens> mcp:write", resource_metadata="…", error_description="…"` (RFC 6750 §3.1), dazu einen JSON-RPC-Fehler für die `id` der Anfrage, der dasselbe in der Sprache des Inhabers sagt (`Notice::NeedsWrite`). Das Werkzeug läuft nicht, und nichts wird protokolliert; der Client meldet sich neu an, sein Inhaber stimmt dem Schreiben zu, und er ruft das Werkzeug noch einmal. Claude Code tut das von selbst; Codex beendet den Aufruf mit „Insufficient scope“ und bekommt das Schreiben mit `codex mcp login <name> --scopes …` oder von Anfang an, denn es bittet um die Scopes der Beschreibung. Ein Token von einer Seite behält, was es bekommen hat: Eines, das nur liest, sieht die schreibenden Werkzeuge nicht. Die Tokens des Servers sind an die Adresse des Endpunkts unter `APP_URL` gebunden, `resource(issuer)` von `APP_URL`, egal welchen Host eine Anfrage nennt, und gelten nirgends sonst; die Tokens, die Personen selbst ausstellen, gelten weiter. Ohne `authorized_by` gibt es nichts davon.

Ist die Anwendung ihr eigener Autorisierungsserver, etwa mit laravel-rust-oauth ab 0.7 in derselben Anwendung, nenne ihn mit `.authorized_here()` statt `authorized_by` und gib diesem Server `laravel_rust_mcp_access::resource` und dieselben vertrauten Hosts: `OAuthServiceProvider::new::<User>(laravel_rust_mcp_access::resource).trust_hosts(["*.tenants.example"])` neben `.authorized_here().trust_hosts(["*.tenants.example"])`. Eine Anfrage an einen Host, dem die Anwendung vertraut, etwa den eines Mandanten, findet den Endpunkt dann als Ressource dieses Hosts: Seine Beschreibung, seine Aufforderung und die Tokens, die er annimmt, nennen diesen Host, so geschrieben, wie der Autorisierungsserver seinen Issuer schreibt (Schema von `APP_URL`, klein, ohne Punkt am Ende, ein Port nur, wenn er nicht der des Schemas ist), und ein an einen Host gebundenes Token gilt unter keinem anderen. Jeder andere Host, auch die Loopback-Hosts, findet den von `APP_URL`. Unter einem Host, dem nur einer der beiden vertraut, findet ein Client kein Token, das gilt. Unter `*` ist jeder Host, den eine Anfrage nennt, auch ein Loopback-Host, ein Issuer und der Endpunkt dort eine Ressource für sich.

> [!WARNING]
> Nenne `*` nur, wenn vor dem Server schon etwas jeden anderen Host abgewiesen hat, wie [laravel-rust-multi-tenant](https://crates.io/crates/laravel-rust-multi-tenant) einen Host, den kein Mandant hat. Sonst lässt jeder, der einen anderen `Host` schickt, den Server sich als diesen Host beschreiben, ein Angriff über den `Host`-Header.

## Werkzeuge

Ein Werkzeug implementiert `Tool<User>`: seinen Namen (`bereich_aktion`), seinen Bereich, seinen `Effect`, eine Beschreibung in der Sprache des Benutzers, das JSON Schema seiner Argumente und `call`. Leite das Schema aus dem Typ der Argumente ab, dann kann es keine anderen Felder nennen, als das Werkzeug liest:

```rust,no_run
# use serde_json::Value;
#[laravel::input]
#[derive(schemars::JsonSchema)]
struct NewNote {
    #[validate(required, max_length(200))]
    body: String,
}

# struct AddNote;
# impl AddNote {
fn input_schema(&self) -> serde_json::Map<String, Value> {
    laravel_rust_mcp_access::schema::<NewNote>()
}
# }
# fn main() {}
```

Prüfe dieselbe Policy wie der Handler der Seite, bevor du die Argumente liest, und lies sie dann mit `arguments::<T>()`, das die Regeln von `T` anwendet wie ein Formular (Regeln, die eine Anfrage brauchen, etwa `current_password`, laufen nicht): Ein fehlendes Feld bekommt die Meldung seiner Regel, etwa „The enabled field is required.“, und ein Wert, den seine Regeln durchlassen, sein Typ aber nicht nehmen kann, bekommt `ARGUMENTS_UNREADABLE` unter diesem Feld. Argumente, die kein Objekt sind, auch `null`, weist das Protokoll mit `-32602` ab, bevor ein Werkzeug gesucht wird, sodass sie nichts darüber verraten, welche Werkzeuge es gibt; ohne Argumente lass `arguments` weg. Fehler werden zur Antwort an den Client: `404` als „nicht gefunden“, `403` als fehlendes Recht, mit dem Grund der Abweisung, wenn sie einen nennt, etwa `abort_with(403, "Only the author may change this.")` oder `Access::deny(…)`, so wie das Framework ihn einem Client zeigt (ohne den unterwegs angehängten Kontext), und sonst mit den Worten des Pakets, `429` aus `laravel::rate_limit` als die Wartezeit, im Text und als `structuredContent.retryAfter`, `InvalidInput` als Meldungen je Feld, alles andere als interner Fehler, der gemeldet und nicht gezeigt wird.

Ein lesendes Werkzeug antwortet höchstens 1 MiB, als JSON. Eine größere Antwort bleibt beim Server, der eine Warnung mit dem Namen des Werkzeugs schreibt, und der Client bekommt an ihrer Stelle `mcp-access.too_large`, das um weniger bittet, etwa mit einem Filter oder einer kleineren Seite: Ein Modell würde sonst seinen Kontext damit füllen. Gib einem Werkzeug, das viel auflisten kann, eine Seite oder einen Filter. Ein schreibendes Werkzeug antwortet vollständig, weil das, was es getan hat, getan ist.

Die Wirkung sagt, was ein Aufruf tut: `Effect::Reads`, `Creates` (bei jedem Aufruf etwas Neues, etwa einen Datensatz oder eine Mail), `Updates` (setzt etwas auf das, was die Argumente sagen) oder `Deletes`. Tokens ohne `mcp:write` sehen nur lesende Werkzeuge (außer wenn ihr Client ums Schreiben bitten kann, siehe [Anmelden über OAuth](#anmelden-über-oauth)), jeder Aufruf der anderen wird protokolliert, und Clients erfahren daraus, ob ein Werkzeug nur liest, etwas überschreiben oder entfernen kann und ob ein zweiter Aufruf gefahrlos ist (`readOnlyHint`, `destructiveHint`, `idempotentHint`), damit sie den Benutzer nur fragen, wenn es darauf ankommt. Jedes Werkzeug meldet `openWorldHint: false`: Es arbeitet mit den Daten der Anwendung, nicht in einer offenen Welt wie eine Websuche.

Ein Werkzeug, das ein anderes Paket mitbringt, etwa ein Audit-Log, ist nur da, solange dieses Paket eingeschaltet ist: Sein `is_switched_on` sagt es, und solange es nein sagt, fehlt das Werkzeug in `tools/list`, und ein Aufruf antwortet wie bei einem Werkzeug, das es nicht gibt. Deine eigenen Werkzeuge sind von sich aus da.

`call` bekommt auch die Anfrage, mit der der Aufruf kam, als `McpRequest`, mit dem API-Token, mit dem sie kam (`token()`). Sein `extract::<T>()` liefert, was ein Handler als Parameter vom Typ `T` bekäme, etwa `Passwords<User>`, um einen Link zu schicken.

## Das Protokoll

Ein Werkzeug, das mehr tut als lesen, läuft in einer Transaktion zusammen mit seinem Eintrag in `mcp_actions` (`McpAction`), und ein Aufruf, der scheitert, wird nach dem Rollback protokolliert. Beendet die Datenbank diese Transaktion wegen eines Konflikts mit einem gleichzeitigen Aufruf (ein Deadlock, ein Serialisierungsfehler, eine Sperre, auf die sie vergeblich gewartet hat, eine seit dem Lesen geänderte Zeile auf MySQL und MariaDB oder eine belegte Datenbank auf SQLite), führt der Server den Aufruf nach einer kurzen Pause von vorn noch einmal aus, höchstens dreimal, und antwortet dann mit `mcp-access.conflict`, das den Client bittet, es erneut zu versuchen; das Protokoll hält diesen Aufruf als gescheitert fest. Ein schreibendes Werkzeug kann also für einen Aufruf mehrmals laufen: Was es in der Datenbank tut, rollt mit jedem Versuch zurück, aber was es anderswo tut, etwa eine Mail senden oder einen anderen Dienst aufrufen, gehört in `db::after_commit`, das einmal läuft, wenn der Aufruf fertig ist. Ein eigenes `db::transaction_with_attempts` des Werkzeugs läuft in der Transaktion des Aufrufs nur einmal: Die Versuche des Servers treten an seine Stelle. Ein Konflikt, den die Datenbank erst nach einer Wartezeit meldet, etwa eine Sperre, auf die sie bis zum Timeout gewartet hat, wird bei jedem Versuch abgewartet, und ein Limit, das das Werkzeug selbst außerhalb der Datenbank zählt, zählt jeden Versuch. Der Eintrag behält nur die Argumente, die das Schema des Werkzeugs deklariert, ohne Geheimnisse, nach Rails' `filter_parameters` und dem OWASP Logging Cheat Sheet. Ein Feld ist geheim nach der Liste, die sich die Pakete von Laravel for Rust in `laravel-rust-support` teilen (`is_secret_name`), gleich in welcher Schreibung und mit `-` und `.` als `_` gelesen: wenn sein Name `passw`, `passphrase`, `secret`, `token`, `crypt`, `credential`, `authorization`, `bearer`, `cookie`, `certificate`, `signature`, `session`, `sessid`, `api_key`, `apikey` oder `private_key` enthält; wenn eines seiner Wörter `pwd`, `otp`, `totp`, `pin`, `jwt`, `salt`, `ssn`, `cvv`, `cvc`, `sid`, `dsn` oder `mnemonic` ist; oder wenn es auf das Wort `key` oder `code` endet (`privateKey`, `recovery_codes`), aber nicht nach einem Wort wie `primary`, `sort`, `zip` oder `status`. Ebenso ein Feld aus `secret_fields(..)` der Anwendung, eines, das das Werkzeug in `secret_arguments()` beim ganzen Namen nennt, etwa `&["iban"]`, gelesen wie die gemeinsame Liste Namen liest, und eines, das sein Schema `writeOnly` nennt, was `schema::<T>()` für ein Feld tut, das `T` beim Serialisieren auslässt (`#[serde(skip_serializing)]`), in jeder Tiefe und hinter einem `$ref`. Seine Texte und Zahlen werden zu `[removed]`, auch verschachtelte, während `true`, `false` und `null` bleiben, damit ein Schalter wie `password_reset` noch zu sehen ist. Lange Texte werden gekürzt, alles über 4 KB durch seine Größe ersetzt. Das Paket hält Einträge 365 Tage und löscht ältere jeden Tag um 03:41 UTC mit `mcp-access:prune`, das es selbst einplant, auf einem Runner: Setze `.keep_log_for(90.days())` und `.prune_daily_at("02:15")` am Provider für andere Werte. `prune(before)` löscht die Einträge vor `before`; einer von genau dann bleibt.

Eine Änderung, die ein Mensch im Browser an einem Inhaber vornimmt, der nur über Tokens arbeitet, gehört ins selbe Protokoll, damit es die ganze Geschichte dieses Inhabers erzählt: `record_from_browser(&me, &holder, "service_accounts_update", arguments)` schreibt einen Eintrag, den `me` gemacht hat. Woher ein Eintrag kommt, sagt sein `origin()`: `Origin::Token` mit ID und Namen des Tokens oder `Origin::Browser` mit dem, der ihn gemacht hat; `Origin::Unrecorded` ist eine Änderung im Browser, die 0.1 ohne ihren Urheber protokolliert hat. Beides steht in eigenen Spalten, und die Tabelle lehnt einen Eintrag mit beidem oder nur einem Teil von einem ab, sodass kein Argument eines Werkzeugs sich für eines davon ausgeben kann.

## Tokens verwalten

Die Token-Seiten fragen deine Anwendung über die `McpAdministration`, die du `administered_by` gibst, bevor sie einen Filter lesen oder ein Token anfassen:

```rust,no_run
# use std::collections::HashMap;
# use laravel::prelude::*;
# use laravel_rust_api_tokens::USER;
# use laravel_rust_mcp_access::{Asking, Described, Holder, HolderIds, McpAdministration, Visible};
# struct Administration;
# const MANAGE_MCP: &str = "manage-mcp";
# impl User { async fn has_permission(&self, _: &&str) -> laravel::Result<bool> { Ok(true) } }
impl McpAdministration for Administration {
    type Admin = User;

    // Wer die Token-Seiten öffnet und wer MCP für die Installation schaltet: ohne Standard, also nichts aus Versehen offen.
    async fn may_oversee(&self, admin: &User) -> laravel::Result<bool> {
        admin.has_permission(&MANAGE_MCP).await
    }

    async fn may_switch(&self, admin: &User) -> laravel::Result<bool> {
        Ok(admin.is_super_admin)
    }

    async fn visible(&self, admin: &User) -> laravel::Result<Visible> {
        // Die aller außer den Super-Admins, in der Abfrage der Liste selbst...
        let hidden = User::query().filter(User::is_super_admin.eq(true)).select_column(User::id);
        Ok(Visible::Except(vec![HolderIds::new(USER, hidden)]))
    }

    async fn describe(
        &self,
        admin: &User,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> laravel::Result<HashMap<Holder, Described>> {
        // Die Inhaber, die es noch gibt und die `admin` sehen darf: ihr Name, wo man sie sieht, und ob
        // `admin` ihre Tokens widerrufen darf...
#         Ok(HashMap::new())
    }
}
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

- `visible` sagt, von wessen Tokens und Einträgen jemand erfahren darf: `Everyone`, alle `Except` die Inhaber, die eine Abfrage auswählt, oder `Only` einige. Listen, ihre Zahlen und ihre Filter lassen alle anderen weg.
- `Holder` ist das `Holder` der API-Tokens, hier re-exportiert: `<kind>:<id>`, in jedem Paket auf Tokens dasselbe.
- `describe` benennt die Inhaber auf einer Seite. Einen, den es weglässt, lässt auch die Seite weg, und das Widerrufen seiner Tokens oder die Frage nach ihm per ID antwortet `404`. Einen mit `may_revoke: false` zeigt sie ohne Knopf, und Widerrufen antwortet `403`. Ob widerrufen werden darf, wird nur mit `Asking::Revoking` gefragt: Das Protokoll fragt `Asking::Names` und zahlt nicht dafür.
- `may_name_without_tokens`, `kind_label`, `made_by` und `revoked` haben Vorgaben: Ein Filter behält den Namen eines Inhabers nur, solange er ein Token hat, neben dem Namen steht keine Art, das Protokoll zeigt, wer im Browser etwas geändert hat, mit seinem Namen (`made_by` wird für alle solchen Personen einer Seite auf einmal gefragt), und nach dem Widerrufen geschieht nichts weiter.

In URLs und Filtern steht ein Inhaber als `<art>:<id>`, etwa `user:5`; alles andere lässt sich nicht lesen, mit `InvalidHolder`.

## Tokens

`issue(&user, NewToken { name, access, areas, expires_in_days })` stellt ein API-Token für MCP-Clients aus und gibt es einmal im Klartext zurück. Stelle vorher fest, dass der Fragende der Benutzer ist, etwa mit seinem Passwort. `access` ist `Access::Read` oder `Access::ReadWrite`, `areas` sind die Bereiche, die es erreicht, und ohne `expires_in_days` gilt es so lange, wie die API-Tokens ein Token gelten lassen. Seine Fehler sind `AREAS_REQUIRED` und `AREA_CLOSED` unter `areas` (ein Bereich, den der Inhaber nicht erreichen oder vergeben darf, oder ein ausgeschalteter), `WRITE_CLOSED` unter `access` und die der API-Tokens, etwa für den Namen oder zu viele Tokens, sowie `ISSUING_THROTTLED` unter `name` jenseits der Grenzen von [`IssuingLimit`](https://docs.rs/laravel-rust-api-tokens/latest/laravel_rust_api_tokens/struct.IssuingLimit.html) der API-Tokens, die `issue` auch in einer Anfrage zählt. `MESSAGES` führt die Fehler des Pakets mit einem Namen auf, etwa `mcp_access_area_closed`; übersetze über diese Namen, denn der englische Text darf sich in einem Patch ändern. `offered_to(&user)` listet die Bereiche, die ein Benutzer einem neuen Token geben darf, `reaches(&user, &token, area)`, ob das `ApiToken` eines Benutzers einen Bereich erreicht, `access_of` und `is_connected` sagen etwas über ein Token, und `ListedToken` ist ein Token, wie eine Seite es zeigt, mit der URL, die es widerruft. Sein `every_area` sagt, dass es jede Fähigkeit bekommen hat (`*`) und damit jeden Bereich erreicht, den sein Inhaber erreichen darf, auch einen später hinzugekommenen. `ListedToken::all::<Area>(user.tokens().await?, |token| route!(destroy, token))` listet die Tokens eines Inhabers und liest die Clients, die sie zuletzt benutzt haben, mit einer Abfrage, egal wie viele es sind; `last_clients_of(&tokens)` gibt die Namen dieser Clients nach Token-ID für eine eigene Liste, etwa die eines Werkzeugs. `McpRequest` lässt das Geheimnis des Tokens und die Header seiner Anfrage aus seiner Debug-Ausgabe weg.

## Ereignisse

MCP an- oder abschalten oder den Zustand eines Bereichs ändern meldet
`laravel_rust_mcp_access::events::McpSettingsChanged` mit den Schaltern vorher und nachher, in der Transaktion, die sie
speichert, und nur, wenn sich etwas geändert hat: von der Einstellungsseite, aus `McpSettings::save` und den Befehlen
`mcp-access:enable` und `mcp-access:disable` gleichermaßen. Höre mit `#[listener(at_dispatch)]` darauf, um in derselben
Transaktion zu handeln, etwa um einen Eintrag ins Änderungsprotokoll zu schreiben; vergleiche beide Stände mit
`is_enabled()` und `state(area)` für jeden deiner Bereiche. Wer geschaltet hat, sagt das Ereignis nicht: Der Listener
läuft in der Anfrage oder dem Befehl, der es tat, und liest es von dort. Tokens sind API-Tokens: laravel-rust-api-tokens
meldet, wann sie ausgestellt und widerrufen werden, auch wenn die Übersicht eines oder alle eines Inhabers widerruft.

## Die Routen

| Methode | Pfad | Mit `ui` | Als JSON |
| --- | --- | --- | --- |
| POST | `/mcp` | – | der Endpunkt, unter den API-Routen |
| GET | `/mcp/settings` | die Einstellungsseite | die Schalter und jeder Bereich mit seinem Zustand |
| PUT | `/mcp/settings` | zurück zur Seite | die Schalter, wie gespeichert |
| GET | `/mcp/tokens` | die Tokens aller | die Tokens mit Filtern und Seiten |
| DELETE | `/mcp/tokens/{api_token}` | zurück, mit Toast | 204 |
| DELETE | `/mcp/holders/{kind}/{id}/tokens` | zurück, mit Toast | 204 |
| GET | `/mcp/actions` | das Protokoll | die Einträge mit Filtern und Seiten |

`routes` hängt `/mcp` ein, `admin_routes` die Token-Seiten und `settings_routes` die Einstellungen.

`/mcp/settings` nimmt `{ "enabled": true, "areas": { "notes": "read_only" } }`; ein nicht genannter Bereich ist an, ein Name, den kein Bereich hat, wird übergangen. Ein Client, der JSON verlangt (`Accept: application/json`), bekommt immer JSON.

## Konsole

| Befehl | Was er tut |
| --- | --- |
| `laravel mcp-access:log [--limit <n>]` | Zeigt die letzten Einträge des Protokolls. |
| `laravel mcp-access:enable` / `laravel mcp-access:disable` | Schaltet MCP an oder aus. |
| `laravel mcp-access:prune` | Löscht die Einträge des Protokolls, die älter sind, als es sie hält; das Paket plant ihn täglich ein. |
| `laravel mcp-access:ui` | Schreibt die Seiten nach `resources/js` (mit `ui`). |

Tokens stellen die Befehle der API-Tokens aus, listen und widerrufen sie, etwa `laravel api-tokens:issue <benutzer> Laptop --ability notes --ability mcp:write`. Ein Token von dort erreicht nicht mehr, als sein Benutzer vergeben darf, wie eines von einer Seite.

## Ohne Inertia

Lass das Feature `ui` aus: Endpunkt und Werkzeuge brauchen es nicht, die Routen der Einstellungen und der Token-Verwaltung antworten mit JSON (siehe [Die Routen](#die-routen)), und die Rust-Funktionen des Kerns tragen eigene Seiten. Die Tokens eines Benutzers in einer einfachen HTML-View `resources/views/tokens/index.html`, und ein neues, einmal gezeigt:

```rust,no_run
use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::{View, data, view};
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::{Access, NewToken, issue};

pub async fn index(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let tokens = me.tokens().await?;

    Ok(view("tokens.index", data! { tokens }))
}

pub async fn store(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let new = NewToken { name: "Laptop".into(), access: Access::Read, areas: vec![Area::Notes], expires_in_days: None };
    // Das Geheimnis steht dieses eine Mal in `plain_text_token`, danach nie wieder.
    let issued = issue(&me, new).await?;

    Ok(view("tokens.created", data! { plain => issued.plain_text_token.expose() }))
}
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

Für die Tokens aller und das Protokoll nehmen `oversight::tokens::list` und `oversight::actions::list` das `Visible`, das dein `McpAdministration` antwortet, und einen Filter, wie die Seiten.

## TypeScript

Mit dem Feature `typescript` implementieren die Typen, die eine Seite zeigt, das `TS` von [ts-rs](https://crates.io/crates/ts-rs). Ein Seiten-Struct von [laravel-rust-wayfinder](https://crates.io/crates/laravel-rust-wayfinder) kann sie dann enthalten, und `wayfinder:generate` schreibt ihr TypeScript neben das der Seite:

```rust,no_run
use laravel_rust_mcp_access::{ListedToken, OfferedArea};
use laravel_rust_wayfinder::Page;

#[derive(Page)]
#[page("profile/Edit")]
struct Edit {
    tokens: Vec<ListedToken>,
    areas: Vec<OfferedArea>,
}
# fn main() {}
```

In TypeScript beginnen ihre Namen mit `Mcp`, wie die Seiten des Pakets sie nennen, damit sie nicht mit gleichnamigen Typen anderswo zusammenstoßen, etwa dem `Access` einer Anwendung:

| Rust | TypeScript |
| --- | --- |
| `ListedToken` | `McpToken` |
| `ListedAction` | `McpActionEntry` |
| `OfferedArea` | `McpArea` |
| `Access` | `McpTokenAccess` |
| `Outcome` | `McpActionOutcome` |
| `AreaState` | `McpAreaState` |
| `oversight::Direction` | `McpDirection` |
| `oversight::tokens::TokenStatus`, `TokenSort` | `McpTokenStatus`, `McpTokenSort` |
| `oversight::actions::ActionSort` | `McpActionSort` |

Zeitstempel sind `string`, wie serde sie schickt; die `arguments` eines protokollierten Aufrufs sind beliebiges JSON, `JsonValue`. Diesen Namen gibt ts-rs selbst `serde_json::Value`, ohne `Mcp` davor: Eine Crate, die ihn ebenfalls über ts-rs mitbringt, deklariert ihn gleich, ein eigener Typ namens `JsonValue` stößt aber mit ihm zusammen; nenne deinen dann anders. Mit eingeschaltetem Feature gehört ts-rs zur öffentlichen API: Eine neue Hauptversion von ts-rs kommt mit einer neuen Minor-Version dieser Crate. Ohne das Feature wird nichts davon gebaut.

## Aktualisieren

Nach `cargo update` mit `ui` `laravel mcp-access:ui` ausführen, damit die Seiten in `resources/js` zur neuen Version passen; `assert_ui_current` scheitert, bis das geschehen ist. Danach `laravel wayfinder:generate`, für ihre Props.

## Von 0.9 aktualisieren

Hebe diese Abhängigkeit auf `0.10` und führe mit `ui` `laravel mcp-access:ui` aus, danach `laravel wayfinder:generate`:

1. `McpHolder::may_reach` bekommt ein zweites Argument, `reach: Reach<'_>`: `Reach::Granting`, wenn der Bereich vergeben wird, im Token-Formular, auf einer Zustimmungsseite und den Seiten, die die Bereiche auflisten, und `Reach::Through(token)` für eine Anfrage, die mit diesem Token kam. Ein Inhaber, der für beides gleich antwortet, übergeht es (`_reach: Reach<'_>`).
2. `resource` bekommt den Issuer, `resource(issuer: &str) -> String`, wie laravel-rust-oauth 0.7 danach fragt: Gib es `OAuthServiceProvider::new` so, wie es ist. Eigener Code, der `resource()` aufrief, gibt ihm `APP_URL`.
3. Übersetze `mcp-access.conflict` in jede Sprache: Damit antwortet ein schreibender Aufruf, der immer wieder auf gleichzeitige trifft.
4. Ein schreibendes Werkzeug kann für einen Aufruf bis zu dreimal laufen: Was es außerhalb der Datenbank tut, etwa eine Mail senden, gehört in `db::after_commit`.

## Von 0.8 aktualisieren

Hebe diese Abhängigkeit auf `0.9`, im selben Schritt laravel-rust-api-tokens auf `0.6` (siehe dessen CHANGELOG), und führe mit `ui` `laravel mcp-access:ui` aus, dann `laravel wayfinder:generate`:

1. Übersetze `mcp-access.needs_write` in jeder Sprache: Ein Client, der nur lesen darf und ein schreibendes Werkzeug aufruft, liest sie jetzt im JSON-RPC-Fehler in der Sprache seines Inhabers. `WWW-Authenticate` behält das Englische, denn sein `error_description` erlaubt nur ASCII.
2. Ein eigenes `match` auf `Access`, `AreaState`, `Origin`, `Outcome`, `TokenStatus`, `TokenSort`, `ActionSort`, `Visible`, `Asking` oder `Revoked` braucht einen Zweig für das, was eine spätere Version dazubringt, etwa `_ => …`. `Direction` bleibt, wie es ist.
3. `SecretFields` und `ListedToken::held_by` sind nicht mehr öffentlich: Gib geheime Felder wie bisher mit `secret_fields(..)` am Provider an. `MenuItem` ist das von laravel-rust-support, mit denselben Feldern, aber `#[non_exhaustive]`: Baue eines mit `MenuItem::new(label, href, flag)` statt mit einem Struct-Literal, und gib einem Muster, das es zerlegt, ein `..`.
4. Die Ressource, an die Tokens gebunden werden, ist `/mcp` unter `APP_URL`, egal welchen Host eine Anfrage nennt. Erreichen Clients den Endpunkt über `trust_hosts` unter einem anderen Namen und hat dein Autorisierungsserver Tokens an diesen Namen gebunden, hören diese Tokens auf zu wirken; ihre Clients melden sich neu an, jetzt für die Ressource unter `APP_URL`.
5. Ein abgewiesener Host oder Origin antwortet mit der `id` der Anfrage in seinem JSON-RPC-Fehler, wie die `429` und die Fehler des Protokolls, statt mit `null`. Die `401`, die nach einem Token fragt, und die `404` eines abgeschalteten Endpunkts sind keine JSON-RPC-Antworten und tragen keine `id`.

## Von 0.7 aktualisieren

Hebe diese Abhängigkeit auf `0.8` und führe mit `ui` `laravel mcp-access:ui` aus. An deinem Code ändert sich nichts; Clients sehen drei Antworten anders:

- Mit `authorized_by` nennt das `WWW-Authenticate` einer Anfrage ohne gültiges Token `mcp:write` nicht mehr, ein Client meldet sich also zum Lesen an. Ums Schreiben wird er mit `403` und `error="insufficient_scope"` gebeten, wenn er ein schreibendes Werkzeug aufruft, und meldet sich neu an. Ein Client, der das nicht kann, etwa Codex, bekommt das Schreiben aus der Beschreibung, die es weiter nennt, oder wenn er darum bittet. Früher ausgestellte Tokens behalten ihre Fähigkeiten.
- Ein abgewiesener Host antwortet `403` mit einem JSON-RPC-Fehler statt mit dem Text „The MCP endpoint doesn't answer for this host.“, und ein abgewiesener Ursprung, der eine leere `403` bekam, ebenso.
- Ohne vorausgewählten Bereich nennt die Challenge keinen Scope statt nur `mcp:write`.

## Von 0.6 aktualisieren

Hebe diese Abhängigkeit auf `0.7` und führe mit `ui` `laravel mcp-access:ui` aus. Der Endpunkt antwortet jetzt nur für den Host in `APP_URL`, `localhost`, `127.0.0.1` und `::1`, in jeder Umgebung, und weist jeden anderen Host mit `403` ab, mit einer Warnung im Log, die ihn nennt. Erreichen Clients den Endpunkt unter einem anderen Namen, nenne ihn mit `.trust_hosts([...])`: eine Subdomain des Hosts aus `APP_URL` (die das `TrustHosts` des Frameworks zulässt), ein Name aus deinem `middleware.trust_hosts`, ein Tunnel auf einen Entwicklerrechner (ngrok, cloudflared) oder der Name hinter einem Proxy, der `Host` umschreibt, ohne den ursprünglichen von einem vertrauten Proxy in `X-Forwarded-Host` weiterzureichen. Clients bitten jetzt nur um die Fähigkeiten der mit `.preselected()` markierten Bereiche und `mcp:write` (siehe [Anmelden über OAuth](#anmelden-über-oauth)).

## Von 0.5 aktualisieren

Hebe diese Abhängigkeit auf `0.6`. Mit `ui` braucht die Anwendung `laravel-rust-wayfinder` 0.3 mit seinem `WayfinderServiceProvider`, denn die Seiten lesen ihre Props aus `@/wayfinder/pages`: Führe `laravel mcp-access:ui` aus, dann `laravel wayfinder:generate`. Die Komponenten deklarieren `McpToken` und `McpActionEntry` nicht mehr selbst: Importiere sie aus `@/wayfinder/pages`, wo sie jetzt sagen, dass `every_area`, `holder_kind`, `via_browser`, `by` und das `kind` eines Inhabers immer kommen, wie der Server sie schon immer geschickt hat.

## Von 0.4 aktualisieren

Aktualisiere die Anwendung zuerst auf laravel-rust 0.3, wie dessen `docs/upgrade.md` es beschreibt, und hebe diese Abhängigkeit im selben Schritt auf `0.5`, mit laravel-rust-api-tokens `0.5`. Übersetzt deine Anwendung die Hinweise, ergänze `mcp-access.too_large` in jeder Sprache.

## Von 0.3 aktualisieren

Hebe die Version auf `0.4`, mit laravel-rust-api-tokens `0.4`. Der Compiler zeigt jede Stelle:

1. `HasApiTokens` verlangt von jedem Inhaber `may_use_tokens` und `may_grant`: siehe das CHANGELOG der API-Tokens.
2. `McpAdministration` verlangt `may_oversee`, wer die Token-Seiten öffnet, und `may_switch`, wer MCP für die
   Installation schaltet: die Antworten, die bisher deine Prüfungen vor `admin_routes` und `settings_routes` gaben.
   `OwnTokens` lässt jeden Angemeldeten seine eigenen Tokens verwalten und niemanden schalten.
3. Nimm deine Prüfungen vor `admin_routes` und `settings_routes` heraus: Sie bringen `Authenticate` und diese Prüfungen
   mit. Wen sie abweisen, bekommt `404` statt der `403` deiner Prüfung; ohne Verwaltung antworten alle ihre Seiten
   `404`.
4. Ausgeschaltet ist MCP weg: Auch die Token-Seiten antworten `404`, statt zum Widerrufen offen zu bleiben. Nur die
   Einstellungen bleiben, denn sie sind der Schalter: Schalte es dort ein oder in der Konsole (`mcp-access:enable`).
5. `menu()` ist async und liefert ein `Result`: `menu().await?`. Solange MCP aus ist, liefert es nur die Einstellungen.
6. Nimm deine Zeile im Zeitplan für `prune` heraus: Das Paket räumt sein Protokoll selbst auf, nach 365 Tagen, wenn
   `keep_log_for` nichts anderes sagt.

## Von 0.2 aktualisieren

Hebe diese Abhängigkeit zusammen mit laravel-rust-api-tokens auf `0.3` und führe `laravel migrate` für die neue Spalte der API-Tokens aus. Hänge `routes` ohne Präfix unter die API-Routen (`api_prefix("")`), damit die Metadaten des Endpunkts unter `/.well-known/oauth-protected-resource/mcp` liegen, wo ein Client sie sucht. Ohne `authorized_by` antwortet der Endpunkt wie bisher, und vorher ausgestellte Tokens wirken weiter.

## Von 0.1 aktualisieren

0.2 hält keine eigenen Tokens mehr: MCP-Clients melden sich mit API-Tokens an. Die Migration `mcp_tokens_become_api_tokens` zieht jedes Token um, und die Tokens deiner Benutzer wirken weiter:

1. Nimm `laravel-rust-api-tokens` und `schemars` auf und richte den Provider der API-Tokens vor diesem ein, mit `.prefix("cm")`, `.abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>()))` und **`.accept_tokens_without_checksum()`**: Die Tokens von 0.1 haben keine Prüfsumme. Ohne eine dürfen nur die umgezogenen Tokens kommen, als ohne Prüfsumme ausgestellt markiert; ein neues Token, dem sie abgeschnitten wurde, bleibt abgewiesen. Hat jeder Client ein neues Token, spätestens bevor die umgezogenen ablaufen, nimm die Zeile wieder heraus, dann hören die alten auf zu wirken. Welche umgezogenen Tokens noch benutzt werden, und von wem, sagt die Datenbank: `SELECT holder_type, holder_id, name, last_used_at FROM api_tokens WHERE issued_without_checksum AND last_used_at > CURRENT_TIMESTAMP - INTERVAL '30 days'` (auf MySQL `INTERVAL 30 DAY`).
2. Mach aus deinen `Area`-Konstanten ein Enum, das `McpArea` implementiert, mit Fähigkeiten **gleichen Namens**: Die umgezogenen Tokens behalten ihre Bereiche unter diesen Namen. Aus `.opt_in()` wird eine Fähigkeit ohne `.preselected()`, jede andere bekommt `.preselected()`.
3. `McpHolder` verliert `mcp_holder` und `mcp_holder_id`: Implementiere stattdessen `HasApiTokens`, mit `find_token_holder` und `token_holder_id` und `may_grant` für `mcp:write`, für jede Art von Inhaber und ebenso für ein Enum über sie. Aus `reaches(&self, &Area)` wird `may_reach(&self, Area)`, das antwortet, was es geantwortet hat. `may_use_mcp` hat keine Vorgabe mehr, und `translate` nimmt eine `Notice`; übersetze auch `mcp-access.try_again_in`, eine Plural-Meldung nach `count()`, und `mcp_access_write_closed`, neu in `MESSAGES`.
4. `McpAccessServiceProvider::new` nimmt nur noch die Werkzeuge; `max_tokens_per_holder` und `max_lookups_at_once` sind jetzt Einstellungen der API-Tokens.
5. Werkzeuge: `area()` gibt dein Enum zurück, `input_schema()` eine Map, am besten `schema::<T>()` mit einem `T`, das `JsonSchema` ableitet.
6. `issue` nimmt `NewToken { name, access, areas, expires_in_days }` und gibt das `NewAccessToken` der API-Tokens zurück. `Expiry`, `Issued`, `McpToken`, `tokens_of`, `has_tokens`, `revoke_all_of`, `TokenLimit`, `LookupLimit`, `TOO_MANY_TOKENS` und `NAME_INVISIBLE` sind weg; ihre Gegenstücke sind die der API-Tokens, etwa `holder.revoke_tokens()`, wo ein Konto gelöscht wird. `USER` ist `laravel_rust_api_tokens::USER`. `reaches(&holder, &token, area)` ist asynchron und fragt den Inhaber.
7. Seiten: `Areas` ist nicht mehr öffentlich, löse es also nicht auf; `ListedToken::new::<Area>(token, revoke)` ist asynchron und findet die Bereiche und den letzten Client selbst. `Holder::of` gibt ein `laravel::Result` zurück. In `oversight` ist `TokenStatus::ALL` ein Slice, `tokens::list` gibt einen `Paginator<ApiToken>` zurück, und `tokens::destroy` nimmt ein `ApiToken`.
8. Das Protokoll: `McpAction::source` und `by` unter den Argumenten sind weg; lies `origin()`. `McpAdministration::made_by` bekommt alle Personen einer Seite auf einmal und antwortet je Inhaber. `McpSettings` hat keine öffentlichen Felder mehr und ist nicht `Deserialize`: Lies `is_enabled()` und `state(area)`, ändere es mit `with_enabled` und `with_state`.
9. Die Konsolenbefehle `mcp-access:issue-token`, `mcp-access:tokens` und `mcp-access:revoke-token` sind weg: Nimm `api-tokens:issue`, `api-tokens:list` und `api-tokens:revoke`.
10. Mit `ui` `laravel mcp-access:ui` ausführen. Das Formular für ein neues Token schickt `access` (`read` oder `read_write`) und `expires_in_days` statt `read_only` und `expiry`, und der Abschnitt nimmt `lifetimes`, die Tage zur Wahl, statt `expiries`.

Was die Migration mit jedem Token macht:

- Gleiche ID, gleicher Hash seines Geheimnisses, gleicher Inhaber, Name und gleiche Nutzungszeiten. Seine Bereiche werden seine Fähigkeiten, und `mcp:write` kommt dazu, außer es durfte nur lesen.
- Ein Token, das nie ablief, gilt ab der Migration 365 Tage, so lange, wie ein API-Token höchstens gelten darf, und die Migration schreibt eine Warnung mit ihrer Zahl ins Log, sobald sie committet ist; eines mit Ablauf behält ihn, ein abgelaufenes bleibt abgelaufen, und ein widerrufenes hat 0.1 gelöscht, es bleibt weg. Auf PostgreSQL bekommt kein neues Token die ID eines alten, auch nicht eines widerrufenen; zu MySQL, MariaDB und SQLite siehe [Grenzen](#grenzen).
- Der Client, der es zuletzt genutzt hat, zieht nach `mcp_token_clients` um.
- Ein MCP-Token, dessen ID schon ein API-Token hat, kann nicht umziehen. Es hört auf zu wirken, seine Protokolleinträge behalten seinen Namen, aber nicht mehr seine ID, und die Migration schreibt eine Warnung mit ihrer Zahl ins Log. Solche Tokens kann es nur in Anwendungen geben, die vorher schon API-Tokens ausgestellt haben; ihre Inhaber brauchen neue.
- Das Protokoll behält jeden Eintrag: Die im Browser gemachten behalten, wer sie gemacht hat, in eigenen Spalten, `by` verlässt ihre Argumente. Ein `by` aus der Zeit, bevor Inhaber Arten hatten, nennt einen Inhaber von der Art des Eintrags, denn damals waren beide Benutzer. Ein Eintrag, dessen Argumente kein Objekt waren, hat kein `by` behalten und bleibt `Origin::Unrecorded`, statt jemandem zugeschrieben zu werden.

## Grenzen

- **Schalter, die vor ihrem ersten Lesen kaputtgehen.** Dass überhaupt Zustände der Bereiche gespeichert wurden, merkt sich das erste Lesen über `McpSettings` (die Einstellungsseite, das Ausstellen eines Tokens, jede MCP-Anfrage). Zustände, die ohne ein solches Lesen gespeichert wurden, nur von `feature::all()` oder von 0.1.1 und früher, und vor einem kaputtgehen oder gelöscht werden, gelten als nie gespeichert und öffnen jeden Bereich; ebenso Zustände, die gelöscht werden, während das Merkzeichen selbst kein JSON mehr ist. Das zu schließen bräuchte einen Feature-Speicher des Frameworks, der einen Wert und sein Merkzeichen zusammen schreibt, und den bietet er nicht öffentlich an.
- **Der Umstieg von 0.1 macht sich nur auf PostgreSQL und SQLite selbst rückgängig.** Dort läuft er in einer Transaktion, und auf PostgreSQL rückt er die Sequenz hinter jede ID, die ein MCP-Token je hatte. MySQL und MariaDB committen jede Änderung einer Tabelle sofort, ein Umstieg, der mittendrin scheitert, bleibt also halb: einer, der an der Prüfung des Protokolls stehen blieb wie bis 0.2.2, wird fertig, wenn `laravel migrate` noch einmal läuft, jeder andere muss von Hand zu Ende gebracht werden. Auf MySQL, MariaDB und SQLite kann ein neues Token die ID eines Tokens bekommen, das in 0.1 zuletzt widerrufen wurde. Diese ID öffnet nichts, denn das alte Geheimnis passt nicht zum neuen Token, und das Protokoll hatte sie schon losgelassen.
- **Auf MySQL und MariaDB prüft die Tabelle des Protokolls `token_id` nicht.** Beide lehnen eine Prüfung auf einer Spalte ab, die ihr Fremdschlüssel auf null setzt; dort prüft die Tabelle nur, dass ein Eintrag von einem Token oder aus dem Browser kam, nicht von beiden. Dass `token_id` nur bei einem Aufruf über ein Token steht, hält das Paket, das das Protokoll auf keinem anderen Weg schreibt; eine Zeile, die die Anwendung mit eigenem SQL schreibt, könnte die ID eines Tokens neben einem Eintrag aus dem Browser tragen, und die Protokollseite zeigte sie dann unter diesem Token.
- **Die Grenzen der Tokens sind die der API-Tokens.** Drossel, gleichzeitige Abfragen und die Token-Grenze gelten, wie `laravel-rust-api-tokens` sie beschreibt, mit dessen eigenen Grenzen.
- **Keine Sitzungen, keine Benachrichtigungen.** Der Endpunkt beantwortet jede Anfrage für sich; ungefragt schickt er nichts.
- **Clients ab Mitte 2025.** Die Protokollversion 2025-03-26 bietet er nicht an: Ein Client, der nur diese spricht, etwa einer auf dem TypeScript-SDK vor 1.13, bekommt von `initialize` 2025-11-25 zurück und hört dort mit seiner eigenen Meldung auf. Eine Anfrage nach `initialize` ohne `MCP-Protocol-Version` bekommt `400` mit `-32020`.

## Entwickeln

```sh
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-features --locked             # gegen die Datenbank unter DATABASE_URL: postgres://, mysql://, mariadb:// oder sqlite://
cargo test --no-default-features --locked      # ohne die Seiten
MCP_ACCESS_BLESS=1 cargo test --all-features --test typescript --test pages   # die TypeScript-Fixture und die Typen der Seiten nach einer gewollten Änderung neu schreiben
cargo deny check
scripts/rust-like-ci.sh                        # die Rust-Jobs der CI mit deren Rust-Versionen, in Docker, mit eigenem PostgreSQL, MySQL, MariaDB und SQLite
npm ci && npm run types:check && npm run check && npm test   # die Seiten, gegen Platzhalter für shadcn/ui
```

## Starter-Kit

[laravel-rust-react-starter-kit](https://github.com/bastianhenneberg/laravel-rust-react-starter-kit) ist eine Laravel-for-Rust-Anwendung mit React und Inertia, in der dieses Paket schon eingebaut ist: eigene MCP-Tokens, begrenzt auf Bereiche und aufs Lesen, und die Übersicht mit dem Protokoll jeder MCP-Aktion. Leg damit eine neue App an (Use this template auf GitHub), um das Paket in Aktion zu sehen oder gleich damit anzufangen.

## Lizenz

MIT. Siehe `LICENSE`.
