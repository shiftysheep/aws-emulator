// SPDX-License-Identifier: CC0-1.0

//! WHICH parameter a refusal of the image TAG an identifier LIST entry carries names, and
//! WHEN that refusal is decided, driven end to end over this service's front door.
//!
//! The parent suite states the template and the two validators that speak it; this child
//! module drives the one rule those two agree on for a tag carried as an ENTRY of an
//! identifier list: the value a caller has to fix is the TAG, so the clause names the bare
//! wire member the tag arrived under and the expression this registry admits a tag from,
//! never a step of the walk that found it — no carrier member, no entry position and no
//! `member` segment, none of which is a parameter of this API. The attribution therefore
//! does not move with the position the request happened to carry the offending identifier
//! at, which is what the first test drives.
//!
//! The rule is about the VALUE and not about the state of the registry, so it is decided
//! before a repository or an image is resolved: a request that names a repository nothing
//! answers to AND a tag outside the grammar is answered about the tag
//! ([`the_identifier_tag_is_refused_before_any_repository_or_image_is_looked_up`]). Both
//! validators are driven for that, because a tag the grammar refuses may be refused by the
//! modelled walk ahead of the handler (an empty tag, which is under `ImageTag`'s modelled
//! floor as well) or by the handler's own pass over the identifiers (a tag inside that
//! length built from a character the grammar does not admit), and the request must not
//! reach the lookup either way.
//!
//! The other side of the rule is the last test: a list whose tags are all inside the
//! grammar — each bound of it included — is carried INTO the lookup, so the attribution
//! above never costs a caller a request the registry can serve.
//!
//! A child module of the parent suite because it is the same refusal template read over one
//! carrier; the `#[path]` names its file because the parent's own module path is set by one
//! (see `tests/all.rs`).

use serde_json::{json, Value};

use super::{clause, refusal_message, refusal_message_on, IMAGE_TAG_EXPRESSION, IMAGE_TAG_MAX};
use crate::repository_image_lifecycle::{call, ok, service};

/// The clause a tag outside the grammar earns: the bare wire member the tag arrived under,
/// and the expression the service admits a tag from.
fn tag_clause() -> String {
    clause(
        "imageTag",
        &format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'"),
    )
}

/// The ways a tag falls outside the character set this registry admits a tag from: the empty
/// tag (which the modelled `@length` floor refuses too, so the modelled walk is what reports
/// it) and, inside that modelled length, one character from outside each run of the set —
/// whitespace, a reference separator, a path separator, an arithmetic sign, a non-ASCII
/// letter and a lone punctuation mark.
fn tags_outside_the_grammar() -> Vec<(&'static str, String)> {
    vec![
        ("the empty tag", String::new()),
        ("a space between words", "two words".to_string()),
        ("a reference separator", "repo:tag".to_string()),
        ("a path separator", "team/app".to_string()),
        ("an arithmetic sign", "1.0+build".to_string()),
        ("a non-ASCII letter", "versión".to_string()),
        ("a lone punctuation mark", "!".to_string()),
    ]
}

/// An identifier list of `length` entries whose entry at the 1-based `position` carries
/// `tag`, every other entry carrying a tag the grammar plainly admits.
fn identifiers(length: usize, position: usize, tag: &str) -> Vec<Value> {
    (1..=length)
        .map(|at| {
            if at == position {
                json!({"imageTag": tag})
            } else {
                json!({"imageTag": format!("well-formed-{at}")})
            }
        })
        .collect()
}

