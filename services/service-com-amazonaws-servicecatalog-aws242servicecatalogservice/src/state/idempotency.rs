// SPDX-License-Identifier: CC0-1.0

//! What an idempotency token of this service is remembered WITH, and what a token already
//! spent answers a later request.
//!
//! Every create and every execute of this service takes an `@idempotencyToken`: "if multiple
//! requests differ only by the idempotency token, the same response is returned for each
//! repeated request". So a token keys a REQUEST, not merely a resource — two requests that
//! carry one token and differ in anything else are not the same request, and the second is
//! neither served nor silently answered with the first one's resource: it is refused as a bad
//! parameter ([`TOKEN_PARAMETER_MISMATCH`]), because the caller asked for something other than
//! what that token already stands for.
//!
//! The store therefore remembers, beside each spent token, a FINGERPRINT of the parameters the
//! request carried ([`TokenedRequest`], [`request_fingerprint`]) and answers the three cases in
//! one place ([`TokenedCreate`]): an unseen token is a fresh request, a token whose fingerprint
//! matches replays what it minted, and a token whose fingerprint differs is the mismatch above.
//! A token whose resource is no longer stored is a fresh request again, exactly as it was
//! before any fingerprint was kept: the window it was spent in is over once what it minted is
//! gone.
//!
//! A fingerprint is a DIGEST rather than a copy of the request: the store keeps one per live
//! resource, and a request's members run to thousands of characters each, so what is kept per
//! token is a fixed-width value and not the body that was served.
//!
//! ONE operation's token is not a replay key at all: `UpdateProvisionedProductProperties`
//! requires its token to be unused for the provisioned product it names, and REFUSES a repeat
//! ([`PROPERTIES_TOKEN_ALREADY_SPENT`]) rather than answering the record it opened — so nothing
//! of the request it was spent on has to be recognised, and the store keeps the record id
//! alone for it (this service's state struct answers
//! `provisioned_product_properties_token_spent` from it).

use std::collections::HashMap;

/// The sentence every operation of this service that takes an idempotency token refuses a
/// token already spent on DIFFERENT parameters with.
///
/// All fixed text: it names neither the token nor the member that differed, so two operations
/// cannot refuse the same request two ways. Shared by every such operation.
pub const TOKEN_PARAMETER_MISMATCH: &str =
    "Specified client token was used with different request parameters within the idempotency \
     window";

/// The sentence `UpdateProvisionedProductProperties` refuses a token already spent on a
/// property update of the SAME provisioned product with, whatever parameters the later request
/// carries.
///
/// That operation's token is not a replay key but a uniqueness requirement per provisioned
/// product: RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, check
/// `servicecatalog.update-provisioned-product-properties-reused-token-rejected`), where the
/// repeat of an accepted update is refused rather than answered with the record it opened. All
/// fixed text: it names neither the token nor the provisioned product, and it is what the
/// caller is told to do about it.
pub const PROPERTIES_TOKEN_ALREADY_SPENT: &str =
    "Idempotency token has been used before for this provisioned product. Please specify a new \
     token";

/// One spent idempotency token: what the request that spent it minted, and a fingerprint of
/// the parameters that request carried.
#[derive(Debug, Clone)]
pub struct TokenedRequest {
    /// The id of what that request minted — the resource, the record or the token a later
    /// repeat is answered with.
    pub id: String,
    /// [`request_fingerprint`] of the parameters that request carried, which is what makes a
    /// later request carrying the same token the SAME request or a different one.
    pub fingerprint: String,
}

/// What a request carrying an idempotency token is, once the store has been asked about that
/// token.
#[derive(Debug)]
pub enum TokenedCreate<R> {
    /// A token nothing is remembered for — or one whose resource is no longer stored, which
    /// is no longer a replay: the request is served as a fresh one.
    Fresh,
    /// The SAME request again: the token is remembered with these very parameters, so what it
    /// minted is what this repeat is answered with.
    Replayed(R),
    /// The same token with other parameters, which is a different request: refused with
    /// [`TOKEN_PARAMETER_MISMATCH`], and nothing is stored.
    Mismatched,
}

