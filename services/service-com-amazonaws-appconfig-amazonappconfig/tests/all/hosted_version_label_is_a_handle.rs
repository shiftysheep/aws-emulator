// SPDX-License-Identifier: CC0-1.0

//! A hosted configuration version's LABEL is a handle on one version, and only AppConfig's
//! own hosted store has versions to write at all — both over HTTP.
//!
//! RULE 1: a version label addresses one version of a configuration profile, so a profile
//! never holds the same label twice: a `CreateHostedConfigurationVersion` carrying a label
//! another version of that profile already holds is refused with the modelled
//! `BadRequestException` (HTTP 400 — the request stays invalid until a different label is
//! chosen, so it is not the contention a conflict reports), writes nothing, and leaves the
//! label resolving to the version that holds it — which is what makes deploying by label name one version
//! ("either the version number or version label",
//! `smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`).
//! The label is a handle WITHIN the profile: another profile may carry the same label, and a
//! label becomes free again once the version holding it is deleted. A write whose bytes are
//! the ones the profile's newest version already holds still answers with THAT version,
//! label and all, because it creates nothing.
//!
//! RULE 2: a hosted configuration version exists only in AppConfig's hosted store, which a
//! profile selects with `LocationUri` `hosted`; a write against a profile pointing anywhere
//! else is refused `BadRequestException` (HTTP 400) stating the URI the profile holds and
//! the one this store is selected by, and naming nothing else of the request.
//!
//! The rows span what the rules generalise over rather than one recorded call: the FORM of
//! the label (a word, one with punctuation and digits, one non-digit character, one starting
//! with digits), WHICH version of the profile holds it (the first and a later one), whether
//! the duplicate carries the same bytes as the version holding the label or different ones,
//! and — for rule 2 — each store a `LocationUri` can name.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    create_application, create_profile, create_profile_from, host_version, json_call, router, send,
    Answer, RETRIEVAL_ROLE,
};

/// `POST .../hostedconfigurationversions` with `content` and, when `label` is given, the
/// `VersionLabel` header the member is bound to — the raw call, because a row here asserts
/// the REFUSAL a create answers rather than the version it stored.
async fn create_version(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
    content: &[u8],
    label: Option<&str>,
) -> Answer {
    let headers: Vec<(&str, String)> = label
        .map(|label| vec![("VersionLabel", label.to_string())])
        .unwrap_or_default();
    send(
        router,
        "POST",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}/hostedconfigurationversions"
        ),
        "application/json",
        content.to_vec(),
        &headers,
    )
    .await
}

/// The version numbers `ListHostedConfigurationVersions` reports for `profile`, which is
/// what proves a refused write stored nothing.
async fn listed_versions(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    profile: &str,
) -> Vec<i64> {
    let answer = json_call(
        router,
        "GET",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions"
        ),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: ListHostedConfigurationVersions expected 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("VersionNumber").and_then(Value::as_i64))
                .collect()
        })
        .unwrap_or_default()
}

/// The `VersionLabel` the version numbered `number` of `profile` carries.
async fn label_of(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    profile: &str,
    number: i64,
) -> Option<String> {
    let answer = json_call(
        router,
        "GET",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions/{number}"
        ),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: GetHostedConfigurationVersion expected 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer.header("VersionLabel")
}

