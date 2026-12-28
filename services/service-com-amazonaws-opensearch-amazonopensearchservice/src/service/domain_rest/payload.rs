// SPDX-License-Identifier: CC0-1.0

//! What ONE request to a domain's own HTTP endpoint may CARRY: the maximum payload that
//! endpoint accepts, and how the bytes in flight behind it are bounded.
//!
//! The rule this module states:
//!
//! > a domain's endpoint accepts a request body up to the maximum HTTP request payload
//! > documented for OpenSearch Service domains, and refuses a body of one byte more with
//! > `413` and no body at all — the refusal of the HTTP layer in front of the cluster, so
//! > nothing of the request is read, routed or written.
//!
//! The figure is AWS's own documented network limit for a domain's endpoint ("Maximum size of
//! HTTP request payloads", Amazon OpenSearch Service quotas): 100 MiB. It is what a client
//! sizing a `_bulk` batch is told it may send, so a batch at it is indexed and a batch past it
//! is refused with a status the client can split and retry on rather than a reset connection.
//!
//! # What bounds the bytes in flight
//!
//! A body is buffered in this process's heap, so the endpoint's own ceiling alone would let
//! the requests in flight hold their count times that ceiling. The bytes are therefore
//! reserved as well as counted: a request takes GRANULES of a budget sized at the core's own
//! figure for peak HTTP body memory ([`MAX_BUFFERED_BYTES`]) in proportion to the body it
//! declares, so the whole of what the endpoints of this process buffer at once is that figure
//! however large one request is and however many requests arrive. A request past the ceiling
//! is read to its end and discarded as it goes — it is refused, not buffered — so the client
//! that is still uploading meets the refusal rather than a closed socket.

/// The most bytes one request to a domain's endpoint may carry, which is the maximum HTTP
/// request payload AWS documents for a domain ("Maximum size of HTTP request payloads",
/// Amazon OpenSearch Service quotas).
pub const MAX_PAYLOAD_BYTES: usize = 100 * 1024 * 1024;

/// The bytes the endpoints of this process buffer at once, over every request in flight: the
/// core's own figure for peak HTTP body memory on one of its listeners — its in-flight cap
/// times its per-connection body ceiling — so a domain's endpoint holds no more of a client's
/// bodies than a core listener does.
fn max_buffered_bytes() -> u64 {
    u64::try_from(::emulator_server::listener_caps::MAX_HTTP_INFLIGHT)
        .unwrap_or(u64::MAX)
        .saturating_mul(::emulator_server::listener_caps::MAX_BYTES_PER_CONN)
}

/// [`MAX_PAYLOAD_BYTES`] as the count the reservation arithmetic below is done in.
fn max_payload() -> u64 {
    u64::try_from(MAX_PAYLOAD_BYTES).unwrap_or(u64::MAX)
}

/// The bytes one granule of that budget stands for. A request reserves whole granules, so the
/// budget is held in a counter small enough to be a semaphore's permits while still tracking
/// what a body really costs.
const GRANULE_BYTES: u64 = 1024 * 1024;

/// How many granules of the budget the endpoints share are reserved for a request declaring
/// `declared` bytes of body, or — for a request that declares none, which is how a chunked
/// body arrives — for the most it could carry.
///
/// Never zero: every request buffers something, so every request reserves something. Bounded
/// by what one request may carry at all, so a declared length past the ceiling reserves what
/// reading up to the ceiling costs rather than what the client claimed.
#[must_use]
pub fn reserved_granules(declared: Option<u64>) -> u32 {
    let bytes = declared
        .unwrap_or(u64::MAX)
        .min(max_payload())
        .saturating_add(GRANULE_BYTES.saturating_sub(1));
    let granules = bytes / GRANULE_BYTES;
    u32::try_from(granules.max(1)).unwrap_or(u32::MAX)
}

/// How many granules the whole budget holds.
#[must_use]
pub fn budget_granules() -> u32 {
    let granules = max_buffered_bytes() / GRANULE_BYTES;
    u32::try_from(granules.max(1)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request reserves granules in proportion to the body it declares — at least one,
    /// and never more than reading the whole payload ceiling costs.
    #[test]
    fn the_reservation_follows_the_body_a_request_declares() {
        let ceiling = reserved_granules(Some(max_payload()));
        // (the case, the declared length, the granules it reserves)
        let rows: [(&str, Option<u64>, u32); 7] = [
            ("no body at all", Some(0), 1),
            ("one byte", Some(1), 1),
            ("exactly one granule", Some(GRANULE_BYTES), 1),
            ("one byte past a granule", Some(GRANULE_BYTES + 1), 2),
            ("the whole payload ceiling", Some(max_payload()), ceiling),
            (
                "a declared length past the ceiling",
                Some(max_payload().saturating_mul(4)),
                ceiling,
            ),
            ("a body that declares no length", None, ceiling),
        ];
        for (case, declared, expected) in rows {
            let reserved = reserved_granules(declared);
            assert_eq!(
                reserved, expected,
                "case {case:?}: expected {expected} granules, got {reserved}"
            );
        }
    }

    /// RULE: the budget is large enough for the largest request, so no request can be refused
    /// a reservation it could never get.
    #[test]
    fn the_budget_admits_the_largest_request_a_client_may_send() {
        let budget = budget_granules();
        let largest = reserved_granules(None);
        assert!(
            budget >= largest,
            "case \"the whole budget\": expected it to admit the largest request's {largest} \
             granules, got {budget}"
        );
    }
}
