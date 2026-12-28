// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint type a REST API can be moved to from the one it is served at, and the one
//! sentence a move it cannot make is refused with.
//!
//! `EndpointConfiguration$types` names the endpoint an API is reached at — "`EDGE` for an
//! edge-optimized API", "`REGIONAL` for regional API endpoint setup", "`PRIVATE` for a private
//! API" — so writing that member MIGRATES the API from one endpoint to another. An
//! edge-optimized API is served by a CloudFront distribution in front of the Region's endpoint
//! and a private API only through the interface VPC endpoints its configuration names, so there
//! is no endpoint one of them could become the other at: that move goes through the regional
//! endpoint type, which both of them migrate to and from.
//!
//! The reading sits here, beside the crate's other readings of a stored endpoint configuration
//! ([`super::require_private_api_for_vpc_endpoint_ids`],
//! [`super::without_vpc_endpoint_ids_of_a_public_api`]), because it is a rule about the
//! configuration rather than about one patch op: it is asked the set the API is served at beside
//! the set a write leaves behind, so every spelling of the same move — the migration's own
//! `replace`, an `add` of the other type, a `remove` of the one the API is served at — is held
//! to it. Nothing here writes: it is a reading made BEFORE anything is stored, so a refused call
//! leaves the stored API at the endpoint it was served at.

use crate::ops::types::ENDPOINT_TYPE_VALUES;

/// The `BadRequestException` message for a write that would move an API straight between the
/// edge-optimized and the private endpoint type.
///
/// The sentence is fixed text about the move, carrying the endpoint type the API is served at
/// and the one the request asked for — the two values of `EndpointConfiguration$types` the move
/// is between, and nothing else of the request.
pub fn cannot_update_endpoint(from: &str, to: &str) -> String {
    format!("Cannot update endpoint from {from} to {to}")
}

/// The endpoint types a `types` set going from `held` to `now` would move the API `(from, to)`,
/// where that move is between the edge-optimized and the private endpoint type; `None` for
/// every move an API makes.
///
/// A set that names none of the endpoint types leaves the API at the one a created API
/// defaults to ([`super::DEFAULT_ENDPOINT_TYPE`]), which is how a `remove` that empties the set
/// and an API whose configuration never named a type are read.
pub fn migrates_between_edge_and_private(
    held: &[String],
    now: &[String],
) -> Option<(&'static str, &'static str)> {
    let serves = |types: &[String], kind: &str| -> bool {
        types.iter().any(|held| held == kind)
            || (kind == super::DEFAULT_ENDPOINT_TYPE
                && !types
                    .iter()
                    .any(|held| ENDPOINT_TYPE_VALUES.contains(&held.as_str())))
    };
    let edge = super::EDGE_ENDPOINT_TYPE;
    let private = super::PRIVATE_ENDPOINT_TYPE;
    if serves(held, edge) && serves(now, private) {
        return Some((edge, private));
    }
    if serves(held, private) && serves(now, edge) {
        return Some((private, edge));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{EDGE_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE, REGIONAL_ENDPOINT_TYPE};

    /// One `types` set, as a stored configuration carries it.
    fn types(entries: &[&str]) -> Vec<String> {
        entries.iter().map(ToString::to_string).collect()
    }

    /// RULE: an API moves between the edge-optimized and the regional endpoint type and between
    /// the regional and the private one, but never straight between the edge-optimized and the
    /// private one; the move it cannot make is named `(from, to)` by the type the API is served
    /// at and the type the write leaves behind.
    ///
    /// The rows span what the rule generalises over: every ordered pair of the three endpoint
    /// types the member offers (`EndpointConfiguration$types`: `EDGE`, `PRIVATE`, `REGIONAL`), a
    /// write that leaves the type the API already has, sets naming several types, and the sets
    /// naming no endpoint type at all — which stand for the type a created API defaults to on
    /// either side of the move.
    #[test]
    fn only_the_move_between_the_edge_and_the_private_endpoint_is_named() {
        // (case, the types held, the types the write leaves, the move named)
        type Row<'a> = (
            &'a str,
            &'a [&'a str],
            &'a [&'a str],
            Option<(&'a str, &'a str)>,
        );
        let rows: &[Row<'_>] = &[
            (
                "edge-optimized to regional",
                &[EDGE_ENDPOINT_TYPE],
                &[REGIONAL_ENDPOINT_TYPE],
                None,
            ),
            (
                "regional to edge-optimized",
                &[REGIONAL_ENDPOINT_TYPE],
                &[EDGE_ENDPOINT_TYPE],
                None,
            ),
            (
                "regional to private",
                &[REGIONAL_ENDPOINT_TYPE],
                &[PRIVATE_ENDPOINT_TYPE],
                None,
            ),
            (
                "private to regional",
                &[PRIVATE_ENDPOINT_TYPE],
                &[REGIONAL_ENDPOINT_TYPE],
                None,
            ),
            (
                "private to edge-optimized",
                &[PRIVATE_ENDPOINT_TYPE],
                &[EDGE_ENDPOINT_TYPE],
                Some((PRIVATE_ENDPOINT_TYPE, EDGE_ENDPOINT_TYPE)),
            ),
            (
                "edge-optimized to private",
                &[EDGE_ENDPOINT_TYPE],
                &[PRIVATE_ENDPOINT_TYPE],
                Some((EDGE_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE)),
            ),
            (
                "edge-optimized left as it was",
                &[EDGE_ENDPOINT_TYPE],
                &[EDGE_ENDPOINT_TYPE],
                None,
            ),
            (
                "regional left as it was",
                &[REGIONAL_ENDPOINT_TYPE],
                &[REGIONAL_ENDPOINT_TYPE],
                None,
            ),
            (
                "private left as it was",
                &[PRIVATE_ENDPOINT_TYPE],
                &[PRIVATE_ENDPOINT_TYPE],
                None,
            ),
            (
                "the private type named beside the one the api is served at",
                &[EDGE_ENDPOINT_TYPE],
                &[EDGE_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE],
                Some((EDGE_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE)),
            ),
            (
                "the regional type named beside the one the api is served at",
                &[EDGE_ENDPOINT_TYPE],
                &[EDGE_ENDPOINT_TYPE, REGIONAL_ENDPOINT_TYPE],
                None,
            ),
            (
                "an api served at two endpoint types, left at one of them",
                &[REGIONAL_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE],
                &[PRIVATE_ENDPOINT_TYPE],
                None,
            ),
            (
                "an api served at the private type beside the regional one, moved to the \
                 edge-optimized one",
                &[REGIONAL_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE],
                &[EDGE_ENDPOINT_TYPE],
                Some((PRIVATE_ENDPOINT_TYPE, EDGE_ENDPOINT_TYPE)),
            ),
            (
                "a private api whose endpoint types were emptied, so it is left at the default",
                &[PRIVATE_ENDPOINT_TYPE],
                &[],
                Some((PRIVATE_ENDPOINT_TYPE, EDGE_ENDPOINT_TYPE)),
            ),
            (
                "an api served at no endpoint type at all, moved to the private one",
                &[],
                &[PRIVATE_ENDPOINT_TYPE],
                Some((EDGE_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE)),
            ),
            (
                "an api served at no endpoint type at all, moved to the regional one",
                &[],
                &[REGIONAL_ENDPOINT_TYPE],
                None,
            ),
        ];
        for (case, held, now, named) in rows {
            let answered = migrates_between_edge_and_private(&types(held), &types(now));
            assert_eq!(
                answered, *named,
                "case {case:?}: expected the move {named:?}, got {answered:?}"
            );
        }
    }
}