/// RULE 1: a label another version of the profile already holds is refused, and the label
/// keeps naming the version that holds it.
#[tokio::test]
async fn a_label_another_version_holds_is_refused_and_nothing_is_written() {
    let router = router();
    let application = create_application(&router, "label-handles").await;

    // (case, the label, how many versions are written before the labelled one, how many are
    // written after it)
    let rows: [(&str, &str, usize, usize); 5] = [
        ("a one-word label on the first version", "cleared", 1, 0),
        (
            "a label carrying punctuation and digits",
            "release-2026.04",
            1,
            0,
        ),
        ("a label of one non-digit character", "x", 1, 0),
        ("a label held by a later version", "candidate", 3, 0),
        (
            "a label held by a version that is no longer the newest",
            "12a",
            2,
            2,
        ),
    ];

    for (index, (case, label, before, after)) in rows.into_iter().enumerate() {
        // One profile per row, so each row's label is a handle inside its own profile.
        let profile = create_profile(&router, &application, &format!("profile-{index}")).await;
        // The versions written before the labelled one, each with bytes of its own so each
        // is a version rather than a reuse of the one before it.
        for earlier in 1..before {
            host_version(
                &router,
                &application,
                &profile,
                case,
                format!(r#"{{"earlier":{earlier}}}"#).as_bytes(),
                None,
            )
            .await;
        }
        let holder = host_version(
            &router,
            &application,
            &profile,
            case,
            format!(r#"{{"holder":"{label}"}}"#).as_bytes(),
            Some(label),
        )
        .await;
        assert_eq!(
            holder, before as i64,
            "case {case:?}: the labelled version must be number {before}, got {holder}"
        );
        for later in 0..after {
            host_version(
                &router,
                &application,
                &profile,
                case,
                format!(r#"{{"later":{later}}}"#).as_bytes(),
                None,
            )
            .await;
        }
        let held_before = before + after;

        let content = format!(r#"{{"duplicate":"{label}"}}"#).into_bytes();
        let refused = create_version(&router, &application, &profile, &content, Some(label)).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: a duplicate version label expected 400, got {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            refused.error_code().contains("BadRequestException"),
            "case {case:?}: expected the modelled BadRequestException, got {:?}",
            refused.error_code()
        );
        let message = refused.string("Message").unwrap_or_default();
        let expected = format!(
            "The version label '{label}' has already been assigned to hosted configuration \
             version {holder}. Please provide a different version label to create your hosted \
             configuration version."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}"
        );

        // Nothing was written: the profile holds exactly the versions it held before, and
        // the label still names the version that took it.
        let listed = listed_versions(&router, case, &application, &profile).await;
        assert_eq!(
            listed.len(),
            held_before,
            "case {case:?}: a refused write must leave {held_before} version(s), got {listed:?}"
        );
        assert_eq!(
            label_of(&router, case, &application, &profile, holder)
                .await
                .as_deref(),
            Some(label),
            "case {case:?}: the label must still name version {holder}"
        );
    }
}

/// RULE 1, the other half: a label is a handle WITHIN one profile, a write that reuses the
/// newest version's own bytes is still answered with that version, and a label is free again
/// once the version holding it is deleted.
#[tokio::test]
async fn a_label_is_a_handle_within_one_profile_and_is_freed_with_its_version() {
    let router = router();
    let application = create_application(&router, "label-scope").await;
    let label = "release-north";
    let content = br#"{"region":"north"}"#;

    let first = create_profile(&router, &application, "first-profile").await;
    let second = create_profile(&router, &application, "second-profile").await;
    let held = host_version(&router, &application, &first, "the holder", content, Some(label)).await;

    // The same label under ANOTHER profile is free: the handle is scoped to the profile.
    let sibling = create_version(&router, &application, &second, content, Some(label)).await;
    assert_eq!(
        sibling.status,
        201,
        "case \"the same label on another profile\": expected 201, got {} / {}",
        sibling.status,
        String::from_utf8_lossy(&sibling.body)
    );

    // Re-posting the newest version's own bytes with its own label creates nothing and is
    // answered with that version, so the idempotent reuse is not a duplicate of itself.
    let reused = create_version(&router, &application, &first, content, Some(label)).await;
    assert_eq!(
        reused.status,
        201,
        "case \"re-posting the held version\": expected 201, got {} / {}",
        reused.status,
        String::from_utf8_lossy(&reused.body)
    );
    assert_eq!(
        reused.header("Version-Number"),
        Some(held.to_string()),
        "case \"re-posting the held version\": expected the version already held, got {:?}",
        reused.header("Version-Number")
    );
    assert_eq!(
        listed_versions(&router, "re-posting the held version", &application, &first).await,
        vec![held],
        "case \"re-posting the held version\": the profile must still hold one version"
    );

    // Deleting the version that holds the label frees it for the next write.
    let deleted = json_call(
        &router,
        "DELETE",
        &format!(
            "/applications/{application}/configurationprofiles/{first}\
             /hostedconfigurationversions/{held}"
        ),
        &Value::Null,
    )
    .await;
    assert_eq!(
        deleted.status,
        204,
        "case \"deleting the holding version\": expected 204, got {} / {}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
    let reclaimed = create_version(
        &router,
        &application,
        &first,
        br#"{"region":"north-two"}"#,
        Some(label),
    )
    .await;
    assert_eq!(
        reclaimed.status,
        201,
        "case \"the label after its version was deleted\": expected 201, got {} / {}",
        reclaimed.status,
        String::from_utf8_lossy(&reclaimed.body)
    );
}

/// RULE 2: a profile whose configuration does not live in AppConfig's hosted store has no
/// hosted version to write, and the refusal states the URI the profile holds.
#[tokio::test]
async fn a_version_written_against_another_store_is_refused_naming_the_location_uri() {
    let router = router();
    let application = create_application(&router, "other-stores").await;

    // Each store a `LocationUri` can name other than the hosted one.
    let locations = [
        ("a CodePipeline pipeline", "codepipeline://release-pipeline"),
        ("a Parameter Store parameter", "ssm-parameter://flags"),
        ("a Systems Manager document", "ssm-document://flags-document"),
        ("a Secrets Manager secret", "secretsmanager://flags-secret"),
    ];
    for (index, (case, location)) in locations.into_iter().enumerate() {
        let profile = create_profile_from(
            &router,
            &application,
            case,
            &json!({
                "Name": format!("profile-{index}"),
                "LocationUri": location,
                "RetrievalRoleArn": RETRIEVAL_ROLE,
            }),
        )
        .await
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: CreateConfigurationProfile answered no Id"));

        let refused = create_version(
            &router,
            &application,
            &profile,
            br#"{"enabled":true}"#,
            None,
        )
        .await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected 400, got {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            refused.error_code().contains("BadRequestException"),
            "case {case:?}: expected the modelled BadRequestException, got {:?}",
            refused.error_code()
        );
        let expected = format!("Invalid location URI (must be 'hosted'): {location}");
        assert_eq!(
            refused.string("Message").unwrap_or_default(),
            expected,
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            refused.string("Message")
        );
        assert!(
            listed_versions(&router, case, &application, &profile)
                .await
                .is_empty(),
            "case {case:?}: a refused write must leave the profile holding no version"
        );
    }
}
