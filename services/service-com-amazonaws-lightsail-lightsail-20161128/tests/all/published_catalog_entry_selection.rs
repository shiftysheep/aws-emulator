// SPDX-License-Identifier: CC0-1.0

//! The published catalogs as a CLIENT consumes them: every entry a catalog read
//! reports is an entry a create may name, and the figures that entry carries are
//! the ones the catalog publishes for it.
//!
//! The rule under test: a published catalog read reports the service's reference
//! data row by row — each `Bundle` at the figure published for its own `bundleId`
//! in its own column, each `RelationalDatabaseBlueprint` at the engine version
//! published for its own `blueprintId` with `engineVersionDescription` derived
//! from that version — and nothing the catalog publishes is unreachable: a client
//! that picks an id out of a catalog read and hands it to a create gets a
//! resource that reads back carrying that id and that entry's own data.
//! `RelationalDatabaseBlueprint$engineVersion` is "The database engine version for
//! the database blueprint (for example, `5.7.23`)" and
//! `RelationalDatabaseBlueprint$engineVersionDescription` is "The description of
//! the database engine version for the database blueprint"; `Bundle$price` is "The
//! price in US dollars (`5.0`) of the bundle"
//! (`smithy_query(query="shape",shape="RelationalDatabaseBlueprint,Bundle",model_path="services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json")`).
//! Neither catalog's CONTENTS are modelled, so which entries exist and what each
//! one publishes is recorded behaviour.
//!
//! The rows span what the rule generalises over: every blueprint the catalog
//! reports (both engines, every major version each engine publishes, the engine
//! default and the entries that are not), and the Windows column of the
//! memory-optimized plan family at every size a recorded answer prices it at.
//!
//! Every case goes through the same front door a client uses: `POST /` with an
//! `X-Amz-Target` of the operation and an `awsJson1_1` body.

use serde_json::{json, Value};

use crate::instance_lifecycle::Emulator;

/// The monthly figure the plan table publishes in the memory-optimized family's
/// WINDOWS column, by `bundleId`.
///
/// SOURCE: a recorded `GetBundles` answer, row by row — `m_large_win_1_0` at
/// $134, `m_xlarge_win_1_0` at $264, `m_2xlarge_win_1_0` at $524,
/// `m_4xlarge_win_1_0` at $1,044 and `m_8xlarge_win_1_0` at $2,104. The two
/// largest sizes of that column are priced by no recorded answer, so no figure is
/// pinned for them here; what holds of them is only the ordering every case below
/// asserts over the whole column.
const PUBLISHED_WINDOWS_PLANS: &[(&str, f64)] = &[
    ("m_large_win_1_0", 134.0),
    ("m_xlarge_win_1_0", 264.0),
    ("m_2xlarge_win_1_0", 524.0),
    ("m_4xlarge_win_1_0", 1_044.0),
    ("m_8xlarge_win_1_0", 2_104.0),
];

/// A blueprint of the Windows platform, which is the platform a plan of the
/// Windows column supports: "You can only launch a `WINDOWS` bundle on a blueprint
/// that supports the `WINDOWS` platform" (`Bundle$supportedPlatforms`).
const WINDOWS_BLUEPRINT: &str = "windows_server_2022";

/// The managed-database plan every blueprint case creates its database on: the
/// plan is not what these cases are about, so they all use one.
const DATABASE_BUNDLE: &str = "micro_1_0";

/// Whether a reported dollar figure is `expected`, to the cent.
fn is_price(reported: f64, expected: f64) -> bool {
    (reported - expected).abs() < 0.005
}

