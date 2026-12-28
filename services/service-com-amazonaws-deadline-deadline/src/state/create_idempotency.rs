// SPDX-License-Identifier: CC0-1.0

//! ONE reading of "is this a retry, or a token spent again on another request?" for every
//! CREATE of this service whose `clientToken` is `@idempotencyToken`.
//!
//! `clientToken` is "the unique token which the server uses to recognize retries of the same
//! request", so it identifies ONE request and not merely one resource: a call presenting a
//! token already spent is a retry exactly when it carries the same parameters, and the
//! service answers it with the resource the first call made. The same token carrying ANY
//! other parameter is a retry of nothing — a payload edited inside a retry loop, a template
//! rendered twice under one token — so the second create is refused with the modelled
//! `ValidationException` ([`super::client_token_reused`]) rather than being answered with the
//! first call's resource, which is not the resource that request asked for.
//!
//! The parameters a token was spent on are remembered beside it as a digest
//! ([`super::request_fingerprint`]), so what one remembered token costs the store is the same
//! however large the request was. The updates of this service read the very same record
//! through [`super::ComAmazonawsDeadlineDeadlineState::remembered_request`]; this module is
//! that reading for the creates, so a create and an update cannot drift on it.

use ::std::collections::{BTreeMap, HashMap};

use super::{
    idempotency_key, request_fingerprint, ComAmazonawsDeadlineDeadlineState, TokenReplay,
};

/// What the `clientToken` of a create means for the request presenting it now, read once
/// against the store and carried through the handler: the verdict, and what has to be
/// remembered if the create goes ahead.
#[derive(Debug, Clone)]
pub struct CreateToken {
    /// The record this token is kept under, scoped to the operation and the parent resource
    /// ([`idempotency_key`]); `None` for a request that presented no token at all, which
    /// claims to be a retry of nothing.
    key: Option<String>,
    /// The digest of the parameters THIS request carries.
    fingerprint: String,
    /// What the record says about the token this request presented.
    replay: TokenReplay,
}

impl CreateToken {
    /// Read the store's record of `client_token` for a create of `operation` under `parent`,
    /// against the `parameters` the request carries.
    ///
    /// `parameters` is whatever the request carries BESIDE the token itself — the members
    /// that decide which resource is made — fingerprinted by value
    /// ([`request_fingerprint`]). Hand it no hash map directly: a map's own iteration has no
    /// order, so a map member travels through [`ordered_entries`] and an honest retry cannot
    /// be read as another request.
    #[must_use]
    pub fn read(
        store: &ComAmazonawsDeadlineDeadlineState,
        operation: &str,
        parent: &str,
        client_token: Option<&str>,
        parameters: &impl ::std::fmt::Debug,
    ) -> Self {
        let key = client_token.map(|token| idempotency_key(operation, parent, token));
        let fingerprint = request_fingerprint(parameters);
        let replay = key.as_deref().map_or(TokenReplay::Unspent, |key| {
            store.remembered_request(key, &fingerprint)
        });
        Self {
            key,
            fingerprint,
            replay,
        }
    }

    /// The resource an EARLIER call under this very request made, which is what this call is
    /// answered with: `None` unless the token was spent on a request carrying exactly these
    /// parameters.
    ///
    /// Whether that resource is still held is the caller's question to ask of the store: a
    /// token whose resource has since been deleted names nothing to answer with, so the
    /// create goes ahead.
    #[must_use]
    pub fn retried_resource(&self) -> Option<&str> {
        match &self.replay {
            TokenReplay::SameRequest(resource_id) => Some(resource_id.as_str()),
            TokenReplay::Unspent | TokenReplay::OtherRequest => None,
        }
    }

    /// Whether this token was already spent on a DIFFERENT request, which is no retry at all
    /// and is refused with [`super::client_token_reused`].
    #[must_use]
    pub fn spent_on_another_request(&self) -> bool {
        self.replay == TokenReplay::OtherRequest
    }

    /// Remember that this request made `resource_id`, so a later call presenting the token is
    /// answered with that resource and a call presenting it with other parameters is refused.
    ///
    /// Does nothing for a request that presented no token: there is no retry to recognize.
    pub fn remember(&self, store: &mut ComAmazonawsDeadlineDeadlineState, resource_id: &str) {
        if let Some(key) = &self.key {
            store.remember_request(key.clone(), resource_id, &self.fingerprint);
        }
    }
}

