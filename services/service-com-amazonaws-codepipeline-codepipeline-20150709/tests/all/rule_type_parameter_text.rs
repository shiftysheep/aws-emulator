// SPDX-License-Identifier: CC0-1.0

//! The TEXT `ListRuleTypes` publishes for each configuration parameter of each published rule
//! type, over the wire the service actually speaks: `awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListRuleTypes`.
//!
//! The rule under test: `RuleConfigurationProperty$description` ("[t]he description of the
//! action configuration property that is displayed to users") carries the CATALOG's own text
//! for that one parameter — the explanation its provider documents, where it documents one,
//! and the field's label alone where the provider documents nothing beyond the label — and
//! never a string composed in this emulator by reading the parameter's name as words. A
//! parameter its provider explains therefore comes back with that explanation and NOT with its
//! own name spelled out, which is the whole difference between a catalog a client can render a
//! form and a validation message from and one that repeats what the client already holds.
//!
//! The text is fixed catalog content: a rule type is service-owned and the same in every
//! account and Region, so nothing in it is filled in from the request — which is why each row
//! is read back under several reads and must come back character for character the same.
//!
//! The catalog rows themselves are `published_rule_type_detail`'s one written-out table (that
//! suite holds the per-entry values; see `published_rule_type_publication`), so this suite
//! states no second copy of them: it classifies each row there as an explanation, a label, or
//! text no read of the published catalog available here establishes, and holds the service to
//! the law above over those classifications. Every assertion goes through the router, so
//! nothing here can pass by reading a handler's internals.

use std::collections::BTreeMap;

use serde_json::json;

use crate::pipeline_lifecycle::Emulator;
use crate::published_rule_type_detail::{
    page, reported_properties, PublishedText, PUBLISHED_CATALOG,
};

/// `RuleConfigurationProperty$description`'s modelled bound (`@length(min: 1, max: 160)`),
/// which every published string stays inside.
const DESCRIPTION_LENGTH: std::ops::RangeInclusive<usize> = 1..=160;

/// The field's DISPLAY TEXT: the parameter's own name read as words (`ServiceRoleArnOverride`
/// as "Service Role Arn Override"), which is what a description composed from the name rather
/// than taken from the catalog looks like.
///
/// A word opens where a capital follows a small letter, so a name carrying an acronym
/// (`ARN`, `URL`) keeps it whole rather than being spelled out letter by letter.
fn display_text(name: &str) -> String {
    let mut words = String::new();
    let mut previous_was_small = false;
    for character in name.chars() {
        if character.is_uppercase() && previous_was_small {
            words.push(' ');
        }
        previous_was_small = character.is_lowercase();
        words.push(character);
    }
    words
}

#[tokio::test]
async fn the_text_of_each_parameter_is_the_catalogs_own() {
    let emulator = Emulator::new();
    // What the first read published for each (provider, parameter), so a later read that
    // publishes anything else for one fails here: the text is the catalog's, so no part of it
    // is filled in from the request — and this is what holds the rows whose text is not
    // established elsewhere to being fixed catalog content too.
    let mut first_read: BTreeMap<(&str, &str), String> = BTreeMap::new();

    // The reads differ in the Region the call is signed for, its partition and which of the
    // two filters narrow it: the catalog is the service's own, so every one of them publishes
    // the same text for the same parameter.
    for (read, region, body) in [
        ("unfiltered", "us-east-1", json!({})),
        ("the one owner", "eu-west-1", json!({"ruleOwnerFilter": "AWS"})),
        (
            "a Region filter of another partition",
            "cn-northwest-1",
            json!({"regionFilter": "cn-northwest-1"}),
        ),
    ] {
        let listed = page(&emulator, region, &body).await;
        assert_eq!(
            listed.len(),
            PUBLISHED_CATALOG.len(),
            "read {read:?}: the page reports the published catalog, got {listed:?}"
        );
        for (position, case) in PUBLISHED_CATALOG.iter().enumerate() {
            let entry = &listed[position];
            let reported = reported_properties(entry);
            assert_eq!(
                reported.len(),
                case.properties.len(),
                "read {read:?} at position {position}: unexpected property count, got {entry}"
            );
            for (property, declared) in reported.iter().zip(case.properties) {
                let published = property["description"].as_str().unwrap_or_else(|| {
                    panic!("case {declared:?}: a description is published, got {property}")
                });
                let length = published.chars().count();
                assert!(
                    DESCRIPTION_LENGTH.contains(&length),
                    "case {declared:?} read {read:?}: the published text is within \
                     RuleConfigurationProperty$description's modelled length, got {length}"
                );
                let as_words = display_text(declared.name);
                let published = published.to_string();
                match first_read.entry((case.provider, declared.name)) {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(published.clone());
                    }
                    std::collections::btree_map::Entry::Occupied(slot) => assert_eq!(
                        &published,
                        slot.get(),
                        "case {declared:?} read {read:?}: the catalog publishes the same text \
                         for a parameter however it is read"
                    ),
                }
                match declared.text {
                    // The defect this suite pins: a parameter whose provider explains it
                    // published with its own name read as words instead of that explanation.
                    PublishedText::Explanation => assert_ne!(
                        published, as_words,
                        "case {declared:?} read {read:?}: an explained parameter publishes the \
                         provider's explanation, not the field's display text {as_words:?}"
                    ),
                    // And where the provider documents nothing beyond the field, the label is
                    // what the catalog publishes — so the law is not "never a label", it is
                    // "never text composed here".
                    PublishedText::Label => assert_eq!(
                        published, as_words,
                        "case {declared:?} read {read:?}: a parameter the provider documents no \
                         further than its field publishes the label {as_words:?}"
                    ),
                    // No read of the published catalog available here states this parameter's
                    // text, so beyond the modelled length and the stability check above it is
                    // held to nothing, rather than to a string composed in this repository.
                    PublishedText::Unestablished => {}
                }
            }
        }
    }
}
