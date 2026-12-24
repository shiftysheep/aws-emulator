// SPDX-License-Identifier: CC0-1.0

//! Which release a read of a published extension answers, and what it reports about it.
//!
//! The rule under test: a read of a published extension addresses ONE release out of the
//! published, immutable catalog — the latest release when the request names no version, the
//! release it names when it does — and answers that release's own record (the extension's
//! identity, the release's version, publication instant and notes, and the configuration
//! schema the release declares), reporting it identically however often it is read.
//!
//! The cases are driven from the catalog over the wire — `ListExtensions` for the published
//! ids, `ListExtensionVersions` for every release of each — so every extension the service
//! publishes and every release of it is a row: the extension published in one version only,
//! the ones whose releases order numerically rather than as text, and the one that publishes
//! no documentation link.

use serde_json::{json, Value};

use crate::harness::{call, emulator, published_extension_ids, released_versions, uri_label};

/// The ids the catalog publishes, with the one thing every case below assumes about them
/// asserted once: the catalog publishes more than a single extension, so a row is not the
/// whole table.
async fn published_ids(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let ids = published_extension_ids(router).await;
    assert!(
        ids.len() > 1,
        "the catalog publishes more than one extension, got {ids:?}"
    );
    ids
}

/// A `SemanticVersion` read for ORDERING, by the same crate this service orders its releases
/// with (`src/state/catalog.rs`), so `1.10.1` is a later release than `1.2.0`.
fn semantic_version(version: &str) -> ::semver::Version {
    ::semver::Version::parse(version).unwrap_or_else(|error| {
        panic!("a released version is a semantic version, got {version:?}: {error}")
    })
}

/// Read `extension` at `version`, or at whatever release the service picks when `version` is
/// `None`.
async fn read_release(
    router: &smithy_server_runtime::MultiServiceRouter,
    extension: &str,
    version: Option<&str>,
) -> (u16, Value) {
    let uri = match version {
        Some(version) => format!("/extensions/{}?version={version}", uri_label(extension)),
        None => format!("/extensions/{}", uri_label(extension)),
    };
    call(router, "GET", &uri, None).await
}

/// RULE: a read that names no version answers the extension's LATEST release — the highest
/// released version ordered numerically — and a read that names a version answers exactly
/// that release, so the two agree member for member when the version named is the latest.
#[tokio::test]
async fn a_read_with_no_version_answers_the_latest_release() {
    let router = emulator();
    for extension in published_ids(&router).await {
        let releases = released_versions(&router, &extension).await;
        assert!(
            !releases.is_empty(),
            "case {extension:?}: a published extension has at least one release"
        );
        let versions: Vec<String> = releases
            .iter()
            .map(|item| item["version"].as_str().unwrap_or_default().to_string())
            .collect();
        let latest = versions
            .iter()
            .max_by_key(|version| semantic_version(version))
            .cloned()
            .unwrap_or_default();

        let (status, default_read) = read_release(&router, &extension, None).await;
        assert_eq!(
            status, 200,
            "case {extension:?}: read with no version, got {status} {default_read}"
        );
        assert_eq!(
            default_read["version"],
            json!(latest),
            "case {extension:?}: the default release is the highest of {versions:?}, got \
             {default_read}"
        );

        let (status, named_latest) = read_release(&router, &extension, Some(&latest)).await;
        assert_eq!(
            status, 200,
            "case {extension:?}: read {latest:?} by name, got {status} {named_latest}"
        );
        assert_eq!(
            named_latest, default_read,
            "case {extension:?}: naming the latest release reads what the default does"
        );

        // Every release the history reports is addressable, and the read answers THAT
        // release's record under the extension's own identity. What a listed release and a
        // read of it report alike is the version history's own rule, asserted there
        // (`extension_version_history::a_listed_release_agrees_with_the_read_of_that_release`);
        // what is asserted here is which release a read ADDRESSES.
        for item in &releases {
            let version = item["version"].as_str().unwrap_or_default();
            let (status, read) = read_release(&router, &extension, Some(version)).await;
            assert_eq!(
                status, 200,
                "case {extension:?} {version:?}: the catalog publishes this release, got \
                 {status} {read}"
            );
            assert_eq!(
                read["version"],
                json!(version),
                "case {extension:?} {version:?}: the read answers the release named, got {read}"
            );
            assert_eq!(
                read["releasedAt"], item["releasedAt"],
                "case {extension:?} {version:?}: the release's own publication instant, got \
                 {read}"
            );
            assert_eq!(
                read["releasedAt"].as_str().map(str::is_empty),
                Some(false),
                "case {extension:?} {version:?}: every release states when it was published, \
                 got {read}"
            );
            for member in ["id", "displayName", "arn", "description"] {
                assert_eq!(
                    read[member], default_read[member],
                    "case {extension:?} {version:?}: member {member:?} is the extension's \
                     identity, the same at every release, got {read}"
                );
            }
            if version != latest {
                assert_ne!(
                    read["version"], default_read["version"],
                    "case {extension:?} {version:?}: an older release is not answered with the \
                     latest, got {read}"
                );
            }
        }
    }
}