/// A string member of `value`, or a panic naming the case.
fn text(value: &Value, member: &str) -> String {
    value[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {value:?}: expected a string {member}"))
        .to_string()
}

/// Every entry of a paged catalog read, in page order.
async fn walk(emulator: &Emulator, operation: &str, list: &str, request: Value) -> Vec<Value> {
    let mut reported = Vec::new();
    let mut token: Option<String> = None;
    // A bound on the walk, so a token that never clears fails the case instead of
    // looping for ever.
    for _ in 0..32 {
        let mut body = request.clone();
        if let Some(token) = &token {
            body["pageToken"] = json!(token);
        }
        let answered = emulator.ok(operation, body).await;
        let page = answered[list]
            .as_array()
            .unwrap_or_else(|| panic!("case {request:?}: expected a {list} array, got {answered:?}"))
            .clone();
        reported.extend(page);
        token = answered["nextPageToken"].as_str().map(str::to_string);
        if token.is_none() {
            return reported;
        }
    }
    panic!("case {request:?}: the paged walk over {operation} did not finish");
}

/// RULE: every blueprint the catalog publishes is one `CreateRelationalDatabase`
/// may name, and the database it creates reads back carrying that blueprint's id,
/// engine and published engine version — so a client that discovers an engine
/// version in the catalog can provision it.
#[tokio::test]
async fn every_published_blueprint_creates_a_database_that_reads_back_its_published_version() {
    let emulator = Emulator::new();
    let catalog = walk(
        &emulator,
        "GetRelationalDatabaseBlueprints",
        "blueprints",
        json!({}),
    )
    .await;
    assert!(
        catalog.len() > 1,
        "case whole catalog: expected the published blueprint set, got {catalog:?}"
    );

    for blueprint in &catalog {
        let case = text(blueprint, "blueprintId");
        let engine = text(blueprint, "engine");
        let engine_version = text(blueprint, "engineVersion");
        let description = text(blueprint, "engineVersionDescription");

        // The description is DERIVED from the version the entry serves, so the two
        // never disagree: a client pinning a patch level reads the same figure
        // from either member.
        assert!(
            description.contains(&engine_version) && description.len() > engine_version.len(),
            "case {case}: expected engineVersionDescription to name the engine beside \
             {engine_version:?}, got {description:?}"
        );

        let name = format!("catalog-pick-{}", case.replace('_', "-"));
        emulator
            .ok(
                "CreateRelationalDatabase",
                json!({
                    "relationalDatabaseName": name,
                    "relationalDatabaseBlueprintId": case,
                    "relationalDatabaseBundleId": DATABASE_BUNDLE,
                    "masterDatabaseName": "appdb",
                    "masterUsername": "dbadmin",
                    "masterUserPassword": "Pw9#xZq!catalog",
                }),
            )
            .await;

        let database = emulator
            .ok(
                "GetRelationalDatabase",
                json!({"relationalDatabaseName": name}),
            )
            .await["relationalDatabase"]
            .clone();
        assert_eq!(
            database["relationalDatabaseBlueprintId"].as_str(),
            Some(case.as_str()),
            "case {case}: expected the database to report the blueprint it was created from, got \
             {database:?}"
        );
        assert_eq!(
            database["engine"].as_str(),
            Some(engine.as_str()),
            "case {case}: expected engine {engine:?}, got {database:?}"
        );
        assert_eq!(
            database["engineVersion"].as_str(),
            Some(engine_version.as_str()),
            "case {case}: expected the catalog's engineVersion {engine_version:?}, got \
             {database:?}"
        );
    }
}

/// RULE: the memory-optimized family's Windows column reports the figure
/// published for each of its own rows — above that row's Linux/Unix figure and
/// above the Windows row below it — and every row of it is a plan
/// `CreateInstances` may name for a Windows blueprint.
#[tokio::test]
async fn every_published_windows_plan_carries_its_own_figure_and_can_be_created_on() {
    let emulator = Emulator::new();
    let reported = walk(&emulator, "GetBundles", "bundles", json!({})).await;

    let plan = |bundle_id: &str| -> Value {
        reported
            .iter()
            .find(|bundle| bundle["bundleId"].as_str() == Some(bundle_id))
            .unwrap_or_else(|| panic!("case {bundle_id}: expected the catalog to publish this plan"))
            .clone()
    };
    let price = |bundle_id: &str| -> f64 {
        let bundle = plan(bundle_id);
        bundle["price"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {bundle_id}: expected a price, got {bundle:?}"))
    };

    // Each recorded row carries its own published figure.
    for (bundle_id, want) in PUBLISHED_WINDOWS_PLANS {
        let got = price(bundle_id);
        assert!(
            is_price(got, *want),
            "case {bundle_id}: expected the published Windows figure {want}, got {got}"
        );
    }

    // And the whole column — the recorded rows and the two above them — is
    // ordered: a Windows plan costs more than its own Linux/Unix row, and a
    // larger size more than the size below it.
    let column: Vec<String> = reported
        .iter()
        .filter(|bundle| bundle["supportedPlatforms"] == json!(["WINDOWS"]))
        .filter_map(|bundle| bundle["bundleId"].as_str().map(str::to_string))
        .filter(|bundle_id| bundle_id.starts_with("m_"))
        .collect();
    assert!(
        column.len() > PUBLISHED_WINDOWS_PLANS.len(),
        "case the memory-optimized Windows column: expected every published size, got {column:?}"
    );
    let mut previous: Option<(String, f64)> = None;
    for bundle_id in &column {
        let windows = price(bundle_id);
        let linux_id = bundle_id.replace("_win_", "_");
        let linux = price(&linux_id);
        assert!(
            windows > linux,
            "case {bundle_id}: a Windows plan carries a licence, so it costs more than \
             {linux_id} at {linux}, got {windows}"
        );
        if let Some((smaller_id, smaller)) = &previous {
            assert!(
                windows > *smaller,
                "case {bundle_id}: expected more than {smaller_id} at {smaller}, got {windows}"
            );
        }
        previous = Some((bundle_id.clone(), windows));
    }

    // Every published row is a plan a create may name for a Windows blueprint,
    // and the instance reads back on the plan it was created on.
    for (index, (bundle_id, _)) in PUBLISHED_WINDOWS_PLANS.iter().enumerate() {
        let name = format!("catalog-plan-{index}");
        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [name],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": WINDOWS_BLUEPRINT,
                    "bundleId": bundle_id,
                }),
            )
            .await;
        let instance = emulator
            .ok("GetInstance", json!({"instanceName": name}))
            .await["instance"]
            .clone();
        assert_eq!(
            instance["bundleId"].as_str(),
            Some(*bundle_id),
            "case {bundle_id}: expected the instance to report the plan it runs on, got \
             {instance:?}"
        );
    }
}
