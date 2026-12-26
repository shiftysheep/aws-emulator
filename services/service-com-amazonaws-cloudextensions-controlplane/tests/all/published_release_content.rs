// SPDX-License-Identifier: CC0-1.0

//! The CONTENT the catalog publishes for a release: its prose, its documentation link and
//! the schema it declares.
//!
//! The rule under test: everything a release reports is published content held in the
//! catalog record — so it sits inside the constraints its member models, it states the rules
//! its declared schema encodes, and every reader of that release reports it identically,
//! whichever endpoint the request reached this emulator on and whether the release is
//! addressed by version or taken as the latest one.
//!
//! Driven from the catalog itself (`ListExtensions` for the ids, `ListExtensionVersions` for
//! the releases of each, `GetExtension` for the record), so every published release is a case
//! and nothing here restates the seeded content.

use serde_json::Value;

use crate::harness::{
    call, call_reaching, emulator, published_extension_ids, released_versions, uri_label, REGION,
};

/// A modelled text constraint: the inclusive length bounds, and whether the member's pattern
/// refuses a leading or trailing space.
///
/// The bounds are the ones the model declares for each member, read from the shapes the
/// output members target
/// (`smithy_query(query="shape", shape="Description_256,Description_2048,DisplayName,String_12_512,Url")`):
/// `DisplayName` len 1..64 (pattern `^[^\s\p{Cc}]([^\p{Cc}]*[^\s\p{Cc}])?$`),
/// `Description_256` len 1..256 (pattern `^[^ \p{Cc}][^\p{Cc}]*$`), `Description_2048`
/// len 1..2048, `String_12_512` len 12..512 and `Url` len 12..256.
struct TextBound {
    member: &'static str,
    min: usize,
    max: usize,
    /// Whether the member's modelled pattern refuses a value that starts with a space.
    no_leading_space: bool,
    /// Whether the member's modelled pattern refuses a value that ends with a space.
    no_trailing_space: bool,
}

/// The modelled bound of every text member a release reports.
const RELEASE_TEXT: &[TextBound] = &[
    TextBound {
        member: "displayName",
        min: 1,
        max: 64,
        no_leading_space: true,
        no_trailing_space: true,
    },
    TextBound {
        member: "overview",
        min: 1,
        max: 256,
        no_leading_space: true,
        no_trailing_space: false,
    },
    TextBound {
        member: "description",
        min: 1,
        max: 2048,
        no_leading_space: true,
        no_trailing_space: false,
    },
    TextBound {
        member: "releaseNotes",
        min: 12,
        max: 512,
        no_leading_space: false,
        no_trailing_space: false,
    },
    TextBound {
        member: "documentationLink",
        min: 12,
        max: 256,
        no_leading_space: false,
        no_trailing_space: false,
    },
];

/// The record `GetExtension` reports for one release, addressed by its version when `version`
/// names one and taken as the latest release when it does not.
async fn read_release(
    router: &::smithy_server_runtime::MultiServiceRouter,
    extension: &str,
    version: Option<&str>,
) -> Value {
    let uri = match version {
        Some(version) => format!(
            "/extensions/{}?version={}",
            uri_label(extension),
            uri_label(version)
        ),
        None => format!("/extensions/{}", uri_label(extension)),
    };
    let (status, read) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {extension:?} {version:?}: read the release, got {status} {read}"
    );
    read
}

/// Every (extension, version) the catalog publishes, in the order the listings report them.
async fn published_releases(
    router: &::smithy_server_runtime::MultiServiceRouter,
) -> Vec<(String, String)> {
    let mut releases = Vec::new();
    for extension in published_extension_ids(router).await {
        for item in released_versions(router, &extension).await {
            let version = item["version"]
                .as_str()
                .unwrap_or_else(|| panic!("a listed release states its version, got {item}"))
                .to_string();
            releases.push((extension.clone(), version));
        }
    }
    assert!(
        releases.len() > 1,
        "the seeded catalog publishes more than one release, got {releases:?}"
    );
    releases
}

/// RULE: every text a release publishes sits inside the length and the production the model
/// declares for the member that carries it — the catalog holds published content, not text
/// an answer composes.
///
/// One case per published release per member, so the rows span every extension, every
/// release of it and each of the five text members a release reports; a member a release
/// publishes nothing for is no case, since each is optional but for the display name.
#[tokio::test]
async fn every_text_a_release_publishes_is_inside_its_modelled_bound() {
    let router = emulator();
    for (extension, version) in published_releases(&router).await {
        let read = read_release(&router, &extension, Some(&version)).await;
        for bound in RELEASE_TEXT {
            let Some(text) = read[bound.member].as_str() else {
                assert!(
                    read[bound.member].is_null(),
                    "case {extension:?} {version:?}: {} is text or absent, got {read}",
                    bound.member
                );
                continue;
            };
            let length = text.chars().count();
            assert!(
                length >= bound.min && length <= bound.max,
                "case {extension:?} {version:?}: {} is {}..{} characters, got {length} in \
                 {text:?}",
                bound.member,
                bound.min,
                bound.max
            );
            if bound.no_leading_space {
                assert!(
                    !text.starts_with(' '),
                    "case {extension:?} {version:?}: {} admits no leading space, got {text:?}",
                    bound.member
                );
            }
            if bound.no_trailing_space {
                assert!(
                    !text.ends_with(' '),
                    "case {extension:?} {version:?}: {} admits no trailing space, got {text:?}",
                    bound.member
                );
            }
            assert!(
                !text.chars().any(|character| character.is_control()),
                "case {extension:?} {version:?}: {} carries no control character, got {text:?}",
                bound.member
            );
        }
    }
}

