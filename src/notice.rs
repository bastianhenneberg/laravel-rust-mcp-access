use laravel::prelude::*;

use crate::resource::NEEDS_WRITE;

/// What the package tells a client in place of a tool's result when the tool doesn't get to do its work, by a key to
/// translate it under and its English.
///
/// It reaches the client in the holder's language, through
/// [`McpHolder::translate`](crate::McpHolder::translate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notice {
    /// The tool answered `404` without a reason: what it was asked for isn't there, or not for this holder.
    NotFound,
    /// The tool answered `403` without a reason: the holder may not do it.
    Forbidden,
    /// The tool answered another `4xx` without a reason, such as `409`: it can't be done as asked.
    Refused,
    /// Too many attempts, and how long to wait isn't known.
    TooManyAttempts,
    /// Too many attempts, and how long to wait: a plural message, to translate with its [`count`](Self::count) as
    /// `:count`.
    TryAgainIn {
        /// The seconds to wait, at least one.
        seconds: u64,
    },
    /// Anything else went wrong, which is reported and not shown.
    Failed,
    /// A writing call met others at the same time on every attempt, and changed nothing: the client may try again.
    Conflict,
    /// A reading tool's answer is over 1 MiB: the client is asked for less, such as with a filter or a smaller page.
    TooLarge,
    /// The tool changes data and the token may only read: its client is asked to sign in again and allow `mcp:write`.
    /// The JSON-RPC error carries it; `WWW-Authenticate` keeps the English, as its `error_description` allows ASCII
    /// only.
    NeedsWrite,
    /// A request at an [entrance](crate::McpEntrance) took longer than its time limit, and what it was doing stopped:
    /// the client may try again.
    TookTooLong,
}

impl Notice {
    /// One notice of each key, for an application that checks it translates them all.
    pub const ALL: &'static [Notice] = &[
        Notice::NotFound,
        Notice::Forbidden,
        Notice::Refused,
        Notice::TooManyAttempts,
        Notice::TryAgainIn { seconds: 1 },
        Notice::Failed,
        Notice::Conflict,
        Notice::TooLarge,
        Notice::NeedsWrite,
        Notice::TookTooLong,
    ];

    /// The key to translate it under, such as `mcp-access.not_found`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Notice::NotFound => "mcp-access.not_found",
            Notice::Forbidden => "mcp-access.forbidden",
            Notice::Refused => "mcp-access.refused",
            Notice::TooManyAttempts => "mcp-access.too_many_attempts",
            Notice::TryAgainIn { .. } => "mcp-access.try_again_in",
            Notice::Failed => "mcp-access.failed",
            Notice::Conflict => "mcp-access.conflict",
            Notice::TooLarge => "mcp-access.too_large",
            Notice::NeedsWrite => "mcp-access.needs_write",
            Notice::TookTooLong => "mcp-access.took_too_long",
        }
    }

    /// The number a plural message is chosen by, such as the seconds to wait; none for the others.
    #[must_use]
    pub const fn count(self) -> Option<u64> {
        match self {
            Notice::TryAgainIn { seconds } => Some(seconds),
            _ => None,
        }
    }

    /// Its English.
    #[must_use]
    pub fn english(self) -> String {
        match self {
            Notice::NotFound => "Not found.".to_owned(),
            Notice::Forbidden => "You may not do that.".to_owned(),
            Notice::Refused => "That can't be done.".to_owned(),
            Notice::TooManyAttempts => "Too many attempts. Try again in a moment.".to_owned(),
            Notice::TryAgainIn { seconds: 1 } => "Too many attempts. Try again in 1 second.".to_owned(),
            Notice::TryAgainIn { seconds } => format!("Too many attempts. Try again in {seconds} seconds."),
            Notice::Failed => "Something went wrong.".to_owned(),
            Notice::Conflict => {
                "Others changed the same data at the same time. Nothing was changed; try again.".to_owned()
            }
            Notice::TooLarge => {
                "The answer is larger than 1 MiB. Ask for less, such as with a filter or a smaller page.".to_owned()
            }
            Notice::NeedsWrite => NEEDS_WRITE.to_owned(),
            Notice::TookTooLong => "That took too long. Try again.".to_owned(),
        }
    }

    /// The notice for a tool that turned the call away with `status`, a `4xx`, and gave no reason.
    pub(crate) fn for_refusal(status: StatusCode) -> Self {
        match status {
            StatusCode::NOT_FOUND => Notice::NotFound,
            StatusCode::FORBIDDEN => Notice::Forbidden,
            _ => Notice::Refused,
        }
    }
}
