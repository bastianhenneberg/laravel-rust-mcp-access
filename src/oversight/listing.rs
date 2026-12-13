//! What the two lists share: the direction they are sorted in, their pages, and the days the log is filtered by.

use laravel::db::{Decode, Order};
use laravel::model::Column;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

// Unlike the package's other enums it is exhaustive: a list is sorted one way or the other, and a `match` on it may
// name both.
/// Which way a list is sorted, as `direction` in the URL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpDirection"))]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Smallest first.
    #[default]
    Asc,
    /// Largest first.
    Desc,
}

impl Direction {
    pub(crate) fn order<M, T: Decode>(self, column: Column<M, T>) -> Order {
        match self {
            Direction::Asc => column.asc(),
            Direction::Desc => column.desc(),
        }
    }
}

/// One page of a list, with the links to its neighbors keeping the filters and the sorting.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpPages"))]
pub(crate) struct PageLinks {
    /// The page shown, from 1.
    current: u64,
    last: u64,
    /// How many there are on every page together.
    total: u64,
    previous: Option<String>,
    next: Option<String>,
}

impl PageLinks {
    /// The pages of `found`, which must not lie beyond the last one: such a page is not found.
    pub(crate) fn of<T>(found: Paginator<T>) -> laravel::Result<(Self, Vec<T>)> {
        laravel::abort_if(found.current_page() > found.last_page(), 404)?;
        let found = found.with_query_string();
        let pages = Self {
            current: found.current_page(),
            last: found.last_page(),
            total: found.total(),
            previous: found.previous_page_url(),
            next: found.next_page_url(),
        };

        Ok((pages, found.into_items()))
    }
}

/// The first moment of `day`, in UTC like every time the package keeps; none for a day beyond the last moment a
/// timestamp holds.
pub(crate) fn start_of(day: Date) -> Option<Timestamp> {
    let start = day.at(0, 0, 0, 0).in_tz("UTC").ok()?;

    Some(start.timestamp())
}

/// The first moment after `day`; none when there is no later one.
pub(crate) fn end_of(day: Date) -> Option<Timestamp> {
    start_of(day.tomorrow().ok()?)
}
