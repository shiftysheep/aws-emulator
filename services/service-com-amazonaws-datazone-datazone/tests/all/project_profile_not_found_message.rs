// SPDX-License-Identifier: CC0-1.0

//! The `ResourceNotFoundException` a call that resolves a PROJECT PROFILE by its identifier
//! is refused with, when the domain holds no such profile.
//!
//! The rule under test: a project profile the addressed domain does not hold is refused with
//! HTTP 404 `ResourceNotFoundException` carrying the service's own fixed sentence for its
//! project-profile surface — the same answer for every operation that addresses a profile by
//! id, whatever well-formed identifier the request carried and however the profile came to be
//! absent. The sentence has no variable part, so nothing from the request or the store may
//! appear in it, and the resource noun is spelled the way the service words it rather than
//! the way the member names it.
//!
//! The rows differ along what the rule generalises over: the shape of the well-formed
//! identifier (the shortest and the longest the pattern admits, one built only from the
//! pattern's punctuation, a made-up word, a differently-cased stored id), HOW the profile is
//! absent (nothing ever created it, a delete removed it, or it lives in another domain),
//! whether the domain holds any profile at all, and WHICH of the three operations resolves
//! it.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// The sentence the service answers a project profile it cannot find with, recorded from
/// AWS. Fixed text with no variable part, so it is written out here rather than built from
/// the case or from `crate::state::ResourceKind::ProjectProfile`, whose wording this pins.
const RECORDED_NOT_FOUND_MESSAGE: &str = "Project Profile not found";

/// `ProjectProfileId`'s modelled pattern is `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="ProjectProfileId"), so 36 is the longest identifier a request may carry at all.
const IDENTIFIER_MAX: usize = 36;

/// Where the project profiles of a domain live:
/// `/v2/domains/{domainIdentifier}/project-profiles` (smithy_query
/// operation="CreateProjectProfile").
fn profiles_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/project-profiles")
}

/// Every operation that addresses a project profile by its identifier, as the request a
/// client sends: the read, the update and the delete (smithy_query
/// operation="GetProjectProfile,UpdateProjectProfile,DeleteProjectProfile", all three bound
/// to `/v2/domains/{domainIdentifier}/project-profiles/{identifier}`).
fn addressing_calls(
    domain: &str,
    profile: &str,
) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let profile_uri = format!("{}/{profile}", profiles_uri(domain));
    vec![
        ("GetProjectProfile", "GET", profile_uri.clone(), None),
        (
            "UpdateProjectProfile",
            "PATCH",
            profile_uri.clone(),
            Some(json!({ "description": "an update nothing can apply" })),
        ),
        ("DeleteProjectProfile", "DELETE", profile_uri, None),
    ]
}

/// Drive every operation that addresses `profile` in `domain` and assert each one answers the
/// recorded miss.
async fn assert_every_call_misses(dz: &Emulator, case: &str, domain: &str, profile: &str) {
    for (operation, method, uri, body) in addressing_calls(domain, profile) {
        let answer = dz.call(method, &uri, body).await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.clone(),
                answer.s("message")
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                RECORDED_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: {operation} on {profile:?} must answer the recorded miss, got {} {:?}",
            answer.status,
            answer.body
        );
        // The sentence is fixed: neither the identifier the caller supplied nor the domain it
        // addressed may appear in it. Only tokens long enough not to occur in ordinary
        // English are looked for, since a one- or two-letter identifier is a substring of
        // almost any sentence.
        let message = answer.s("message");
        for token in [profile, domain] {
            if token.len() >= 4 {
                assert!(
                    !message.contains(token),
                    "case {case:?}: {operation} must not echo {token:?} back, got {message:?}"
                );
            }
        }
    }
}

