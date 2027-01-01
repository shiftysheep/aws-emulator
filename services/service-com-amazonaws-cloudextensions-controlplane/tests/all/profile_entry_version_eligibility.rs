// SPDX-License-Identifier: CC0-1.0

//! Which release a profile entry RUNS, and which release it is told is the latest it has.
//!
//! The rules under test, each asserted over a table of inputs:
//!
//! * `latestVersion` is "The extension's latest released version, whether or not the entry's
//!   version policy selects it", so it is the newest release the CATALOG publishes whatever
//!   the entry's selector admits;
//! * a create that states no `versionPolicy` constrains nothing, so the entry stores none and
//!   runs the extension's newest release;
//! * every entry-shaped answer reports the same thing: a create, the `GetProfileEntry` that
//!   reads it back, and an update that replaces the policy all answer from one projection.
//!
//! The catalog these cases are held against is the service's own: the release history each
//! expectation is written against is read over the wire (`ListExtensionVersions`) rather
//! than restated here.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, default_version_binding, emulator, id_of,
    published_extension_ids, released_versions, APPCONFIG_EXTENSION, PARAMETERS_EXTENSION,
    SECRETS_EXTENSION,
};

/// One entry's version policy, and the two version members the entry must report under it.
struct EligibilityCase {
    case: &'static str,
    extension: &'static str,
    /// The `versionPolicy` the create carries.
    policy: Value,
    /// The release the entry runs (`resolvedVersion`).
    resolved: &'static str,
}

/// The versions `ListExtensionVersions` reports for `extension`, newest first.
async fn published_releases(
    router: &::smithy_server_runtime::MultiServiceRouter,
    extension: &str,
) -> Vec<String> {
    released_versions(router, extension)
        .await
        .iter()
        .filter_map(|item| item["version"].as_str().map(str::to_string))
        .collect()
}

