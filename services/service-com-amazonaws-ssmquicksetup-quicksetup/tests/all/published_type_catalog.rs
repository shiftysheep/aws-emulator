// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the TYPE CATALOG this service publishes.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization and the handlers — so what is asserted is what a signed AWS SDK request
//! observes.
//!
//! The rule under test: `ListQuickSetupTypes` is the discovery call, so the catalog it
//! publishes is the whole set of configuration types this service offers, ordered by
//! `Type`, each entry reporting the newest version of that type's own published history —
//! and what it publishes is what the write paths resolve a version against, so every type
//! it lists can be created at the `LatestVersion` it advertises and a version it does not
//! publish for a type cannot be deployed. The catalog is a DISCOVERY catalog and not an
//! accepted-value set: the model constrains `ConfigurationDefinitionInput$Type` by its
//! `@pattern` alone, so a type the catalog does not list is created like any other.
//!
//! The published rows are written out in [`PUBLISHED_CATALOG`] (which names its source),
//! so this suite pins the catalog DATA as well as the RELATIONSHIP between the catalog and
//! the operations that read it: membership and version strings are catalog data, versioned
//! out of band from the model, which constrains neither. Entries the discovery call is
//! usually exercised with are not treated specially: every published type is driven
//! through the create and read back.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ssmquicksetup_quicksetup::state::{
    quick_setup_type_entry, type_version_order, QUICK_SETUP_TYPE_CATALOG, TYPE_VERSION_LATEST,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for.
const REGION: &str = "us-west-2";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ssmquicksetup_quicksetup::EmulatedService::new(engine),
    );
    router
}

/// A request signed for `ssm-quicksetup` in [`REGION`].
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("ssm-quicksetup.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDQUICKSETUP/20260101/{REGION}/ssm-quicksetup/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one call.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// Percent-encode a value for use as one `@httpLabel` path segment.
fn label(value: &str) -> String {
    value.replace('/', "%2F")
}

/// The `(Type, LatestVersion)` pairs `GET /listQuickSetupTypes` publishes, in the order
/// the response carries them.
async fn published(router: &MultiServiceRouter) -> Vec<(String, String)> {
    let (status, answer) = call(router, "GET", "/listQuickSetupTypes", None).await;
    assert_eq!(
        status, 200,
        "ListQuickSetupTypes must answer 200, got {status} / {answer:?}"
    );
    answer
        .get("QuickSetupTypeList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a QuickSetupTypeList, got {answer:?}"))
        .iter()
        .map(|entry| {
            let type_ = entry
                .get("Type")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("an entry must report its Type, got {entry:?}"));
            let version = entry
                .get("LatestVersion")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("an entry must report its LatestVersion, got {entry:?}")
                });
            (type_.to_string(), version.to_string())
        })
        .collect()
}

/// The whole catalog this service publishes, as `(Type, LatestVersion)` pairs in the
/// order the discovery call must serve them.
///
/// Written out here rather than read off `crate::state::QUICK_SETUP_TYPE_CATALOG`, so the
/// published DATA is under test and not only the handler's agreement with the table it
/// maps: a table that lost a type or fell behind on a version fails here. Source: the
/// catalog `ListQuickSetupTypes` answers for this service — membership and version
/// strings are catalog data the model constrains in no way (`smithy_query(query="shape",
/// shape="QuickSetupTypeOutput")` declares neither an enum nor a pattern), so the
/// published response is their only authority.
const PUBLISHED_CATALOG: &[(&str, &str)] = &[
    ("AWSQuickSetupType-CFGCPacks", "3.1"),
    ("AWSQuickSetupType-CFGRecording", "3.3"),
    ("AWSQuickSetupType-CWASetup", "1.3"),
    ("AWSQuickSetupType-DHMC", "2.2"),
    ("AWSQuickSetupType-DevOpsGuru", "3.0"),
    ("AWSQuickSetupType-Distributor", "4.3"),
    ("AWSQuickSetupType-JITNA", "1.1"),
    ("AWSQuickSetupType-PatchPolicy", "2.7"),
    ("AWSQuickSetupType-ResourceExplorer", "2.3"),
    ("AWSQuickSetupType-SSM", "3.0"),
    ("AWSQuickSetupType-SSMChangeMgr", "2.3"),
    ("AWSQuickSetupType-SSMHostMgmt", "5.3"),
    ("AWSQuickSetupType-SSMOpsCenter", "1.6"),
    ("AWSQuickSetupType-Scheduler", "4.2"),
];