/// Create one project profile under `domain`, which must be admitted, and report its id.
async fn stored_profile(dz: &Emulator, domain: &str, name: &str) -> String {
    let created = dz
        .call("POST", &profiles_uri(domain), Some(json!({ "name": name })))
        .await;
    assert_eq!(
        created.status, 201,
        "the fixture's profile {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

#[tokio::test]
async fn a_project_profile_no_domain_holds_is_refused_with_the_recorded_sentence() {
    let dz = Emulator::new();

    // One domain that holds no project profile at all, and one that does: the miss is the
    // same in both, so the answer cannot depend on what the domain happens to hold.
    let fresh = dz.available_v2_domain("profile-miss-fresh").await;
    let used = dz.available_v2_domain("profile-miss-used").await;
    let held_id = stored_profile(&dz, &used, "held profile").await;

    // Identifiers that SATISFY the modelled pattern and that no profile carries.
    let unknown_ids: Vec<(&str, String)> = vec![
        ("the shortest identifier the pattern admits", "a".to_string()),
        (
            "the longest identifier the pattern admits",
            "z".repeat(IDENTIFIER_MAX),
        ),
        (
            "only the punctuation the pattern allows",
            "_-_-_-".to_string(),
        ),
        ("a made-up word", "nosuchprojectprofile".to_string()),
        (
            "a different case of a stored identifier",
            held_id.to_uppercase(),
        ),
    ];

    for (domain_label, domain) in [
        ("a domain holding no project profile", &fresh),
        ("a domain holding one", &used),
    ] {
        for (id_label, identifier) in &unknown_ids {
            assert_ne!(
                identifier, &held_id,
                "case {id_label:?}: the fixture must not hand out the identifier under test"
            );
            assert_every_call_misses(
                &dz,
                &format!("{domain_label} / {id_label}"),
                domain,
                identifier,
            )
            .await;
        }
    }

    // A profile stored in ANOTHER domain is as absent as one nothing created: a call is
    // scoped to the domain its path names.
    assert_every_call_misses(&dz, "a profile that lives in another domain", &fresh, &held_id).await;

    // And the profile the domain DOES hold is still served, so the misses above are about the
    // identifier and not about the operations refusing everything.
    let read = dz
        .call("GET", &format!("{}/{held_id}", profiles_uri(&used)), None)
        .await;
    assert_eq!(
        (read.status, read.s("name").as_str()),
        (200, "held profile"),
        "the stored profile must still be served, got {} {:?}",
        read.status,
        read.body
    );
}

#[tokio::test]
async fn a_deleted_project_profile_answers_the_same_sentence() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-miss-deleted").await;

    // The rows differ along what the profile carried before it was deleted and on whether an
    // update had rewritten it, because the rule is about the record being absent and not
    // about its history.
    let cases: Vec<(&str, Value, bool)> = vec![
        ("a profile created with nothing but a name", json!({}), false),
        (
            "a profile carrying a description and a status",
            json!({ "description": "a profile about to go", "status": "DISABLED" }),
            false,
        ),
        (
            "a profile an update had rewritten",
            json!({ "description": "the first description" }),
            true,
        ),
    ];

    for (index, (case, extra, updated)) in cases.into_iter().enumerate() {
        let mut body = json!({ "name": format!("doomed {index}") });
        for (member, value) in extra.as_object().expect("the extra members are an object") {
            body[member] = value.clone();
        }
        let created = dz.call("POST", &profiles_uri(&domain), Some(body)).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: creating the profile: expected 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");
        let profile_uri = format!("{}/{id}", profiles_uri(&domain));

        if updated {
            let rewritten = dz
                .call(
                    "PATCH",
                    &profile_uri,
                    Some(json!({ "description": "the rewritten description" })),
                )
                .await;
            assert_eq!(
                rewritten.status, 200,
                "case {case:?}: updating the profile: expected 200, got {} {:?}",
                rewritten.status, rewritten.body
            );
        }

        let deleted = dz.call("DELETE", &profile_uri, None).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: deleting the profile: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );

        // Once the record is gone, every operation that addresses it — including a second
        // delete — answers the one sentence.
        assert_every_call_misses(&dz, &format!("after the delete, {case}"), &domain, &id).await;
    }
}