/// RULE: the read reports the release record in full — the modelled required members, and
/// the configuration schema the release declares, each setting with its definition and each
/// capability with its specification.
#[tokio::test]
async fn a_read_reports_the_declared_configuration_of_the_release() {
    let router = emulator();
    // How many releases published a documentation link: the member is optional and the
    // catalog holds a release that publishes none, so the assertion below is that the
    // catalog reports the ones that DO rather than reporting the member for nobody.
    let mut links = 0usize;
    let published = published_ids(&router).await;
    for extension in &published {
        let extension = extension.as_str();
        let (status, read) = read_release(&router, extension, None).await;
        assert_eq!(status, 200, "case {extension:?}: got {status} {read}");

        // The members the model marks required on the output.
        assert_eq!(read["id"], json!(extension), "case {extension:?}: got {read}");
        assert_eq!(
            read["arn"],
            json!(format!("arn:aws:cloudextensions::aws:extensions/{extension}")),
            "case {extension:?}: a published extension's ARN names it with no Region and no \
             account, got {read}"
        );
        assert_eq!(
            read["displayName"].as_str().map(str::is_empty),
            Some(false),
            "case {extension:?}: the catalog's display name, got {read}"
        );
        let released_at = read["releasedAt"].as_str().unwrap_or_default();
        assert!(
            released_at.contains('T') && released_at.ends_with('Z'),
            "case {extension:?}: releasedAt is an RFC 3339 date-time, got {read}"
        );

        // `documentationLink` is "a link to external documentation" bound to `Url`, whose
        // production is `^https://…` — an address the caller FETCHES, so a release that
        // publishes one reports an absolute https URL and a release that publishes none
        // reports the member not at all.
        match read["documentationLink"].as_str() {
            Some(link) => {
                assert!(
                    link.starts_with("https://"),
                    "case {extension:?}: a documentation link is an https URL, got {read}"
                );
                links += 1;
            }
            None => assert!(
                read["documentationLink"].is_null(),
                "case {extension:?}: documentationLink is a URL or absent, got {read}"
            ),
        }

        let configuration = &read["configuration"];
        assert!(
            configuration.is_object(),
            "case {extension:?}: the release declares its configuration, got {read}"
        );
        let settings = configuration["settings"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !settings.is_empty(),
            "case {extension:?}: the release declares at least one setting, got {read}"
        );
        for setting in &settings {
            for member in ["id", "displayName", "description"] {
                assert_eq!(
                    setting[member].as_str().map(str::is_empty),
                    Some(false),
                    "case {extension:?}: a declared setting states {member:?}, got {setting}"
                );
            }
            let definition = setting["definition"]
                .as_object()
                .unwrap_or_else(|| panic!("case {extension:?}: no definition in {setting}"));
            assert_eq!(
                definition.len(),
                1,
                "case {extension:?}: a setting definition is one union member, got {setting}"
            );
        }
        for capability in configuration["capabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            for member in ["id", "purpose"] {
                assert_eq!(
                    capability[member].as_str().map(str::is_empty),
                    Some(false),
                    "case {extension:?}: a declared capability states {member:?}, got \
                     {capability}"
                );
            }
            assert!(
                capability["definition"].is_object(),
                "case {extension:?}: a declared capability carries its specification, got \
                 {capability}"
            );
        }
        for interface in configuration["interfaces"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            assert_eq!(
                interface["id"].as_str().map(str::is_empty),
                Some(false),
                "case {extension:?}: a declared interface states its id, got {interface}"
            );
        }
    }
    assert!(
        links > 0,
        "the catalog publishes a documentation link for at least one of {published:?}, the \
         reads reported none"
    );
}

/// RULE: the catalog is published, immutable data, so reading it reports the same record
/// however often and in whatever order the releases are read — a read never changes what a
/// later caller sees.
#[tokio::test]
async fn reading_a_release_changes_nothing_a_later_reader_sees() {
    let router = emulator();
    for extension in published_ids(&router).await {
        let releases = released_versions(&router, &extension).await;
        let (_, first) = read_release(&router, &extension, None).await;
        // Read every other release in between, then the default release again.
        for item in &releases {
            let version = item["version"].as_str().unwrap_or_default();
            let (status, read) = read_release(&router, &extension, Some(version)).await;
            assert_eq!(status, 200, "case {extension:?} {version:?}: got {read}");
        }
        let (status, again) = read_release(&router, &extension, None).await;
        assert_eq!(status, 200, "case {extension:?}: re-read, got {status} {again}");
        assert_eq!(
            again, first,
            "case {extension:?}: the read reports the published record unchanged"
        );

        // The version history still reports the releases it did before the reads.
        let after = released_versions(&router, &extension).await;
        assert_eq!(
            after, releases,
            "case {extension:?}: reading a release leaves the history as it was"
        );
    }
}
