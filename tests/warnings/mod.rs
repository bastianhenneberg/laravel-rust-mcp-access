//! A capture of the warnings a test's code logs.

use std::fmt;
use std::sync::{Arc, Mutex};

/// The warnings logged from the modules under `from`, each its fields written out, while it is a subscriber.
#[derive(Clone)]
pub struct Warnings {
    from: &'static str,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Warnings {
    /// Warnings of the modules whose path starts with `from`, such as `laravel_rust_mcp_access::`.
    pub fn from(from: &'static str) -> Self {
        Self {
            from,
            lines: Arc::default(),
        }
    }

    pub fn logged(&self) -> Vec<String> {
        self.lines.lock().map_or_default(|lines| lines.clone())
    }
}

impl tracing::Subscriber for Warnings {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let metadata = event.metadata();
        if *metadata.level() != tracing::Level::WARN || !metadata.target().starts_with(self.from) {
            return;
        }
        let mut fields = Vec::new();
        event.record(&mut |field: &tracing::field::Field, value: &dyn fmt::Debug| {
            fields.push(format!("{}={value:?}", field.name()));
        });
        if let Ok(mut lines) = self.lines.lock() {
            lines.push(fields.join(" "));
        }
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}
