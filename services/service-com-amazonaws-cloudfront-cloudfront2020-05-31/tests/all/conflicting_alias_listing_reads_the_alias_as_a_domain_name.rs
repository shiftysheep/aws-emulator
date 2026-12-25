// SPDX-License-Identifier: CC0-1.0

//! THE SHAPE `ListConflictingAliases` reads its `Alias` parameter as, end to end over HTTP.
//!
//! RULE under test: an alternate domain name arrives as a plain string
//! (`smithy_query(query="operation",operation="ListConflictingAliases")`: `Alias` targets
//! `aliasString`, `@required`, `@httpQuery "Alias"`, bounded only by `@length` max 253), so the
//! operation reads it as a DOMAIN NAME before it searches anything: a value that is no domain name
//! — a single label, an empty label, a label carrying whitespace, a label past the 63-character
//! label bound, or nothing at all (RFC 1035, the bounds this crate states for a DNS name) — names
//! no association any CloudFront resource could hold, so it is refused as the alternate domain
//! name parameter this operation will not act on
//! (`InvalidArgument`, HTTP 400, the one fixed sentence this API states that refusal in) rather
//! than answered as a search that found nothing, or — worse — as a search that overlapped the
//! wildcard the account holds over that zone.
//!
//! Every refused row here is read through a distribution whose own alternate domain name is the
//! WILDCARD over the zone the row's value sits in, so the account's records DO overlap the value:
//! what refuses these rows can only be the shape of the value, not the account's control of the
//! name (which [`crate::conflicting_alias_listing_reads_alias_control`] reads instead).
//!
//! The served rows span the shapes the rule must NOT refuse: a name under that wildcard, a label
//! exactly at the 63-character bound, and a wildcard alternate domain name — one of the inputs the
//! operation documents ("If you provide *.example.com as input").
//!
//! The one bound these rows do NOT read is the 253 characters the MODEL declares for the member:
//! that one is a constraint this API publishes for the value, so the request boundary refuses a
//! longer one before any handler sees it, under the code this service answers a value outside a
//! published constraint with (`crate::service::envelope` owns that rule). What is read here is
//! every shape that bound admits.
//!
//! The wire harness, the create helper and the listing request are the crate's own, reused rather
//! than copied ([`crate::refusals_name_the_cause_they_are_about`]).

use crate::distribution_lifecycle::{emulator, Answer};
use crate::refusals_name_the_cause_they_are_about::{
    distribution_holding, list_conflicting_aliases,
};

/// The modelled error this listing declares for an argument it cannot act on.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The one sentence CloudFront refuses an alternate domain name parameter it will not act on with,
/// written out here rather than read off the crate under test: the WORDING is what these rows are
/// held to. The whole sentence is fixed text — it interpolates nothing from the request.
const INVALID_CNAME: &str = "The parameter CNAME contains one or more parameters that are not valid.";

/// The zone the distribution under test holds the wildcard over, so every value a row asks about
/// sits in a zone the account's own records overlap.
const ZONE: &str = "example.com";

/// The longest one label of a domain name may be (RFC 1035), the bound
/// `crate::state::MAX_DOMAIN_LABEL_LEN` states.
const MAX_LABEL: usize = 63;

/// `alias` as a query value: the two characters a row's value carries that may not travel raw in a
/// URI — the `*` of a wildcard alternate domain name and the space of a malformed label.
fn query_value(alias: &str) -> String {
    alias.replace('*', "%2A").replace(' ', "%20")
}

/// The message `answer` states, or the empty string when it states none.
fn stated_message(answer: &Answer) -> String {
    answer
        .root()
        .find_text("Message")
        .unwrap_or_default()
        .to_string()
}

/// RULE: a value that is no domain name is refused — `InvalidArgument`, HTTP 400, under this API's
/// one sentence for an alternate domain name parameter it will not act on — even though the
/// account holds the wildcard that overlaps the zone the value sits in.
#[tokio::test]
async fn an_alias_that_is_no_domain_name_is_refused() {
    let router = emulator();
    let wildcard = distribution_holding(
        &router,
        "alias-shape-wildcard",
        &[&format!("*.{ZONE}")],
    )
    .await;

    let past_the_label_bound = format!("{}.{ZONE}", "a".repeat(MAX_LABEL + 1));
    // (case, the value asked about)
    let refused: Vec<(&str, &str)> = vec![
        ("a single label, which is no domain name", "example"),
        ("no value at all", ""),
        ("a label carrying whitespace, under the wildcard this account holds", "exa mple.example.com"),
        ("an empty label", "www..example.com"),
        (
            "a label one character past the label bound, under that wildcard",
            past_the_label_bound.as_str(),
        ),
        ("a trailing dot and nothing before it", "."),
    ];

    for (case, alias) in refused {
        let answer =
            list_conflicting_aliases(&router, &query_value(alias), &wildcard, None, None).await;
        assert_eq!(
            answer.status, 400,
            "case {case} ({alias:?}): expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            INVALID_ARGUMENT,
            "case {case} ({alias:?}): expected {INVALID_ARGUMENT}, got {:?} with {}",
            answer.error_code(),
            answer.raw
        );
        let message = stated_message(&answer);
        assert_eq!(
            message, INVALID_CNAME,
            "case {case} ({alias:?}): expected {INVALID_CNAME:?}, got {message:?}"
        );
    }
}

/// RULE's other side: a value that IS a domain name, and that the account's records cover, is
/// SERVED — so the shape check refuses nothing a CloudFront resource could hold, including a
/// label exactly at the label bound and a wildcard alternate domain name.
#[tokio::test]
async fn an_alias_of_domain_shape_this_account_covers_is_served() {
    let router = emulator();
    let wildcard = distribution_holding(
        &router,
        "alias-shape-served",
        &[&format!("*.{ZONE}")],
    )
    .await;

    let at_the_label_bound = format!("{}.{ZONE}", "a".repeat(MAX_LABEL));
    let the_wildcard_itself = format!("*.{ZONE}");
    // (case, the value asked about)
    let served: Vec<(&str, &str)> = vec![
        ("a name under the wildcard this account holds", "www.example.com"),
        (
            "a label exactly at the label bound, under that wildcard",
            at_the_label_bound.as_str(),
        ),
        (
            "the wildcard alternate domain name itself, an input this operation documents",
            the_wildcard_itself.as_str(),
        ),
    ];

    for (case, alias) in served {
        let answer =
            list_conflicting_aliases(&router, &query_value(alias), &wildcard, None, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case} ({alias:?}): expected the listing to be served, got {} with {}",
            answer.status, answer.raw
        );
        assert!(
            answer.root().descendant("ConflictingAliasesList").is_some(),
            "case {case} ({alias:?}): a served listing answers with a ConflictingAliasesList: {}",
            answer.raw
        );
    }
}
