# Laravel Rust MCP Access

Ein MCP-Endpunkt für Anwendungen mit [Laravel for Rust](https://github.com/laravel/rust-framework), an dem sich jeder
Client mit einem API-Token anmeldet und als dessen Inhaber handelt.

Das ist ein Community-Paket. Laravel stellt es nicht her, pflegt es nicht und befürwortet es nicht.

[![crates.io](https://img.shields.io/crates/v/laravel-rust-mcp-access.svg)](https://crates.io/crates/laravel-rust-mcp-access)
[![docs.rs](https://img.shields.io/docsrs/laravel-rust-mcp-access)](https://docs.rs/laravel-rust-mcp-access)
[![CI](https://github.com/bastianhenneberg/laravel-rust-mcp-access/actions/workflows/ci.yml/badge.svg)](https://github.com/bastianhenneberg/laravel-rust-mcp-access/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/crates/l/laravel-rust-mcp-access.svg)](LICENSE)

[English](README.md)

![Das MCP-Protokoll: welches Token was geändert hat, mit den übergebenen Argumenten](https://raw.githubusercontent.com/bastianhenneberg/laravel-rust-mcp-access/main/docs/images/mcp-log.png)

- **Ein Token ist sein Inhaber.** Es erreicht nur die Bereiche, die sein Besitzer gewählt hat, und dort nur, was der
  Inhaber selbst darf, bei jeder Anfrage gefragt: Wird ein Recht entzogen, verlieren es seine Tokens sofort.
- **Werkzeuge können den Code deiner Seiten nutzen.** Ein Werkzeug kann denselben Code und dieselbe Policy aufrufen wie
  eine Seite deiner Anwendung. Das Schema seiner Argumente kommt aus ihrem Typ, und was nicht passt, wird Feld für Feld
  benannt.
- **Jeder Aufruf, der etwas ändert, steht im Protokoll**, ohne Passwörter, Schlüssel und andere Geheimnisse.
- **Schalter** für MCP als Ganzes und für jeden Bereich: an, nur lesen oder aus.
- **Tokens von [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens)**: gehasht, mit Ablauf
  und Grenzen gegen Raten. Agenten können sich auch über
  [`laravel-rust-oauth`](https://crates.io/crates/laravel-rust-oauth) anmelden, statt ein Token zu kopieren.
- **Eigene Eingänge für Aufrufer, die du selbst prüfst**, etwa die Agenten eines vertrauten Servers, die jede Anfrage
  signieren: ein eigener Endpunkt neben `/mcp`, mit eigenen Werkzeugen und eigener Bremse, der einen Client nie zur
  Anmeldung über OAuth auffordert und protokolliert, für wen jeder Agent gehandelt hat. Ein Werkzeug fragt
  `request.called_by()`, ob ein Token oder ein Agent aufgerufen hat, und der Compiler lässt es beides beantworten; Code,
  der nur das Konto bekommt, etwa ein `may`, das Agenten die Sonderrechte eines Super-Admins vorenthält, fragt
  `current_caller()`. Nicht `current_token()`: Ein Agent hat kein Token, er sieht also aus wie der Browser.
- **Der Endpunkt prüft den Host**, so wird eine Seite einer anderen Website abgewiesen, die ihren Namen auf den Server
  zeigen lässt.
- **Protokollversionen** 2026-07-28, 2025-11-25 und 2025-06-18, über Streamable HTTP ohne Sitzungen.
- **Seiten** für die Tokens aller, das Protokoll und die Schalter, für Inertia und React mit dem Feature `ui`; ohne das
  Feature antworten dieselben Routen mit JSON.

## Schnellstart

Laravel for Rust 0.5 · Rust 1.99. Du brauchst einen Datenbanktreiber, die Tabelle `features` des Frameworks
(`laravel::feature::table!()`), die eine neue Anwendung nicht hat, `laravel-rust-api-tokens` 0.10, `schemars` 1 und ein
User-Model, das `HasApiTokens` und `McpHolder` implementiert: wer Tokens nutzen darf und welche Bereiche er erreicht.
Für die Seiten (`ui`) brauchst du Inertia mit React, `laravel-rust-wayfinder` 0.5 mit seinem Provider, die
shadcn/ui-Komponenten, die `laravel mcp-access:ui` nennt, und eine eigene `DataTable`-Komponente, die die Seiten über
`<McpAccessUi DataTable={…}>` bekommen; vor dem Migrieren laufen dann `laravel mcp-access:ui` und
`laravel wayfinder:generate`.

```sh
cargo add laravel-rust-mcp-access laravel-rust-api-tokens schemars
```

`Area` ist dein Enum der Bereiche und `tools()` sind deine Werkzeuge; die Anleitung legt beide an:

```rust
use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
use laravel_rust_mcp_access::McpAccessServiceProvider;

providers.add(
    ApiTokensServiceProvider::new::<User>()
        .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())),
);
providers.add(McpAccessServiceProvider::<User>::new(tools()));

// MCP-Clients suchen die Metadaten des Endpunkts an der Wurzel, daher hat die Gruppe api kein eigenes Präfix,
// und jede andere API-Route nennt `/api` selbst, wie unten.
routing
    .api(|route| {
        laravel_rust_mcp_access::routes::<User>(route);
        route.prefix("/api").group(routes::api::routes);
    })
    .api_prefix("");
```

```sh
laravel migrate
```

Die [Anleitung auf docs.rs](https://docs.rs/laravel-rust-mcp-access) richtet alles Schritt für Schritt ein (auf
Englisch): Bereiche, Inhaber, Werkzeuge, das Protokoll, die Seiten und die Anmeldung über OAuth.
[UPGRADING.md](UPGRADING.md) hat die Schritte von jeder früheren Version.

## Falls Laravel for Rust einen MCP-Server mitbringt

Laravel for Rust 0.5 hat keinen MCP-Server. Ein Vorschlag, der einen bringt,
[laravel/rust-framework#1142](https://github.com/laravel/rust-framework/pull/1142), ist offen; was er bringt, steht erst
fest, wenn er übernommen ist. Wird er übernommen, können der Endpunkt und das Protokoll auf den Server des Frameworks
umziehen, und was das Framework nicht bringt, bleibt hier: Bereiche, Inhaber, für die Tokens handeln, das Protokoll
und die Seiten. Ein solcher Umzug kommt in einer neuen Minor-Version, mit den Schritten im CHANGELOG.

## Stand

Früh und in Bewegung mit Laravel for Rust (0.x). Eine Minor-Version kann bestehenden Code brechen; jeder Bruch steht im
[CHANGELOG](CHANGELOG.md), mit den Schritten zum Umstieg. Sicherheitskorrekturen gibt es für die neueste Minor-Version:
Sicherheitslücken bitte vertraulich melden, wie in [SECURITY.md](SECURITY.md) beschrieben.

## Lizenz

MIT, siehe [LICENSE](LICENSE).