/// RULE: the release an entry runs is the highest its version policy selects, while the
/// `latestVersion` it reports is the extension's newest published release whether or not
/// that policy selects it — on the create and on every read of it.
///
/// The rows differ along the FORM of the selector (a major, a wildcard minor and patch, a
/// pinned minor, an exact release, no selector at all), along the update strategy, and
/// along the extension — including extensions and lines the issue did not cite. The newest
/// published release each row is held against is read over the wire
/// (`ListExtensionVersions`) rather than restated here.
#[tokio::test]
async fn an_entry_reports_the_extensions_newest_release_whatever_its_policy_selects() {
    for (row, EligibilityCase {
        case,
        extension,
        policy,
        resolved,
    }) in [
        EligibilityCase {
            case: "a line with one release while a later major is published",
            extension: PARAMETERS_EXTENSION,
            policy: json!({ "updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x" }),
            resolved: "1.0.0",
        },
        EligibilityCase {
            case: "a major line holding several releases, ordered numerically",
            extension: SECRETS_EXTENSION,
            policy: json!({ "updateStrategy": "AUTOMATIC", "versionSelector": "1" }),
            resolved: "1.10.1",
        },
        EligibilityCase {
            case: "a minor line inside a major that has later minors",
            extension: SECRETS_EXTENSION,
            policy: json!({ "versionSelector": "1.2.x" }),
            resolved: "1.2.0",
        },
        EligibilityCase {
            case: "an exact release the entry does not move off",
            extension: APPCONFIG_EXTENSION,
            policy: json!({ "updateStrategy": "MANUAL", "versionSelector": "1.0.0" }),
            resolved: "1.0.0",
        },
        EligibilityCase {
            case: "a selector inside the newest major",
            extension: APPCONFIG_EXTENSION,
            policy: json!({ "versionSelector": "2.x.x" }),
            resolved: "2.0.0",
        },
        EligibilityCase {
            case: "a policy that constrains nothing leaves every release eligible",
            extension: SECRETS_EXTENSION,
            policy: json!({ "updateStrategy": "AUTOMATIC" }),
            resolved: "2.0.0",
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("eligibility-case-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(
            &router,
            &profile,
            extension,
            json!({ "versionPolicy": policy.clone() }),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: got {status} {entry}");

        // The release history this row is judged against, newest first, read over the wire
        // rather than restated here.
        let published = published_releases(&router, extension).await;
        assert!(
            published.contains(&resolved.to_string()),
            "case {case:?}: the case names a published release, got {published:?}"
        );
        let newest = published
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the extension publishes no release"));
        assert_eq!(
            entry["resolvedVersion"],
            json!(resolved),
            "case {case:?}: the entry runs the release its policy selects, got {entry}"
        );
        assert_eq!(
            entry["latestVersion"],
            json!(newest),
            "case {case:?}: the extension's latest released version, whether or not the \
             policy selects it, got {entry}"
        );
        assert_eq!(
            entry["versionPolicy"], policy,
            "case {case:?}: the stored policy is reported back, got {entry}"
        );

        // No release other than the newest is ever reported as the extension's latest,
        // whichever end of the history it sits at.
        for release in published.iter().filter(|release| *release != newest) {
            assert_ne!(
                entry["latestVersion"],
                json!(release),
                "case {case:?}: only the newest release is the extension's latest, got {entry}"
            );
        }

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read the entry back, got {read}");
        assert_eq!(
            read, entry,
            "case {case:?}: a read reports the entry the create reported"
        );
    }
}

/// RULE: a create that states no version policy constrains nothing, so the entry stores no
/// policy at all and runs the extension's newest published release.
///
/// Driven from the catalog, so every extension the service publishes is a case: the release
/// the entry runs is computed from each extension's published history.
#[tokio::test]
async fn an_entry_that_states_no_policy_tracks_the_newest_release() {
    let router = emulator();
    let published_ids = published_extension_ids(&router).await;
    assert!(
        published_ids.len() > 1,
        "the catalog publishes more than one extension, got {published_ids:?}"
    );

    for (row, extension) in published_ids.iter().enumerate() {
        let profile = format!("defaulted-policy-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(&router, &profile, extension, json!({})).await;
        assert_eq!(
            status, 201,
            "case {extension:?}: a create that states no policy, got {status} {entry}"
        );

        let (policy, running) = default_version_binding(&router, extension).await;
        assert_eq!(
            entry["versionPolicy"], policy,
            "case {extension:?}: an entry that states no policy is created under the \
             service's own, got {entry}"
        );
        assert_eq!(
            entry["resolvedVersion"],
            json!(running),
            "case {extension:?}: an entry that constrains nothing runs the extension's \
             newest release, got {entry}"
        );
        assert_eq!(
            entry["latestVersion"],
            json!(running),
            "case {extension:?}: the extension's latest released version, got {entry}"
        );

        // The release the entry reports is one the catalog publishes, and it is the newest
        // of them.
        let published = published_releases(&router, extension).await;
        assert_eq!(
            published.first().map(String::as_str),
            Some(running.as_str()),
            "case {extension:?}: the bound release is the newest published, got {published:?}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {extension:?}: read the entry back, got {read}"
        );
        assert_eq!(
            read, entry,
            "case {extension:?}: a read reports the entry the create reported"
        );
    }
}

/// RULE: an update that replaces the version policy re-selects the release the entry runs
/// from it, while the extension's latest released version stays what the catalog publishes;
/// the body it answers is the one a later read reports — the update, the create and the read
/// are one projection.
#[tokio::test]
async fn replacing_the_policy_re_selects_the_release_the_entry_runs() {
    let router = emulator();
    create_profile(&router, "policy-update").await;
    let (status, entry) = create_entry(
        &router,
        "policy-update",
        SECRETS_EXTENSION,
        json!({ "versionPolicy": { "updateStrategy": "AUTOMATIC", "versionSelector": "1.2" } }),
    )
    .await;
    assert_eq!(status, 201, "the entry the case starts from, got {entry}");
    assert_eq!(
        (&entry["resolvedVersion"], &entry["latestVersion"]),
        (&json!("1.2.0"), &json!("2.0.0")),
        "the minor line the entry starts on, beside the extension's newest release, got \
         {entry}"
    );

    let uri = format!("/profiles/policy-update/entries/{}", id_of(&entry));
    let patch = json!({ "versionPolicy": { "updateStrategy": "MANUAL", "versionSelector": "1.10.1" } });
    let (status, updated) = call(&router, "PATCH", &uri, Some(&patch)).await;
    assert_eq!(status, 200, "replace the policy, got {status} {updated}");
    assert_eq!(
        updated["versionPolicy"], patch["versionPolicy"],
        "the policy the update stated is the one in force, got {updated}"
    );
    assert_eq!(
        updated["resolvedVersion"],
        json!("1.10.1"),
        "the release the new policy selects, got {updated}"
    );
    assert_eq!(
        updated["latestVersion"],
        json!("2.0.0"),
        "the extension's latest released version, which the new policy does not select, \
         got {updated}"
    );

    let (status, read) = call(&router, "GET", &uri, None).await;
    assert_eq!(status, 200, "read the updated entry back, got {read}");
    assert_eq!(
        read["versionPolicy"], updated["versionPolicy"],
        "a read reports the policy the update left, got {read}"
    );
    assert_eq!(
        read["resolvedVersion"], updated["resolvedVersion"],
        "a read reports the release the update left, got {read}"
    );
    assert_eq!(
        read["latestVersion"], updated["latestVersion"],
        "a read reports the extension's latest release the update reported, got {read}"
    );
}
