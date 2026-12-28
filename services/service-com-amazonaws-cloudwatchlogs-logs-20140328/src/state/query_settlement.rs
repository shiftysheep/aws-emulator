// SPDX-License-Identifier: CC0-1.0

//! Waiting out the run a started CloudWatch Logs Insights query still owes, which is what lets
//! `GetQueryResults` — the one surface a client polls for a query's OUTCOME — answer from that
//! run.
//!
//! `StartQuery` answers a `queryId` while the query's run is still owed, and the start arms the
//! instant that run is due at ([`super::QueryRecord::complete_due_ms`]), after which the query
//! holds the rows it produced and a terminal `QueryStatus`. "Returns the results FROM the
//! specified query" (`GetQueryResults`): the results a poll reports are that run's, so a poll
//! that arrives before the run is due waits out what REMAINS of the armed span and then answers
//! from the run, rather than handing the caller a status that carries no rows and no outcome to
//! act on. "GetQueryResults does not start running a query" still holds: the run this waits for
//! is the one the START armed, and nothing here schedules, re-runs or advances anything — the
//! statuses the clock has made due are materialised exactly as every other reporting surface of
//! this service materialises them
//! ([`super::ComAmazonawsCloudwatchlogsLogs20140328State::materialize_due_query_transitions`]).
//!
//! The transient statuses stay the QUERY's own: `DescribeQueries` reports a query as
//! `Scheduled` or `Running` for the whole of the span its start armed, and `StopQuery` stops it
//! there. It is the poll for the OUTCOME that waits, because an outcome is what it reports.
//!
//! The wait is over the CLOCK and never over a caller: it ends at the instant the start fixed,
//! so a query that has already ended — complete, failed, cancelled or timed out — and an id the
//! store holds no query under are both answered at once, and a query stopped while a poll is
//! waiting ends that wait with its own cancellation.
//!
//! WHAT BOUNDS IT: each pass sleeps at most the whole span a start arms
//! ([`super::QUERY_RUNNING_DELAY_MS`] + [`super::QUERY_COMPLETION_DELAY_MS`]), and there are at
//! most [`MAX_PASSES`] passes, so one poll waits a bounded span however the record reads — and
//! it waits with this service's store RELEASED, so every other request of the service is served
//! while it does.

use std::time::Duration;

/// How many times one wait looks at the query again. Reaching the armed instant takes one sleep
/// and one further look to materialise what that instant made due; the rest is slack for a
/// clock that moved under the wait.
const MAX_PASSES: u32 = 4;

/// The instant `query` is due to reach a TERMINAL status, or `None` for a query that has
/// already reached one: the completion its start armed, and — for a record that somehow owes
/// only the start of its run — that instant.
fn settles_at_ms(query: &super::QueryRecord) -> Option<i64> {
    query.complete_due_ms.or(query.running_due_ms)
}

/// Wait until the query carrying `query_id` has reached a terminal `QueryStatus`, or until the
/// span its start armed has run out.
///
/// Returns at once for a query that has already ended and for an id this store holds no query
/// under; the caller then reads the query exactly as it would have without the wait.
pub async fn await_settled(
    state: &::engine::ServiceState<super::ComAmazonawsCloudwatchlogsLogs20140328State>,
    query_id: &str,
) {
    let longest_wait =
        super::QUERY_RUNNING_DELAY_MS.saturating_add(super::QUERY_COMPLETION_DELAY_MS);
    for _ in 0..MAX_PASSES {
        // What the clock has already made due is materialised first, so a query whose span has
        // run out is seen in the status that instant gave it rather than waited for again. The
        // guard is taken for this read alone and released before the wait.
        let due = {
            let mut store = state.lock();
            store.materialize_due_query_transitions(super::now_ms());
            store.queries.get(query_id).and_then(settles_at_ms)
        };
        let Some(due) = due else {
            return;
        };
        let remaining = due.saturating_sub(super::now_ms()).clamp(0, longest_wait);
        if remaining > 0 {
            ::tokio::time::sleep(Duration::from_millis(u64::try_from(remaining).unwrap_or(0)))
                .await;
        }
    }
}
