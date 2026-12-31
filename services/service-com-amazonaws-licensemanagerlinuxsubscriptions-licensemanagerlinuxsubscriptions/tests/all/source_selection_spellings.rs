// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about `ListRegisteredSubscriptionProviders`: the list a pagination
//! cursor belongs to is the SELECTION the request means, and a request naming no
//! `SubscriptionProviderSources` means the selection "every source", so it is one more
//! spelling of the selection a request can also name outright.
//!
//! What a walk under each of those spellings does is driven over the wire by
//! [`crate::page_cursors_are_only_what_the_listing_minted`], which crosses every spelling of
//! one selection on all three paged lists of this service; this suite reads the two halves
//! that one does not:
//!
//! * the PAGE each spelling reports — every registration, so folding "no source named" into
//!   the sources it stands for cannot narrow the list it selects;
//! * the RENDERING the cursor's list identity is built from — the empty spelling renders as
//!   the domain it stands for, any two spellings of one SET render alike, and two different
//!   selections of sources still render apart, which is the half the model's current
//!   one-value domain cannot show over the wire.
//!
//! The spellings are built from the crate's statement of the `SubscriptionProviderSource`
//! value set (`smithy_query(query="shape",shape="SubscriptionProviderSource")`) rather than
//! from a literal copied here, so they stay the spellings of the WHOLE domain however the
//! model's domain grows.

use serde_json::{json, Value};

use crate::harness::{harness, list_providers, seed_provider, Harness, Reply};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::ops::types::SUBSCRIPTION_PROVIDER_SOURCE_VALUES;
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::{
    provider_id, source_filter_signature,
};

/// The Region the seeded registrations' secrets live in — the Region every harness request
/// is signed for, which is the Region a registration's ARN names.
const REGION: &str = "us-west-2";

/// How many registrations the listings below report: more than one, so a selection that
/// narrowed the list would be visible.
const REGISTRATIONS: usize = 3;

/// An emulator holding [`REGISTRATIONS`] registrations, and their ARNs in the order the list
/// reports them (the store's key order).
fn seeded() -> (Harness, Vec<String>) {
    let h = harness();
    let mut arns: Vec<String> = (0..REGISTRATIONS)
        .map(|index| {
            seed_provider(
                &h,
                &provider_id(0x5000 + index as u64),
                &format!("arn:aws:secretsmanager:{REGION}:000000000000:secret:rhel-{index}"),
                &[],
            )
        })
        .collect();
    arns.sort();
    (h, arns)
}

/// The `SubscriptionProviderArn`s a 200 page reports.
fn reported(reply: &Reply, case: &str) -> Vec<String> {
    let body = reply.ok(case);
    body.get("RegisteredSubscriptionProviders")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no RegisteredSubscriptionProviders in {body:?}"))
        .iter()
        .map(|entry| {
            entry
                .get("SubscriptionProviderArn")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no SubscriptionProviderArn in {entry:?}"))
                .to_string()
        })
        .collect()
}

/// The `SubscriptionProviderSource` domain, as the crate states it.
fn domain() -> Vec<String> {
    SUBSCRIPTION_PROVIDER_SOURCE_VALUES
        .iter()
        .map(|source| (*source).to_string())
        .collect()
}

/// Every spelling a request has for the selection "every subscription provider source":
/// what the row varies, and the selection members it sends.
fn whole_selection_spellings() -> Vec<(String, Value)> {
    let named = |sources: Vec<String>| json!({ "SubscriptionProviderSources": sources });
    let domain = domain();
    let reversed: Vec<String> = domain.iter().rev().cloned().collect();
    let twice: Vec<String> = domain.iter().chain(domain.iter()).cloned().collect();
    let candidates = vec![
        ("the member absent".to_string(), json!({})),
        ("an empty source list".to_string(), named(Vec::new())),
        (format!("every source named, {domain:?}"), named(domain)),
        (
            format!("every source named in reverse, {reversed:?}"),
            named(reversed),
        ),
        (format!("every source named twice, {twice:?}"), named(twice)),
    ];
    // Two rows sending the IDENTICAL request body would assert nothing about spelling,
    // which is what a one-value domain makes of the reversal: keep one of each spelling.
    let mut spellings: Vec<(String, Value)> = Vec::new();
    for (label, body) in candidates {
        if !spellings.iter().any(|(_, held)| *held == body) {
            spellings.push((label, body));
        }
    }
    spellings
}

#[tokio::test]
async fn every_spelling_of_the_whole_source_selection_reports_every_registration() {
    let (h, arns) = seeded();
    let spellings = whole_selection_spellings();
    assert!(
        spellings.len() >= 3,
        "the rule needs at least three spellings of the whole selection, got {:?}",
        spellings.iter().map(|(label, _)| label).collect::<Vec<_>>()
    );

    for (variation, spelling) in spellings {
        let case = &format!("ListRegisteredSubscriptionProviders with {variation}");
        let reported = reported(&list_providers(&h, &spelling).await, case);
        assert_eq!(
            reported, arns,
            "case {case:?}: expected every registration, {arns:?}, got {reported:?}"
        );
    }
}

/// Two source selections, as a request spells them, and whether they MEAN the same
/// selection — which is what decides whether one's cursor names a position in the other's
/// list.
///
/// The names outside the model's domain are there for the rendering alone: the signature is
/// a function of a set of source names, so the rows that pin two DIFFERENT selections apart
/// need a domain of more than one value, which the boundary refuses on the wire today.
fn rendered_selection_pairs() -> Vec<(&'static str, Vec<String>, Vec<String>, bool)> {
    let one = |values: &[&str]| values.iter().map(|value| (*value).to_string()).collect();
    let domain = domain();
    let reversed: Vec<String> = domain.iter().rev().cloned().collect();
    let twice: Vec<String> = domain.iter().chain(domain.iter()).cloned().collect();
    vec![
        (
            "no source named and the whole domain named",
            Vec::new(),
            domain,
            true,
        ),
        (
            "no source named and the whole domain named in reverse",
            Vec::new(),
            reversed,
            true,
        ),
        (
            "no source named and the whole domain named twice",
            Vec::new(),
            twice,
            true,
        ),
        (
            "one set of sources in two orders",
            one(&["RedHat", "Example"]),
            one(&["Example", "RedHat"]),
            true,
        ),
        (
            "one set of sources with a repeat",
            one(&["Example"]),
            one(&["Example", "Example"]),
            true,
        ),
        (
            "a part of a selection and the whole of it",
            one(&["Example"]),
            one(&["Example", "Other"]),
            false,
        ),
        (
            "two disjoint selections",
            one(&["Example"]),
            one(&["Other"]),
            false,
        ),
        (
            "no source named and one source outside the domain",
            Vec::new(),
            one(&["Other"]),
            false,
        ),
    ]
}

#[test]
fn the_cursor_identity_renders_the_source_selection_and_not_its_spelling() {
    for (variation, one, other, same_selection) in rendered_selection_pairs() {
        let case = &format!("{variation}: {one:?} against {other:?}");
        let rendered_one = source_filter_signature(&one);
        let rendered_other = source_filter_signature(&other);
        if same_selection {
            assert_eq!(
                rendered_one, rendered_other,
                "case {case:?}: one selection must render alike, got {rendered_one:?} and \
                 {rendered_other:?}"
            );
        } else {
            assert_ne!(
                rendered_one, rendered_other,
                "case {case:?}: two selections must render apart, both rendered \
                 {rendered_one:?}"
            );
        }
    }
}