/// The number a description states after `phrase`, or `None` when it states none.
///
/// The descriptions are published prose, so the rule a bounded setting carries is written
/// into them in words ("Max is 4000 and default is 3000."); this reads the number back out so
/// it can be held against the definition the same release declares.
fn stated_number(description: &str, phrase: &str) -> Option<i64> {
    let lowered = description.to_lowercase();
    let at = lowered.find(phrase)? + phrase.len();
    let digits: String = lowered[at..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Every setting a configuration declares, including the members of a group setting, as
/// `(dotted id, setting)`.
fn declared_settings(configuration: &Value, prefix: &str) -> Vec<(String, Value)> {
    let mut declared = Vec::new();
    for setting in configuration["settings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let id = setting["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a declared setting states its id, got {setting}"));
        let path = match prefix.is_empty() {
            true => id.to_string(),
            false => format!("{prefix}.{id}"),
        };
        if let Some(group) = setting["definition"].get("group") {
            declared.extend(declared_settings(group, &path));
        }
        declared.push((path, setting.clone()));
    }
    declared
}

/// RULE: a setting's description states the rule its definition encodes, so where the
/// published text names the setting's maximum or its default, the declared definition carries
/// that same value — the prose a deployer reads and the schema a deployer is held to are one
/// published fact, not two.
///
/// Driven over every setting of every published release, so a release whose text and schema
/// drift apart fails here whichever extension declares it; a description that states neither
/// number constrains nothing and is skipped, and the assertion that at least one row stated a
/// rule keeps the test from passing vacuously.
#[tokio::test]
async fn a_bounded_settings_description_states_the_rule_its_definition_encodes() {
    let router = emulator();
    let mut stated = 0usize;
    for (extension, version) in published_releases(&router).await {
        let read = read_release(&router, &extension, Some(&version)).await;
        for (id, setting) in declared_settings(&read["configuration"], "") {
            let description = setting["description"].as_str().unwrap_or_default();
            let Some(integer) = setting["definition"].get("integer") else {
                continue;
            };
            for (phrase, member) in [("max is ", "max"), ("default is ", "default")] {
                let Some(number) = stated_number(description, phrase) else {
                    continue;
                };
                stated += 1;
                assert_eq!(
                    integer[member].as_i64(),
                    Some(number),
                    "case {extension:?} {version:?} {id:?}: the description states {phrase:?}\
                     {number}, the definition declares {}: {}",
                    member,
                    integer[member]
                );
            }
        }
    }
    assert!(
        stated > 0,
        "the published descriptions state the rules their definitions encode, none did"
    );
}

/// RULE: the published record of a release is the same for every reader — the two `GetExtension`
/// forms (the version named, and the same release taken as the latest), the catalog listing,
/// the version history, and a request that reached this emulator at another endpoint all
/// report one record, member for member.
///
/// One case per published extension: its latest release is the one every reader can be made to
/// report, and the summary members (`id`, `displayName`, `arn`, `version`, `overview`,
/// `documentationLink`, `releaseNotes`, `releasedAt`) are the ones they have in common.
#[tokio::test]
async fn every_reader_reports_one_published_record_for_a_release() {
    let router = emulator();
    // The members `ExtensionSummary` carries, which is what a listing reports and the subset
    // of `GetExtension`'s output a listing can be held against.
    let summary_members = [
        "id",
        "displayName",
        "arn",
        "version",
        "overview",
        "documentationLink",
        "releaseNotes",
        "releasedAt",
    ];
    let (_, listed) = call(&router, "GET", "/extensions", None).await;
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert!(
        items.len() > 1,
        "the seeded catalog publishes more than one extension, got {listed}"
    );
    for extension in published_extension_ids(&router).await {
        let latest = read_release(&router, &extension, None).await;
        let version = latest["version"].as_str().unwrap_or_default().to_string();
        // The same release, addressed by its version rather than taken as the latest.
        let by_version = read_release(&router, &extension, Some(&version)).await;
        assert_eq!(
            by_version, latest,
            "case {extension:?}: the release addressed by version is the record the latest \
             read reports"
        );
        // The same release, read by a client that reached this emulator at another endpoint.
        let (status, reached) = call_reaching(
            &router,
            REGION,
            "127.0.0.1:9297",
            "GET",
            &format!("/extensions/{}", uri_label(&extension)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {extension:?}: got {status} {reached}");
        assert_eq!(
            reached, latest,
            "case {extension:?}: the record does not depend on the endpoint the request \
             reached"
        );

        let item = items
            .iter()
            .find(|item| item["id"] == latest["id"])
            .unwrap_or_else(|| panic!("case {extension:?}: not listed in {listed}"));
        let history = released_versions(&router, &extension).await;
        let historic = history
            .iter()
            .find(|item| item["version"] == latest["version"])
            .unwrap_or_else(|| panic!("case {extension:?}: {version} not in {history:?}"));
        for member in summary_members {
            assert_eq!(
                item[member], latest[member],
                "case {extension:?}: the listed {member:?} is the one the read reports, got \
                 {item}"
            );
            assert_eq!(
                historic[member], latest[member],
                "case {extension:?}: the version history's {member:?} is the one the read \
                 reports, got {historic}"
            );
        }
    }
}