/// The parameters of one request as the one bounded value a spent token is remembered beside:
/// a digest over the named members, so the store holds a fixed-width value per token rather
/// than a copy of every request body it has served.
///
/// `members` are the request's parameters as `(member name, rendered value)` pairs — every
/// member that is part of the request EXCEPT the token itself, since "differ only by the
/// idempotency token" is exactly what makes a repeat a repeat. The caller renders each value,
/// so a member holding a MAP is written in one stable order ([`rendered_map`]) rather than in
/// the order a codec happened to build it, and a member holding a LIST keeps the request's own
/// order ([`rendered_list`]), which is part of that value.
///
/// The mixing is the fleet's one stable derivation (`service_common::stable_hex_id`, SHA-256
/// over NUL-separated parts), so a member's name cannot be read as another member's value and
/// the digest does not change between builds. It is an OPAQUE value: nothing authenticates on
/// it.
#[must_use]
pub fn request_fingerprint(members: &[(&str, &str)]) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(members.len() * 2);
    for (name, value) in members {
        parts.push(name);
        parts.push(value);
    }
    ::service_common::stable_hex_id(&parts)
}

/// A MAP member of a request as one rendered value, in KEY order: the order the wire carried
/// the entries in, and the order the built map iterates them in, are no part of the value, so
/// two serializations of one map render alike.
///
/// Each entry states its key, its value's length and its value, so no two different entry sets
/// can render into the same string.
#[must_use]
pub fn rendered_map<'e>(entries: impl IntoIterator<Item = (&'e str, &'e str)>) -> String {
    let mut sorted: Vec<(&str, &str)> = entries.into_iter().collect();
    sorted.sort_unstable();
    let mut rendered = String::new();
    for (key, value) in sorted {
        rendered.push_str(&format!("{key}={}:{value};", value.len()));
    }
    rendered
}

/// A LIST member of a request as one rendered value, in the request's OWN order, which is part
/// of that value. Each element states its length, for the reason [`rendered_map`] states one.
#[must_use]
pub fn rendered_list<'e>(elements: impl IntoIterator<Item = &'e str>) -> String {
    let mut rendered = String::new();
    for element in elements {
        rendered.push_str(&format!("{}:{element};", element.len()));
    }
    rendered
}

/// A LIST of PAIRS a request carries — its `Tags`, its provisioning parameters — as one
/// rendered value, in the request's own order and with both halves of each pair stating their
/// length, so no two different pair lists render alike.
#[must_use]
pub fn rendered_pairs<'e>(pairs: impl IntoIterator<Item = (&'e str, &'e str)>) -> String {
    let mut rendered = String::new();
    for (left, right) in pairs {
        rendered.push_str(&format!("{}:{left}={}:{right};", left.len(), right.len()));
    }
    rendered
}

