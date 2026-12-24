// SPDX-License-Identifier: CC0-1.0

//! WHOSE the identifier IAM assigns a SAML provider is, across the calls that change the
//! provider's TAGS, end to end over the awsQuery wire.
//!
//! RULE under test: an identifier the service assigns a resource belongs to that resource —
//! it is minted once, when the resource is created, and every later read reports the same
//! value in the form its member's type publishes, however the resource is mutated in between.
//! `GetSAMLProvider$SAMLProviderUUID` is "the unique identifier assigned to the SAML
//! provider" (`smithy_query(query="shape", shape="GetSAMLProviderResponse")`), targeting
//! `privateKeyIdType` (len 22..64, pattern `^[A-Z0-9]+$`, `smithy_query(query="shape",
//! shape="privateKeyIdType")`), and a tag write is a mutation OF that provider: it changes
//! the tag set the provider persists and nothing else, so the identifier it is reported
//! beside is the one the create minted.
//!
//! The tag calls are the slice of the mutation surface no other suite holds to this rule:
//! `tests/all/saml_provider_updates.rs` states it for every member `UpdateSAMLProvider`
//! carries (the metadata document, the encryption mode, a key added, removed and rotated),
//! `tests/all/saml_provider_minted_identifiers.rs` for what the identifier is NOT a function
//! of, and `tests/all/saml_provider_deletion.rs` for the one event that does end a
//! provider's identity — its deletion, after which a provider created under the same name is
//! a new record with an identifier of its own.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the
//! HTTP behaviour of a provider that was PERSISTED rather than a handler called directly.
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns, the parameter and tag
//! readers are `tests/all/role_lifecycle.rs`'s, the tag-list builders `tests/all/role_tags.rs`'s
//! and the metadata document `tests/all/saml_providers.rs`'s, so a request is built and read
//! exactly one way across this crate.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: how many tags
//! the provider is created with, which tag calls follow and in what order, whether a call
//! adds a key, overwrites a held key's value, removes some keys or removes them all, and
//! whether the provider ends up carrying tags at all.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param, reported_tags};
use crate::role_tags::{expected_map, tags, with_tag_params};
use crate::saml_providers::{MetadataForm, assert_private_key_id_shape, metadata_document};
use crate::user_lifecycle::{call, element, router};

/// One tag call a row makes, after the provider was created.
#[derive(Debug, Clone)]
enum TagCall {
    /// `TagSAMLProvider` with this list.
    Tag(Vec<(String, String)>),
    /// `UntagSAMLProvider` naming these keys.
    Untag(Vec<String>),
}

/// One row: a provider, the tags it is created with, the tag calls made on it, and the tag
/// set every later read must then report.
#[derive(Debug)]
struct StabilityCase {
    /// `Name` — pattern `^[\w._-]+$` (`CreateSAMLProvider$Name`).
    name: &'static str,
    /// The tags the create carries.
    initial: Vec<(String, String)>,
    /// The calls made on the provider, in order.
    calls: Vec<TagCall>,
    /// The tag set a read must report afterwards.
    expected: Vec<(String, String)>,
}

/// The table: a provider tagged for the first time, one whose held key is overwritten, one
/// whose keys are removed one at a time, one stripped of every tag, and one tagged and
/// untagged in sequence.
fn stability_cases() -> Vec<StabilityCase> {
    vec![
        StabilityCase {
            name: "TaggedFirstTime",
            initial: Vec::new(),
            calls: vec![TagCall::Tag(tags(&[("team", "identity")]))],
            expected: tags(&[("team", "identity")]),
        },
        StabilityCase {
            name: "HeldKeyOverwritten",
            initial: tags(&[("team", "identity"), ("tier", "one")]),
            calls: vec![TagCall::Tag(tags(&[("tier", "two")]))],
            expected: tags(&[("team", "identity"), ("tier", "two")]),
        },
        StabilityCase {
            name: "SomeKeysRemoved",
            initial: tags(&[("a", "1"), ("b", "2"), ("c", "3")]),
            calls: vec![TagCall::Untag(vec!["b".to_string()])],
            expected: tags(&[("a", "1"), ("c", "3")]),
        },
        StabilityCase {
            name: "EveryTagRemoved",
            initial: tags(&[("only", "one")]),
            calls: vec![TagCall::Untag(vec!["only".to_string()])],
            expected: Vec::new(),
        },
        StabilityCase {
            name: "Tagged_then-untagged.9",
            initial: tags(&[("kept", "yes")]),
            calls: vec![
                TagCall::Tag(tags(&[("dropped", "soon"), ("kept", "still")])),
                TagCall::Untag(vec!["dropped".to_string()]),
            ],
            expected: tags(&[("kept", "still")]),
        },
    ]
}