/// The discovery call publishes exactly the catalog the service offers: every type it
/// supports, each with the version it publishes as that type's latest, in `Type` order —
/// and the same list on a second read, because the catalog is service data rather than
/// per-account state.
#[tokio::test]
async fn the_whole_published_catalog_is_served_in_type_order() {
    let router = emulator();
    let listed = published(&router).await;

    let expected: Vec<(String, String)> = PUBLISHED_CATALOG
        .iter()
        .map(|(type_, version)| ((*type_).to_string(), (*version).to_string()))
        .collect();
    assert_eq!(
        listed, expected,
        "the published catalog must be served in full, in Type order: expected \
         {expected:?}, got {listed:?}"
    );
    // The order the rows above are written in is `Type` order, so the table itself cannot
    // pin a wrong order: it is checked rather than assumed.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (index, (type_, _)) in PUBLISHED_CATALOG.iter().enumerate() {
        assert!(
            seen.insert(type_),
            "entry {index}: {type_:?} must be published once"
        );
        if let Some((previous, _)) = PUBLISHED_CATALOG.get(index.wrapping_sub(1)) {
            assert!(
                previous < type_,
                "entry {index}: expected Type order, but {previous:?} precedes {type_:?}"
            );
        }
    }

    // Every published version is one that type's own history offers, and the newest of
    // it: the catalog cannot advertise a version the write paths would refuse.
    for (type_, version) in PUBLISHED_CATALOG {
        let entry = quick_setup_type_entry(type_)
            .unwrap_or_else(|| panic!("case {type_}: the type must be one the service offers"));
        let newest = entry
            .versions
            .iter()
            .copied()
            .max_by_key(|published| {
                type_version_order(published)
                    .unwrap_or_else(|| panic!("case {type_}: {published:?} must be a numbered version"))
            })
            .unwrap_or_else(|| panic!("case {type_}: a type must publish at least one version"));
        assert_eq!(
            &newest, version,
            "case {type_}: expected the newest version of its own history {:?}, got {version:?}",
            entry.versions
        );
    }

    let again = published(&router).await;
    assert_eq!(
        again, listed,
        "two reads of the catalog must publish the same list, got {again:?} then {listed:?}"
    );
}