/// What the request carrying `token` and the parameters `fingerprint` renders is, against the
/// tokens `remembered` and the resource `resource` resolves a remembered id to.
///
/// The ONE place the three cases are decided, so no two operations of this service disagree
/// about what a spent token answers.
pub(super) fn tokened_create<R>(
    remembered: &HashMap<String, TokenedRequest>,
    token: &str,
    fingerprint: &str,
    resource: impl FnOnce(&str) -> Option<R>,
) -> TokenedCreate<R> {
    let Some(spent) = remembered.get(token) else {
        return TokenedCreate::Fresh;
    };
    // The resource is resolved FIRST: a token whose resource is gone is spent on nothing, so
    // it is a fresh request whatever parameters it carries — the same rule that made such a
    // token a fresh create before any fingerprint was kept.
    match resource(&spent.id) {
        None => TokenedCreate::Fresh,
        Some(resolved) if spent.fingerprint == fingerprint => TokenedCreate::Replayed(resolved),
        Some(_) => TokenedCreate::Mismatched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the fingerprint table: the members a request carried, and whether its
    /// fingerprint must match the first row's.
    struct FingerprintRow {
        case: &'static str,
        members: &'static [(&'static str, &'static str)],
        same: bool,
    }

    /// A fingerprint is a value of the parameters alone: the same members render the same
    /// digest, and a change to any one member's name, value or presence renders another.
    #[test]
    fn a_fingerprint_follows_every_parameter() {
        let base: &[(&str, &str)] = &[("Name", "alpha"), ("Description", "stop the instance")];
        let cases = [
            FingerprintRow {
                case: "the same parameters",
                members: &[("Name", "alpha"), ("Description", "stop the instance")],
                same: true,
            },
            FingerprintRow {
                case: "a different value",
                members: &[("Name", "beta"), ("Description", "stop the instance")],
                same: false,
            },
            FingerprintRow {
                case: "a different member name",
                members: &[("Title", "alpha"), ("Description", "stop the instance")],
                same: false,
            },
            FingerprintRow {
                case: "a member left out",
                members: &[("Name", "alpha")],
                same: false,
            },
            FingerprintRow {
                case: "a member added",
                members: &[
                    ("Name", "alpha"),
                    ("Description", "stop the instance"),
                    ("AcceptLanguage", "jp"),
                ],
                same: false,
            },
            FingerprintRow {
                case: "one member's text run into the next",
                members: &[("NameDescription", "alpha"), ("", "stop the instance")],
                same: false,
            },
        ];
        let expected = request_fingerprint(base);
        for row in &cases {
            let actual = request_fingerprint(row.members);
            assert_eq!(
                actual == expected,
                row.same,
                "case {:?}: expected the fingerprint to {} the first request's, got \
                 {actual:?} against {expected:?}",
                row.case,
                if row.same { "match" } else { "differ from" }
            );
        }
    }

    /// A map renders by its entries and not by the order they arrived in; a list renders by
    /// its order, which is part of its value.
    #[test]
    fn a_collection_renders_by_what_it_holds() {
        assert_eq!(
            rendered_map([("b", "two"), ("a", "one")]),
            rendered_map([("a", "one"), ("b", "two")]),
            "a map's entry order is no part of its value"
        );
        assert_ne!(
            rendered_map([("a", "one"), ("b", "two")]),
            rendered_map([("a", "two"), ("b", "one")]),
            "a map's entries are part of its value"
        );
        assert_ne!(
            rendered_list(["one", "two"]),
            rendered_list(["two", "one"]),
            "a list's order is part of its value"
        );
        assert_ne!(
            rendered_list(["ab", "c"]),
            rendered_list(["a", "bc"]),
            "a list's element boundaries are part of its value"
        );
    }

    /// One row of the spent-token table: the token a later request carried, the parameters
    /// it carried with it, whether the resource that token minted is still stored, and the
    /// case the store answers.
    struct SpentTokenRow {
        case: &'static str,
        token: &'static str,
        members: &'static [(&'static str, &'static str)],
        exists: bool,
        want: &'static str,
    }

    /// The three cases a spent token answers, over one remembered request.
    #[test]
    fn a_spent_token_replays_only_the_request_it_was_spent_on() {
        let spent = HashMap::from([(
            "token".to_string(),
            TokenedRequest {
                id: "act-1".to_string(),
                fingerprint: request_fingerprint(&[("Name", "alpha")]),
            },
        )]);
        let cases = [
            SpentTokenRow {
                case: "an unseen token",
                token: "other-token",
                members: &[("Name", "alpha")],
                exists: true,
                want: "Fresh",
            },
            SpentTokenRow {
                case: "the same token and the same parameters",
                token: "token",
                members: &[("Name", "alpha")],
                exists: true,
                want: "Replayed",
            },
            SpentTokenRow {
                case: "the same token and other parameters",
                token: "token",
                members: &[("Name", "beta")],
                exists: true,
                want: "Mismatched",
            },
            SpentTokenRow {
                case: "the same token whose resource is gone",
                token: "token",
                members: &[("Name", "beta")],
                exists: false,
                want: "Fresh",
            },
        ];
        for row in &cases {
            let answered = match tokened_create(
                &spent,
                row.token,
                &request_fingerprint(row.members),
                |id| (row.exists && id == "act-1").then_some("the action"),
            ) {
                TokenedCreate::Fresh => "Fresh",
                TokenedCreate::Replayed(_) => "Replayed",
                TokenedCreate::Mismatched => "Mismatched",
            };
            assert_eq!(
                answered, row.want,
                "case {:?}: expected {}, got {answered}",
                row.case, row.want
            );
        }
    }
}