/// A map member's entries taken in KEY order, for a request fingerprinted with one.
///
/// A hash map has no order of its own, so two equal maps can print differently and an honest
/// retry would be read as another request; the entries are compared as a `BTreeMap` instead,
/// which is the form [`request_fingerprint`] states for a map.
#[must_use]
pub fn ordered_entries<V>(map: Option<&HashMap<String, V>>) -> Option<BTreeMap<&str, &V>> {
    map.map(|entries| {
        entries
            .iter()
            .map(|(key, value)| (key.as_str(), value))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store with nothing in it, which is what a token is first read against.
    fn store() -> ComAmazonawsDeadlineDeadlineState {
        ComAmazonawsDeadlineDeadlineState::default()
    }

    /// One row of the table below: the case, the parameters the later call carries, and the
    /// resource the record names for it (`None` where it is no retry).
    type Row = (&'static str, (&'static str, i32, Option<&'static str>), Option<&'static str>);

    /// RULE: a token presented again with the SAME parameters is the retry it claims to be and
    /// names the resource the first call made; the same token presented with ANY other
    /// parameter is a reuse; and a token nothing has spent is neither.
    ///
    /// The rows differ along WHICH parameter moved — none, one value, an added member, a
    /// reordered map (which is the same request), and a different parent resource — because
    /// the rule generalises over the parameters and not over any one member.
    #[test]
    fn a_token_is_a_retry_only_of_the_request_it_was_spent_on() {
        let mut store = store();
        let spent_on = ("alpha", 1_i32, Some("LINUX"));
        let first = CreateToken::read(&store, "CreateThing", "farm-1", Some("token"), &spent_on);
        assert!(
            first.retried_resource().is_none() && !first.spent_on_another_request(),
            "expected an unspent token to be neither a retry nor a reuse, got {first:?}"
        );
        first.remember(&mut store, "thing-1");

        let rows: &[Row] = &[
            ("the same request", ("alpha", 1, Some("LINUX")), Some("thing-1")),
            ("another display name", ("beta", 1, Some("LINUX")), None),
            ("another number", ("alpha", 2, Some("LINUX")), None),
            ("another enum value", ("alpha", 1, Some("WINDOWS")), None),
            ("a member left out", ("alpha", 1, None), None),
        ];
        for (case, parameters, want) in rows {
            let replay = CreateToken::read(&store, "CreateThing", "farm-1", Some("token"), parameters);
            assert_eq!(
                replay.retried_resource(),
                *want,
                "case {case:?}: expected {want:?}, got {replay:?}"
            );
            assert_eq!(
                replay.spent_on_another_request(),
                want.is_none(),
                "case {case:?}: expected a reuse exactly where it is no retry, got {replay:?}"
            );
        }

        // The record is scoped to the operation and the parent, so the same token spent under
        // another parent or on another operation is a token nothing has spent yet.
        for (case, operation, parent) in [
            ("another parent resource", "CreateThing", "farm-2"),
            ("another operation", "CreateOther", "farm-1"),
        ] {
            let elsewhere = CreateToken::read(&store, operation, parent, Some("token"), &spent_on);
            assert!(
                elsewhere.retried_resource().is_none() && !elsewhere.spent_on_another_request(),
                "case {case:?}: expected an unspent token, got {elsewhere:?}"
            );
        }

        // A request that presents no token claims to be a retry of nothing, and remembers
        // nothing either.
        let untokened = CreateToken::read(&store, "CreateThing", "farm-1", None, &spent_on);
        assert!(
            untokened.retried_resource().is_none() && !untokened.spent_on_another_request(),
            "expected a request with no token to be neither a retry nor a reuse, got \
             {untokened:?}"
        );
        untokened.remember(&mut store, "thing-2");
        let after = CreateToken::read(&store, "CreateThing", "farm-1", Some("token"), &spent_on);
        assert_eq!(
            after.retried_resource(),
            Some("thing-1"),
            "expected the record to be left as the first call wrote it, got {after:?}"
        );
    }

    /// RULE: a map member fingerprints by its ENTRIES and not by the order one hash map
    /// happened to iterate them in, so a retry carrying the same tags is a retry.
    #[test]
    fn a_map_member_fingerprints_by_its_entries() {
        let mut store = store();
        let one: HashMap<String, String> = [("a", "1"), ("b", "2"), ("c", "3")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let other: HashMap<String, String> = [("c", "3"), ("a", "1"), ("b", "2")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let changed: HashMap<String, String> = [("a", "1"), ("b", "2"), ("c", "4")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();

        let first = CreateToken::read(
            &store,
            "CreateThing",
            "farm-1",
            Some("token"),
            &ordered_entries(Some(&one)),
        );
        first.remember(&mut store, "thing-1");

        // (case, the map the later call carries, what the record makes of it)
        let rows: &[(&str, &HashMap<String, String>, Option<&str>)] = &[
            ("the same entries in another order", &other, Some("thing-1")),
            ("an entry with another value", &changed, None),
        ];
        for (case, map, want) in rows {
            let replay = CreateToken::read(
                &store,
                "CreateThing",
                "farm-1",
                Some("token"),
                &ordered_entries(Some(*map)),
            );
            assert_eq!(
                replay.retried_resource(),
                *want,
                "case {case:?}: expected {want:?}, got {replay:?}"
            );
        }
    }
}