/// Every type the catalog publishes can be created at the `LatestVersion` it advertises,
/// and the created manager reports back that type and that version: the discovery call
/// and the write path read ONE catalog, so a client that pins what it discovered is never
/// refused for it.
#[tokio::test]
async fn every_published_type_can_be_created_at_the_version_the_catalog_advertises() {
    let router = emulator();
    let listed = published(&router).await;
    assert!(
        !listed.is_empty(),
        "the catalog must publish at least one type"
    );

    for (type_, version) in &listed {
        let case = format!("{type_} at {version}");
        let (status, answer) = call(
            &router,
            "POST",
            "/configurationManager",
            Some(&json!({
                "Name": "catalog",
                "ConfigurationDefinitions": [{
                    "Type": type_,
                    "TypeVersion": version,
                    // Every parameter that type's own documented table requires, plus
                    // somewhere to deploy to and the Region to deploy into: no case here
                    // is about those requirements.
                    "Parameters": super::type_parameter_fixtures::with_required_parameters(
                        type_,
                        json!({
                            "TargetOrganizationalUnits": "ou-1",
                            "TargetRegions": REGION,
                        }),
                    ),
                }],
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a definition of a published type at its published LatestVersion \
             must be accepted, got {status} / {answer:?}"
        );
        let manager_arn = answer
            .get("ManagerArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: expected a ManagerArn, got {answer:?}"))
            .to_string();

        let (status, read) = call(
            &router,
            "GET",
            &format!("/configurationManager/{}", label(&manager_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: GetConfigurationManager must succeed, got {status} / {read:?}"
        );
        let stored = read
            .get("ConfigurationDefinitions")
            .and_then(Value::as_array)
            .and_then(|definitions| definitions.first())
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected one stored definition, got {read:?}"));
        assert_eq!(
            stored.get("Type").and_then(Value::as_str),
            Some(type_.as_str()),
            "case {case}: expected the type the create named, got {stored:?}"
        );
        assert_eq!(
            stored.get("TypeVersion").and_then(Value::as_str),
            Some(version.as_str()),
            "case {case}: expected the version the catalog advertises, got {stored:?}"
        );
    }
}

/// The version one minor past `version`: a version no type can publish, because
/// [`PUBLISHED_CATALOG`] names each type's NEWEST, so nothing above it is published.
fn one_minor_past(case: &str, version: &str) -> String {
    let (major, minor) = type_version_order(version)
        .unwrap_or_else(|| panic!("case {case}: {version:?} must be a numbered version"));
    format!("{major}.{}", minor + 1)
}

/// The newest version the catalog publishes for a type is the one end of its accepted
/// `TypeVersion` set: the modelled `LATEST` alias resolves to exactly that version, and a
/// version one minor past it is published by nothing and refused.
///
/// Driven per published type from [`PUBLISHED_CATALOG`] — the written-out data rather
/// than whatever the catalog table happens to hold — so a type whose history stopped
/// short of its newest published revision fails here twice over: the alias would resolve
/// to the superseded version, and the newest one would be refused as unpublished.
#[tokio::test]
async fn the_newest_published_version_of_each_type_bounds_what_a_definition_may_name() {
    for &(type_, newest) in PUBLISHED_CATALOG {
        let case = format!("{type_} at {newest}");
        // One emulator per type, so no case observes another's writes.
        let router = emulator();
        let parameters = super::type_parameter_fixtures::with_required_parameters(
            type_,
            json!({
                "TargetOrganizationalUnits": "ou-1",
                "TargetRegions": REGION,
            }),
        );
        let definition = |named: &str| {
            json!({
                "Name": "catalog",
                "ConfigurationDefinitions": [{
                    "Type": type_,
                    "TypeVersion": named,
                    "Parameters": parameters,
                }],
            })
        };

        // The alias names whichever version this type publishes as its newest.
        let (status, answer) = call(
            &router,
            "POST",
            "/configurationManager",
            Some(&definition(TYPE_VERSION_LATEST)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a definition naming the modelled version alias must be accepted, got \
             {status} / {answer:?}"
        );
        let manager_arn = answer
            .get("ManagerArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: expected a ManagerArn, got {answer:?}"))
            .to_string();
        let (status, read) = call(
            &router,
            "GET",
            &format!("/configurationManager/{}", label(&manager_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: GetConfigurationManager must succeed, got {status} / {read:?}"
        );
        let stored = read
            .get("ConfigurationDefinitions")
            .and_then(Value::as_array)
            .and_then(|definitions| definitions.first())
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected one stored definition, got {read:?}"));
        assert_eq!(
            stored.get("TypeVersion").and_then(Value::as_str),
            Some(newest),
            "case {case}: the modelled alias must resolve to the newest published version \
             {newest:?}, got {stored:?}"
        );

        // One minor past that newest version is published by nothing.
        let past = one_minor_past(&case, newest);
        let (status, answer) = call(
            &router,
            "POST",
            "/configurationManager",
            Some(&definition(&past)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: {past:?} is past every version {type_} publishes and must be \
             refused, got {status} / {answer:?}"
        );
    }
}

/// A type the catalog does not publish is NOT refused: the model constrains
/// `ConfigurationDefinitionInput$Type` by its `@pattern` alone and declares no
/// unknown-type error for it, so such a definition is created and read back carrying the
/// type it named — including a value that is only a near-miss of a published type.
#[tokio::test]
async fn a_type_the_catalog_does_not_publish_is_still_created() {
    let router = emulator();
    let published_type = QUICK_SETUP_TYPE_CATALOG
        .last()
        .expect("the catalog publishes at least one type")
        .type_;

    let rows: Vec<(&str, String)> = vec![
        (
            "a type the catalog does not list",
            "AWSQuickSetupType-NoSuchTemplate".to_string(),
        ),
        (
            "a published type in another case",
            published_type.to_ascii_uppercase(),
        ),
        (
            "a published type with a trailing character",
            format!("{published_type}X"),
        ),
    ];

    for (case, type_) in rows {
        assert!(
            quick_setup_type_entry(&type_).is_none(),
            "case {case:?}: this row must name a type outside the published catalog, got \
             {type_:?}"
        );
        let (status, answer) = call(
            &router,
            "POST",
            "/configurationManager",
            Some(&json!({
                "Name": "catalog",
                "ConfigurationDefinitions": [{
                    "Type": type_,
                    "Parameters": { "TargetOrganizationalUnits": "ou-1", "TargetRegions": REGION },
                }],
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {type_:?} names no published type, which is no refusal, got \
             {status} / {answer:?}"
        );
        let manager_arn = answer["ManagerArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports an ARN, got {answer:?}"))
            .to_string();

        // Read back through the listing: the definition the create stored reports the type
        // the request named, so the manager really holds what it was created with.
        let (status, listed) = call(
            &router,
            "POST",
            "/listConfigurationManagers",
            Some(&json!({})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the listing must succeed, got {status} / {listed:?}"
        );
        let stored = listed["ConfigurationManagersList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {listed:?}"))
            .iter()
            .find(|summary| summary["ManagerArn"].as_str() == Some(manager_arn.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the created manager must be listed"))
            .clone();
        assert_eq!(
            stored["ConfigurationDefinitionSummaries"][0]["Type"].as_str(),
            Some(type_.as_str()),
            "case {case:?}: the stored definition must carry the type the create named, got \
             {stored:?}"
        );
    }
}