/// Create the row's provider, answering the ARN it is held under.
async fn create_provider(router: &MultiServiceRouter, case: &StabilityCase) -> String {
    let document = metadata_document(MetadataForm::Entity, "https://idp.example.com/saml", None);
    let params = with_tag_params(
        vec![
            param("Name", case.name),
            param("SAMLMetadataDocument", &document),
        ],
        &case.initial,
    );
    let (status, body) = call(router, "CreateSAMLProvider", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: the fixture provider must be created, got {status}: {body}",
        case.name
    );
    element(&body, "SAMLProviderArn")
}

/// The identifier and the tag set `GetSAMLProvider` reports for `arn`.
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> (String, BTreeMap<String, String>) {
    let (status, body) = call(router, "GetSAMLProvider", &[("SAMLProviderArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSAMLProvider must report the held provider, got {status}: {body}"
    );
    (element(&body, "SAMLProviderUUID"), reported_tags(&body))
}

/// Make one tag call, which must be served.
async fn apply(router: &MultiServiceRouter, case: &str, arn: &str, tag_call: &TagCall) {
    let (operation, params) = match tag_call {
        TagCall::Tag(list) => (
            "TagSAMLProvider",
            with_tag_params(vec![param("SAMLProviderArn", arn)], list),
        ),
        TagCall::Untag(keys) => {
            let mut params = vec![param("SAMLProviderArn", arn)];
            for (index, key) in keys.iter().enumerate() {
                params.push(param(&format!("TagKeys.member.{}", index + 1), key));
            }
            ("UntagSAMLProvider", params)
        }
    };
    let (status, body) = call(router, operation, &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be served, got {status}: {body}"
    );
}

/// RULE: a tag write changes the provider's tag set and leaves the identifier IAM assigned
/// the provider where it was — in the form its member's type publishes, and its own, so no
/// two providers in one account are reported under one identifier.
#[tokio::test]
async fn a_tag_write_leaves_the_providers_assigned_identifier_where_it_was() {
    let router = router();
    // Every identifier this suite observes, named by the row it came from, so a collision
    // between two of them names both sides.
    let mut minted: Vec<(&str, String)> = Vec::new();

    for case in stability_cases() {
        let arn = create_provider(&router, &case).await;
        let (before, initial_tags) = reported(&router, case.name, &arn).await;
        assert_private_key_id_shape(case.name, "SAMLProviderUUID", &before);
        assert_eq!(
            initial_tags,
            expected_map(&case.initial),
            "case {:?}: the create must persist the tags it carried, got {initial_tags:?}",
            case.name
        );

        for tag_call in &case.calls {
            apply(&router, case.name, &arn, tag_call).await;

            // After EVERY call, not only the last: the identifier is the provider's for the
            // whole sequence, so a call that moved it would be caught where it moved it.
            let (after, _) = reported(&router, case.name, &arn).await;
            assert_eq!(
                after, before,
                "case {:?}: {tag_call:?} must leave the assigned identifier where it was, got \
                 {after:?} after {before:?}",
                case.name
            );
        }

        let (after, final_tags) = reported(&router, case.name, &arn).await;
        assert_eq!(
            final_tags,
            expected_map(&case.expected),
            "case {:?}: the read must report the tag set the calls left, got {final_tags:?}",
            case.name
        );
        assert_eq!(
            after, before,
            "case {:?}: the whole sequence must leave the assigned identifier where it was, \
             got {after:?} after {before:?}",
            case.name
        );
        assert_private_key_id_shape(case.name, "SAMLProviderUUID", &after);
        minted.push((case.name, after));
    }

    for (position, (case, value)) in minted.iter().enumerate() {
        for (other_case, other) in minted.iter().skip(position + 1) {
            assert_ne!(
                value, other,
                "case {case:?} against {other_case:?}: every provider's assigned identifier \
                 must be its own, got {value:?} twice"
            );
        }
    }
}