/// RULE: a tag an identifier LIST entry carries that is outside the expression this registry
/// admits a tag from is refused with the bare wire member name the tag arrived under and
/// that expression — one clause, identical however long the list is and whichever entry of it
/// carried the offending tag, carrying neither the list member, nor the entry's position, nor
/// the `member` step the validating walk takes into a collection.
///
/// The rows differ along what the rule generalises over: the KIND of character that puts a
/// tag outside the set ([`tags_outside_the_grammar`], which also spans the two validators
/// that can report it), the LENGTH of the identifier list, and the POSITION in it the
/// offending identifier was carried at — first, last and in between.
#[tokio::test]
async fn the_identifier_list_tag_clause_names_the_bare_member_whatever_entry_carried_it() {
    let expected = tag_clause();
    for (kind, tag) in tags_outside_the_grammar() {
        for length in 1..=4_usize {
            for position in 1..=length {
                let case = format!("{kind} at entry {position} of a list of {length}");
                let actual = refusal_message(
                    "DescribeImages",
                    json!({
                        "repositoryName": "team/app",
                        "imageIds": identifiers(length, position, &tag),
                    }),
                    &case,
                )
                .await;
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
                // The walk's step INTO the collection is no parameter of this API: neither
                // the carrier member, nor the entry's position, nor the `member` segment
                // after it appears in what the caller is told to fix.
                for absent in ["imageIds", ".member.", &format!(".{position}.")] {
                    assert!(
                        !actual.contains(absent),
                        "case {case:?}: expected no {absent:?} in the attribution, \
                         got {actual:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the tag rule is about the value the request carried, so it is applied before the
/// request's repository and images are resolved — a call naming a tag outside the grammar is
/// refused as that parameter even when the repository, the registry or the image it names
/// would also have failed to resolve.
///
/// The rows differ along what the lookup would otherwise have answered about (a repository
/// no registry holds, a registry this service does not serve, the premium tier of a
/// repository that exists in neither tier, an existing repository holding no such image) and
/// along WHICH validator refuses the tag — the modelled walk ahead of the handler for a tag
/// under the modelled floor, the handler's own pass for one inside it.
#[tokio::test]
async fn the_identifier_tag_is_refused_before_any_repository_or_image_is_looked_up() {
    let router = service();
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": "team/app"}),
        "the one repository this registry holds",
    )
    .await;

    let expected = tag_clause();
    // (case, what the request names beside the tag)
    let beside: Vec<(&str, Value)> = vec![
        ("a repository no registry holds", json!({"repositoryName": "team/absent"})),
        (
            "a registry this service does not serve",
            json!({"repositoryName": "team/absent", "registryId": "123456789012"}),
        ),
        (
            "the premium tier of a repository in neither tier",
            json!({"repositoryName": "team/absent", "repositoryType": "PREMIUM"}),
        ),
        (
            "an existing repository holding no such image",
            json!({"repositoryName": "team/app"}),
        ),
    ];
    // Both validators: a tag under the modelled floor, and one inside it that the grammar
    // still refuses.
    for (carried, tag) in [("under the modelled floor", ""), ("inside it", "two words")] {
        for (names, mut request) in beside.clone() {
            let case = format!("a tag {carried} beside {names}");
            request["imageIds"] = json!([{"imageTag": tag}]);
            let actual = refusal_message_on(&router, "DescribeImages", request, &case).await;
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE: a tag every entry of the list carries from inside the grammar is carried INTO the
/// operation's own work — the images the identifiers name are reported, and an identifier
/// naming no image of the repository is answered about the IMAGE rather than about a
/// parameter.
///
/// The rows are the bounds of what the grammar admits rather than one tag's spelling: a tag
/// of one character (the modelled floor), a tag of the modelled ceiling
/// (`smithy_query(query="shape", shape="ImageTag")`: `@length(1..300)`), separators alone,
/// and every separator mixed with both letter runs and the digits.
#[tokio::test]
async fn a_list_of_admitted_tags_is_carried_into_the_image_lookup() {
    let router = service();
    let repository = "team/admitted";
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": repository}),
        "the repository the admitted tags are pushed into",
    )
    .await;

    let at_the_ceiling = "t".repeat(IMAGE_TAG_MAX);
    let admitted: Vec<(&str, &str)> = vec![
        ("a tag of one character", "v"),
        ("a tag at the modelled ceiling", at_the_ceiling.as_str()),
        ("separators alone", "-_."),
        ("every separator and both letter runs", "Release-2.0_rc1"),
    ];
    for (case, tag) in &admitted {
        ok(
            &router,
            "PutImage",
            json!({
                "repositoryName": repository,
                "imageManifest": json!({"schemaVersion": 2, "name": tag}).to_string(),
                "imageTag": tag,
            }),
            case,
        )
        .await;
    }

    // One call naming every admitted tag at once: each entry resolves to the image it was
    // pushed as, so the whole list was carried into the lookup.
    let described = ok(
        &router,
        "DescribeImages",
        json!({
            "repositoryName": repository,
            "imageIds": admitted
                .iter()
                .map(|(_, tag)| json!({"imageTag": tag}))
                .collect::<Vec<Value>>(),
        }),
        "every admitted tag at once",
    )
    .await;
    let details = described["imageDetails"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        details.len(),
        admitted.len(),
        "expected one image per admitted tag, got {described}"
    );
    let reported: Vec<String> = details
        .iter()
        .flat_map(|detail| detail["imageTags"].as_array().cloned().unwrap_or_default())
        .filter_map(|tag| tag.as_str().map(ToString::to_string))
        .collect();
    for (case, tag) in &admitted {
        assert!(
            reported.iter().any(|reported| reported == tag),
            "case {case:?}: expected the pushed tag to be reported, got {described}"
        );
    }

    // A tag the grammar admits that names no image is the IMAGE's miss, not a parameter's:
    // validation let it through and the lookup is what answered.
    let (status, parsed) = call(
        &router,
        "DescribeImages",
        json!({"repositoryName": repository, "imageIds": [{"imageTag": "absent-1.0"}]}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an admitted tag naming no image\": expected HTTP 400, got {status} with {parsed}"
    );
    let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
    assert!(
        wire_type.contains("ImageNotFoundException"),
        "case \"an admitted tag naming no image\": expected ImageNotFoundException, \
         got {wire_type:?} in {parsed}"
    );
    assert!(
        !parsed["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Invalid parameter at"),
        "case \"an admitted tag naming no image\": expected no constraint clause, got {parsed}"
    );
}
