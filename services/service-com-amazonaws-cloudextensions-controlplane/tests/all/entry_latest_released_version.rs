// SPDX-License-Identifier: CC0-1.0

//! What a profile entry is told about the EXTENSION's releases, as against the release it
//! itself runs.
//!
//! The rules under test, both asserted over every extension the catalog publishes:
//!
//! * `latestVersion` is "The extension's latest released version, whether or not the entry's
//!   version policy selects it"
//!   (`smithy_query(query="doc",shape="CreateProfileEntryOutput",member="latestVersion")`),
//!   so an entry pinned to an older release is still told the newest release the catalog
//!   publishes;
//! * an entry whose create states no `versionPolicy` constrains nothing — the member
//!   "Controls which extension version this entry tracks and how it adopts new releases"
//!   (`smithy_query(query="doc",shape="CreateProfileEntryInput",member="versionPolicy")`) —
//!   so it holds no policy and runs that same newest release.
//!
//! Every expectation is read off the catalog over the wire (`GetExtension`,
//! `ListExtensionVersions`) rather than restated here, so the cases are the extensions the
//! service actually publishes, including the ones with one release only and the ones whose
//! newest release sits in a later major line.

use serde_json::json;

use crate::harness::{
    call, create_entry, create_profile, emulator, id_of, published_extension_ids,
    released_versions, uri_label,
};

/// The version `GetExtension` reports for `extension` — the extension's own latest released
/// version, as the catalog's read of it publishes it.
async fn published_version(
    router: &::smithy_server_runtime::MultiServiceRouter,
    extension: &str,
) -> String {
    let (status, read) = call(
        router,
        "GET",
        &format!("/extensions/{}", uri_label(extension)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {extension:?}: read the published extension, got {status} {read}"
    );
    read["version"]
        .as_str()
        .unwrap_or_else(|| panic!("case {extension:?}: no version in {read}"))
        .to_string()
}

/// The releases `ListExtensionVersions` reports for `extension`, in the order it reports
/// them (newest first).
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

/// RULE: an entry reports the extension's newest published release as its `latestVersion`
/// whatever its version policy selects, and an entry that states no policy is created under
/// the service's own — automatic updates within the MAJOR of the release it resolved — and runs
/// that newest release.
///
/// Two rows per extension — one entry pinned by an exact selector to the OLDEST release the
/// extension published, one stating no policy at all — so the cases differ along the number
/// of releases published (one, two, four), the distance between the pinned release and the
/// newest one (none, one major, three releases), and the form of the policy (an exact
/// selector, and none).
#[tokio::test]
async fn an_entry_is_told_the_extensions_latest_release_whatever_it_runs() {
    let router = emulator();
    let published_ids = published_extension_ids(&router).await;
    assert!(
        published_ids.len() > 1,
        "the catalog publishes more than one extension, got {published_ids:?}"
    );

    for (row, extension) in published_ids.iter().enumerate() {
        let releases = published_releases(&router, extension).await;
        let newest = releases
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {extension:?}: the catalog publishes no release"));
        let oldest = releases
            .last()
            .cloned()
            .unwrap_or_else(|| panic!("case {extension:?}: the catalog publishes no release"));
        // The catalog's own read of the extension is where its latest released version is
        // published, so the two readers must agree about it.
        assert_eq!(
            published_version(&router, extension).await,
            newest,
            "case {extension:?}: the catalog's read publishes its newest release"
        );

        // An entry pinned to the oldest release: it runs that release, and is still told
        // the newest one the extension has.
        let pinned_profile = format!("pinned-{row:02}");
        create_profile(&router, &pinned_profile).await;
        let (status, pinned) = create_entry(
            &router,
            &pinned_profile,
            extension,
            json!({
                "versionPolicy": { "updateStrategy": "MANUAL", "versionSelector": oldest },
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {extension:?}: an entry pinned to {oldest}, got {status} {pinned}"
        );
        assert_eq!(
            pinned["resolvedVersion"],
            json!(oldest),
            "case {extension:?}: the entry runs the release its selector names, got {pinned}"
        );
        assert_eq!(
            pinned["latestVersion"],
            json!(newest),
            "case {extension:?}: the extension's latest released version, whether or not \
             the policy selects it, got {pinned}"
        );

        // An entry that constrains nothing: it is created under the service's own policy and
        // runs the newest release.
        let open_profile = format!("unconstrained-{row:02}");
        create_profile(&router, &open_profile).await;
        let (status, open) = create_entry(&router, &open_profile, extension, json!({})).await;
        assert_eq!(
            status, 201,
            "case {extension:?}: an entry that states no policy, got {status} {open}"
        );
        assert_eq!(
            open["versionPolicy"],
            json!({
                "updateStrategy": "AUTOMATIC",
                "versionSelector": format!(
                    "{}.x.x",
                    newest.split('.').next().unwrap_or_default()
                ),
            }),
            "case {extension:?}: an entry that states no policy is created under the \
             service's own, got {open}"
        );
        assert_eq!(
            (&open["resolvedVersion"], &open["latestVersion"]),
            (&json!(newest), &json!(newest)),
            "case {extension:?}: an unconstrained entry runs the newest release and is \
             told it is the latest, got {open}"
        );

        // Both entries read back exactly as they were reported.
        for (case, profile, entry) in [
            ("pinned", &pinned_profile, &pinned),
            ("unconstrained", &open_profile, &open),
        ] {
            let (status, read) = call(
                &router,
                "GET",
                &format!("/profiles/{profile}/entries/{}", id_of(entry)),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {extension:?} ({case}): read the entry back, got {status} {read}"
            );
            assert_eq!(
                &read, entry,
                "case {extension:?} ({case}): a read reports the entry the create reported"
            );
        }
    }
}
