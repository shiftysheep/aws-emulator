// SPDX-License-Identifier: CC0-1.0

//! End-to-end behaviour of the Device Farm **device** surface: the fleet the service
//! publishes (`ListDevices`, `GetDevice`) and the **device pools** a caller builds over it
//! (`CreateDevicePool`, `GetDevicePool`).
//!
//! Every case drives the real wire path through the shared harness in
//! [`crate::projects`] — `POST /` with `X-Amz-Target: DeviceFarm_20150623.<Operation>`
//! through the multi-service router — so what is asserted is what an SDK client sees.
//!
//! The tables below span the classes the rules generalise over: how many rules the request
//! carries (none, one, several), which rule members are present, which attribute/operator
//! pair each rule uses, whether a device ceiling was asked for and its value, the name and
//! description at their modelled length bounds, the type reported for a created pool, and
//! the region the request is signed for (including none at all). For the fleet, they span
//! every filter attribute against every operator, each operator's value count, and the
//! selection each attribute/operator pair expresses.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::projects::{arn_of, error_code, foreign_arn, resource_id, Emulator, DEFAULT_REGION, REGION};

/// The members a `DevicePool` response carries besides its ARN, so a row asserts the WHOLE
/// reported pool rather than the one member it varies. From
/// `smithy_query(query="shape",shape="DevicePool")`.
const POOL_MEMBERS: [&str; 5] = ["name", "description", "type", "rules", "maxDevices"];

/// The resource type a device-pool ARN carries, as it appears in the ARN's resource field.
const DEVICE_POOL_TYPE: &str = "devicepool";

/// Rules spanning the attribute/operator pairs the model declares, one row per form a rule
/// can take.
///
/// The attributes and operators are the model's own enum values, read with
/// `smithy_query(query="shape",shape="DeviceAttribute,RuleOperator")`: `DeviceAttribute` is
/// one of ARN, PLATFORM, FORM_FACTOR, MANUFACTURER, REMOTE_ACCESS_ENABLED,
/// REMOTE_DEBUG_ENABLED, APPIUM_VERSION, INSTANCE_ARN, INSTANCE_LABELS, FLEET_TYPE,
/// OS_VERSION, MODEL, AVAILABILITY, and `RuleOperator` one of EQUALS, LESS_THAN,
/// LESS_THAN_OR_EQUALS, GREATER_THAN, GREATER_THAN_OR_EQUALS, IN, NOT_IN, CONTAINS. A rule
/// value is a stringified attribute value, so it is a plain string on the wire.
fn rule_catalog() -> Vec<Value> {
    vec![
        json!({ "attribute": "PLATFORM", "operator": "EQUALS", "value": "\"ANDROID\"" }),
        json!({ "attribute": "OS_VERSION", "operator": "GREATER_THAN_OR_EQUALS", "value": "\"11\"" }),
        json!({ "attribute": "FORM_FACTOR", "operator": "NOT_IN", "value": "[\"TABLET\"]" }),
        json!({ "attribute": "AVAILABILITY", "operator": "EQUALS", "value": "\"HIGHLY_AVAILABLE\"" }),
        json!({ "attribute": "INSTANCE_LABELS", "operator": "CONTAINS", "value": "\"golden\"" }),
        json!({ "attribute": "MANUFACTURER", "operator": "IN", "value": "[\"Google\",\"Samsung\"]" }),
        json!({ "attribute": "REMOTE_ACCESS_ENABLED", "operator": "EQUALS", "value": "\"true\"" }),
        json!({ "attribute": "MODEL", "operator": "LESS_THAN", "value": "\"Pixel 9\"" }),
    ]
}

/// The first `n` rules of [`rule_catalog`], for the list-size rows.
fn rules(n: usize) -> Value {
    Value::Array(rule_catalog().into_iter().take(n).collect())
}

/// The pool a `CreateDevicePool` request resolves to, patched with whatever the row expects
/// differently.
///
/// A created pool's type is `PRIVATE` — one of the two `DevicePoolType` values, the model
/// documenting `CURATED` as "a device pool that is created and managed by AWS Device Farm"
/// and `PRIVATE` as one "created and managed by the device pool developer".
fn expected_pool(name: &str, rules: Value, patches: Value) -> Value {
    let mut pool = json!({ "name": name, "type": "PRIVATE", "rules": rules });
    for (member, value) in patches
        .as_object()
        .unwrap_or_else(|| panic!("the patch is an object: {patches}"))
    {
        pool[member] = value.clone();
    }
    pool
}

/// CreateDevicePool mints a pool under an existing project, keeps the caller's rules and
/// device ceiling exactly as supplied, classifies the pool as PRIVATE, and GetDevicePool
/// answers with the IDENTICAL stored pool.
#[tokio::test]
async fn created_device_pools_are_persisted_and_read_back_identically() {
    let emu = Emulator::new();

    // (case, signing region, CreateDevicePool input beyond projectArn, expected pool)
    let cases: Vec<(String, Option<&str>, Value, Value)> = vec![
        (
            "only the required members, with an empty rule list".to_string(),
            REGION,
            json!({ "name": "no-rules", "rules": [] }),
            expected_pool("no-rules", json!([]), json!({})),
        ),
        (
            "a single rule, no device ceiling".to_string(),
            REGION,
            json!({ "name": "one-rule", "rules": rules(1) }),
            expected_pool("one-rule", rules(1), json!({})),
        ),
        (
            "every attribute/operator pair in the catalog, in order".to_string(),
            REGION,
            json!({ "name": "every-rule", "rules": rules(8) }),
            expected_pool("every-rule", rules(8), json!({})),
        ),
        (
            "the same rules in the REVERSE order: the order asked for is kept".to_string(),
            REGION,
            json!({
                "name": "reversed-rules",
                "rules": Value::Array(rule_catalog().into_iter().rev().collect())
            }),
            expected_pool(
                "reversed-rules",
                Value::Array(rule_catalog().into_iter().rev().collect()),
                json!({}),
            ),
        ),
        (
            "a rule carrying only its attribute: the absent members stay absent".to_string(),
            REGION,
            json!({ "name": "partial-rule", "rules": [{ "attribute": "FLEET_TYPE" }] }),
            expected_pool(
                "partial-rule",
                json!([{ "attribute": "FLEET_TYPE" }]),
                json!({}),
            ),
        ),
        (
            "a rule carrying only its value".to_string(),
            Some("eu-west-1"),
            json!({ "name": "value-only-rule", "rules": [{ "value": "\"PUBLIC\"" }] }),
            expected_pool(
                "value-only-rule",
                json!([{ "value": "\"PUBLIC\"" }]),
                json!({}),
            ),
        ),
        (
            "a device ceiling of one device".to_string(),
            REGION,
            json!({ "name": "single-device", "rules": rules(2), "maxDevices": 1 }),
            expected_pool("single-device", rules(2), json!({ "maxDevices": 1 })),
        ),
        (
            "a device ceiling far above any fleet".to_string(),
            Some("ap-south-1"),
            json!({ "name": "wide-open", "rules": rules(3), "maxDevices": 2_147_483_647_i64 }),
            expected_pool(
                "wide-open",
                rules(3),
                json!({ "maxDevices": 2_147_483_647_i64 }),
            ),
        ),
        (
            "a device ceiling of zero: the number asked for is reported, not replaced"
                .to_string(),
            REGION,
            json!({ "name": "zero-devices", "rules": rules(1), "maxDevices": 0 }),
            expected_pool("zero-devices", rules(1), json!({ "maxDevices": 0 })),
        ),
        (
            "a description, and an empty name (modelled Name length minimum of 0)".to_string(),
            REGION,
            json!({ "name": "", "rules": rules(2), "description": "the android phones" }),
            expected_pool(
                "",
                rules(2),
                json!({ "description": "the android phones" }),
            ),
        ),
        (
            "name and description at their modelled length maxima (256 and 16384)".to_string(),
            REGION,
            json!({
                "name": "n".repeat(256),
                "rules": rules(1),
                "description": "d".repeat(16384),
                "maxDevices": 5
            }),
            expected_pool(
                &"n".repeat(256),
                rules(1),
                json!({ "description": "d".repeat(16384), "maxDevices": 5 }),
            ),
        ),
        (
            "unsigned request: the ARN carries the default region".to_string(),
            None,
            json!({ "name": "unsigned-caller", "rules": rules(1) }),
            expected_pool("unsigned-caller", rules(1), json!({})),
        ),
    ];

    let mut arns: BTreeSet<String> = BTreeSet::new();
    for (case, region, input, expected) in &cases {
        // The owning project is created by the SAME caller, so its ARN and the pool's
        // share a region.
        let (status, response) = emu
            .call("CreateProject", *region, &json!({ "name": "device-pool-owner" }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateProject to answer 200, got {status:?} with {response}"
        );
        let project_arn = arn_of(&response["project"]);

        let mut request = input.clone();
        request["projectArn"] = json!(project_arn);
        let (status, response) = emu.call("CreateDevicePool", *region, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDevicePool to answer 200, got {status:?} with \
             {response}"
        );

        let pool = response["devicePool"].clone();
        let arn = arn_of(&pool);
        let expected_prefix = format!(
            "arn:aws:devicefarm:{}:{}:{DEVICE_POOL_TYPE}:{}/",
            region.unwrap_or(DEFAULT_REGION),
            engine::EMULATOR_ACCOUNT_ID,
            resource_id(&project_arn)
        );
        assert!(
            arn.starts_with(&expected_prefix),
            "case {case:?}: expected an ARN starting {expected_prefix:?}, got {arn:?}"
        );
        assert!(
            arn.len() >= 32 && arn.len() <= 1011,
            "case {case:?}: expected the ARN within the modelled length 32..1011, got {:?}",
            arn.len()
        );
        assert!(
            arns.insert(arn.clone()),
            "case {case:?}: expected a fresh ARN, got one already minted: {arn:?}"
        );

        for member in POOL_MEMBERS {
            assert_eq!(
                pool[member], expected[member],
                "case {case:?}: expected {member} {:?}, got {:?}",
                expected[member], pool[member]
            );
        }

        // The round trip: GetDevicePool reports the persisted record, byte for byte, and
        // reading it twice cannot change what the next caller sees.
        for attempt in 1..=2 {
            let (status, response) = emu
                .call("GetDevicePool", REGION, &json!({ "arn": arn }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} read {attempt}: expected GetDevicePool to answer 200, got \
                 {status:?} with {response}"
            );
            assert_eq!(
                response["devicePool"], pool,
                "case {case:?} read {attempt}: expected GetDevicePool to return {pool}, got {}",
                response["devicePool"]
            );
        }
    }
}

/// A device pool is a resource of its own: deleting the project it was created in releases
/// the project only, so every pool created under it still reads back unchanged, and a new
/// pool can still be created under that released project's ARN — the create is judged on
/// the ARN's form, not on the project record still being there.
#[tokio::test]
async fn device_pools_outlive_the_project_they_were_created_in() {
    let emu = Emulator::new();
    let project_arn = arn_of(&emu.create(&json!({ "name": "doomed-parent" })).await);

    // (case, CreateDevicePool input beyond projectArn)
    let inputs: Vec<(&str, Value)> = vec![
        ("a pool with no rules", json!({ "name": "survivor-a", "rules": [] })),
        (
            "a pool with rules and a ceiling",
            json!({ "name": "survivor-b", "rules": rules(4), "maxDevices": 7 }),
        ),
        (
            "a pool with a description",
            json!({ "name": "survivor-c", "rules": rules(1), "description": "kept after delete" }),
        ),
    ];

    let mut created: Vec<(&str, String, Value)> = Vec::new();
    for (case, input) in &inputs {
        let mut request = input.clone();
        request["projectArn"] = json!(project_arn);
        let (status, response) = emu.call("CreateDevicePool", REGION, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDevicePool to answer 200, got {status:?} with \
             {response}"
        );
        let pool = response["devicePool"].clone();
        created.push((case, arn_of(&pool), pool));
    }

    let (status, response) = emu
        .call("DeleteProject", REGION, &json!({ "arn": project_arn }))
        .await;
    assert_eq!(
        status, 200,
        "case deleting the parent project: expected 200, got {status:?} with {response}"
    );

    for (case, arn, pool) in &created {
        let (status, response) = emu
            .call("GetDevicePool", REGION, &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} after the parent project was deleted: expected 200, got {status:?} \
             with {response}"
        );
        assert_eq!(
            response["devicePool"], *pool,
            "case {case:?} after the parent project was deleted: expected {pool}, got {}",
            response["devicePool"]
        );
    }

    // The project record really is gone — and a pool is still minted under its id, because
    // a device pool's identity is the project id its ARN carries and nothing of the
    // project record is read.
    let (status, response) = emu
        .call(
            "CreateDevicePool",
            REGION,
            &json!({ "projectArn": project_arn, "name": "after-the-project", "rules": [] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case a new pool for the released project: expected 200, got {status:?} with {response}"
    );
    let orphan_arn = arn_of(&response["devicePool"]);
    let expected_prefix = format!(
        "arn:aws:devicefarm:us-west-2:{}:{DEVICE_POOL_TYPE}:{}/",
        engine::EMULATOR_ACCOUNT_ID,
        resource_id(&project_arn)
    );
    assert!(
        orphan_arn.starts_with(&expected_prefix),
        "case a new pool for the released project: expected an ARN starting \
         {expected_prefix:?}, got {orphan_arn:?}"
    );

    let (status, response) = emu
        .call("GetProject", REGION, &json!({ "arn": project_arn }))
        .await;
    assert_eq!(
        status, 400,
        "case the released project itself: expected a 400 refusal, got {status:?} with {response}"
    );
    assert_eq!(
        error_code(&response),
        "NotFoundException",
        "case the released project itself: expected NotFoundException, got {response}"
    );
}

/// Two pools created with the same name in the same project are different resources: each
/// gets its own ARN and reports its own rules.
#[tokio::test]
async fn pools_sharing_a_name_are_distinct_resources() {
    let emu = Emulator::new();
    let project_arn = arn_of(&emu.create(&json!({ "name": "shared-pool-names" })).await);

    let mut created: Vec<(i64, String, Value)> = Vec::new();
    for max_devices in [1_i64, 4] {
        let (status, response) = emu
            .call(
                "CreateDevicePool",
                REGION,
                &json!({
                    "projectArn": project_arn,
                    "name": "same-name",
                    "rules": rules(1),
                    "maxDevices": max_devices
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case maxDevices {max_devices}: expected 200, got {status:?} with {response}"
        );
        let pool = response["devicePool"].clone();
        created.push((max_devices, arn_of(&pool), pool));
    }

    assert_ne!(
        created[0].1, created[1].1,
        "expected two distinct ARNs for two pools sharing a name, got {:?} twice",
        created[0].1
    );
    for (max_devices, arn, pool) in &created {
        let (status, response) = emu
            .call("GetDevicePool", REGION, &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case maxDevices {max_devices}: expected 200, got {status:?} with {response}"
        );
        assert_eq!(
            response["devicePool"], *pool,
            "case maxDevices {max_devices}: expected {pool}, got {}",
            response["devicePool"]
        );
        assert_eq!(
            response["devicePool"]["maxDevices"].as_i64(),
            Some(*max_devices),
            "case maxDevices {max_devices}: expected maxDevices {max_devices}, got {:?}",
            response["devicePool"]["maxDevices"]
        );
    }
}

/// Every way a device-pool request can name a resource that is not there is refused with
/// the modelled HTTP 400 — never a 501 and never a 200: `ArgumentException` for an ARN that
/// does not name the resource type the member expects, and `NotFoundException` for a
/// well-formed device-pool ARN the store has no record for. A `projectArn` naming a project
/// the store does not hold is NOT one of these: a pool is minted under the project id the
/// ARN carries, which [`device_pools_outlive_the_project_they_were_created_in`] and
/// [`crate::reference_checks`] cover.
#[tokio::test]
async fn device_pool_requests_naming_absent_resources_are_refused() {
    let emu = Emulator::new();
    let project_arn = arn_of(&emu.create(&json!({ "name": "pool-refusals" })).await);
    let pool_arn = {
        let (status, response) = emu
            .call(
                "CreateDevicePool",
                REGION,
                &json!({ "projectArn": project_arn, "name": "present", "rules": rules(1) }),
            )
            .await;
        assert_eq!(status, 200, "CreateDevicePool answered {status}: {response}");
        arn_of(&response["devicePool"])
    };

    // (case, operation, request, expected error code)
    let cases: Vec<(String, &str, Value, &str)> = vec![
        (
            "CreateDevicePool given an upload ARN".to_string(),
            "CreateDevicePool",
            json!({ "projectArn": foreign_arn("upload"), "name": "wrong-type", "rules": [] }),
            "ArgumentException",
        ),
        (
            "CreateDevicePool given a device-pool ARN".to_string(),
            "CreateDevicePool",
            json!({ "projectArn": pool_arn.clone(), "name": "wrong-type", "rules": [] }),
            "ArgumentException",
        ),
        (
            "GetDevicePool for a device-pool ARN no pool has".to_string(),
            "GetDevicePool",
            json!({ "arn": foreign_arn(DEVICE_POOL_TYPE) }),
            "NotFoundException",
        ),
        (
            "GetDevicePool given the owning project's ARN".to_string(),
            "GetDevicePool",
            json!({ "arn": project_arn.clone() }),
            "ArgumentException",
        ),
        (
            "GetDevicePool given a network-profile ARN".to_string(),
            "GetDevicePool",
            json!({ "arn": foreign_arn("networkprofile") }),
            "ArgumentException",
        ),
    ];

    for (case, op, request, expected_code) in &cases {
        let (status, response) = emu.call(op, REGION, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status:?} with {response}"
        );
        assert_eq!(
            error_code(&response),
            *expected_code,
            "case {case:?}: expected {expected_code}, got {response}"
        );
    }

    // The refused calls changed nothing: the one pool that exists still reads back.
    let (status, response) = emu
        .call("GetDevicePool", REGION, &json!({ "arn": pool_arn }))
        .await;
    assert_eq!(
        status, 200,
        "case the surviving pool after every refusal: expected 200, got {status:?} with \
         {response}"
    );
    assert_eq!(
        response["devicePool"]["name"],
        json!("present"),
        "case the surviving pool after every refusal: expected name \"present\", got {}",
        response["devicePool"]["name"]
    );
}

// ---------------------------------------------------------------------------------------
// The published device fleet: `ListDevices` and `GetDevice`.
// ---------------------------------------------------------------------------------------

/// The resource type a device ARN carries, as it appears in the ARN's resource field.
const DEVICE_TYPE: &str = "device";

/// The members every device of the published fleet reports, so a case asserts the device
/// rather than the one member it looked at. From `smithy_query(query="shape",shape="Device")`.
const DEVICE_MEMBERS: [&str; 12] = [
    "name",
    "manufacturer",
    "model",
    "modelId",
    "formFactor",
    "platform",
    "type",
    "os",
    "cpu",
    "resolution",
    "fleetType",
    "availability",
];

/// Every `DeviceFilterAttribute` the model names, with the operators that attribute supports.
///
/// A CATALOG written out here rather than asked of the implementation: both columns are the
/// model's own, the attributes from
/// `smithy_query(query="shape",shape="DeviceFilterAttribute")` and each row's operators from
/// the "Supported operators" its documentation states
/// (`smithy_query(query="doc",shape="DeviceFilter",member="attribute")`).
const FILTER_SUPPORT: [(&str, &[&str]); 13] = [
    ("ARN", &["EQUALS", "IN", "NOT_IN"]),
    ("PLATFORM", &["EQUALS"]),
    (
        "OS_VERSION",
        &[
            "EQUALS",
            "GREATER_THAN",
            "GREATER_THAN_OR_EQUALS",
            "IN",
            "LESS_THAN",
            "LESS_THAN_OR_EQUALS",
            "NOT_IN",
        ],
    ),
    ("MODEL", &["CONTAINS", "EQUALS", "IN", "NOT_IN"]),
    ("AVAILABILITY", &["EQUALS"]),
    ("FORM_FACTOR", &["EQUALS"]),
    ("DEVICE_TYPE", &["EQUALS"]),
    ("MANUFACTURER", &["EQUALS", "IN", "NOT_IN"]),
    ("REMOTE_ACCESS_ENABLED", &["EQUALS"]),
    ("REMOTE_DEBUG_ENABLED", &["EQUALS"]),
    ("INSTANCE_ARN", &["EQUALS", "IN", "NOT_IN"]),
    ("INSTANCE_LABELS", &["CONTAINS"]),
    ("FLEET_TYPE", &["EQUALS"]),
];

/// Every `RuleOperator` the model names, from
/// `smithy_query(query="shape",shape="RuleOperator")`.
const OPERATORS: [&str; 8] = [
    "EQUALS",
    "LESS_THAN",
    "LESS_THAN_OR_EQUALS",
    "GREATER_THAN",
    "GREATER_THAN_OR_EQUALS",
    "IN",
    "NOT_IN",
    "CONTAINS",
];

/// One device filter on the wire.
fn device_filter(attribute: &str, operator: &str, values: &[&str]) -> Value {
    json!({ "attribute": attribute, "operator": operator, "values": values })
}

/// The devices `ListDevices` answers for `request`, which must be a success.
async fn listed_devices(emu: &Emulator, case: &str, request: &Value) -> Vec<Value> {
    let (status, response) = emu.call("ListDevices", REGION, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDevices to answer 200, got {status:?} with {response}"
    );
    response["devices"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the response carries no devices: {response}"))
        .clone()
}

/// The components of a dotted version number, for the oracle the OS_VERSION rows compare
/// against: this test orders versions by their own numbering, independently of how the
/// handler does it.
fn version_cmp(left: &str, right: &str) -> Ordering {
    let parts = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (mut left, mut right) = (parts(left), parts(right));
    let width = left.len().max(right.len());
    left.resize(width, 0);
    right.resize(width, 0);
    left.cmp(&right)
}

/// A device's member as a `&str`, for the predicates below.
fn member(device: &Value, name: &str) -> String {
    device[name]
        .as_str()
        .unwrap_or_else(|| panic!("device carries no {name}: {device}"))
        .to_string()
}

/// RULE: `ListDevices` reports the devices of the fleet the service publishes, in the region
/// the request is signed for, and every device it reports resolves through `GetDevice` to the
/// IDENTICAL device — reading one, or listing them twice, changes nothing a later caller
/// sees.
#[tokio::test]
async fn the_published_fleet_is_listed_and_every_device_reads_back() {
    let emu = Emulator::new();
    let devices = listed_devices(&emu, "the whole fleet", &json!({})).await;
    assert!(
        !devices.is_empty(),
        "case the whole fleet: expected the service to publish devices, got none"
    );
    let (_, response) = emu.call("ListDevices", REGION, &json!({})).await;
    assert_eq!(
        response["nextToken"],
        Value::Null,
        "case the whole fleet: expected one page to carry it, got a nextToken: {}",
        response["nextToken"]
    );

    let expected_prefix = format!(
        "arn:aws:devicefarm:us-west-2:{}:{DEVICE_TYPE}:",
        engine::EMULATOR_ACCOUNT_ID
    );
    let mut arns: BTreeSet<String> = BTreeSet::new();
    for device in &devices {
        let arn = arn_of(device);
        assert!(
            arn.starts_with(&expected_prefix),
            "case {arn:?}: expected an ARN starting {expected_prefix:?}, got {arn:?}"
        );
        assert!(
            arn.len() >= 32 && arn.len() <= 1011,
            "case {arn:?}: expected the modelled ARN length 32..1011, got {}",
            arn.len()
        );
        assert!(
            arns.insert(arn.clone()),
            "case {arn:?}: expected each device to carry its own ARN, got one twice"
        );
        for name in DEVICE_MEMBERS {
            assert!(
                !device[name].is_null(),
                "case {arn:?}: expected the device to report {name}, got {device}"
            );
        }
        // An account owns no instance of a device the service publishes to every account.
        assert_eq!(
            device["instances"],
            json!([]),
            "case {arn:?}: expected no device instances, got {}",
            device["instances"]
        );

        // The round trip: GetDevice reports the same device, and a second read answers
        // identically.
        for attempt in 1..=2 {
            let (status, response) = emu.call("GetDevice", REGION, &json!({ "arn": arn })).await;
            assert_eq!(
                status, 200,
                "case {arn:?} read {attempt}: expected GetDevice to answer 200, got {status:?} \
                 with {response}"
            );
            assert_eq!(
                response["device"], *device,
                "case {arn:?} read {attempt}: expected {device}, got {}",
                response["device"]
            );
        }
    }

    // Every read above left the fleet as it was.
    let again = listed_devices(&emu, "the whole fleet, listed again", &json!({})).await;
    assert_eq!(
        again, devices,
        "case the whole fleet, listed again: expected the identical fleet, got {again:?}"
    );

    // The fleet is published per region, exactly as every other Device Farm ARN names the
    // region its resource lives in — the same devices, under that region's ARNs.
    for region in [Some("eu-central-1"), None] {
        let case = format!("the fleet in region {region:?}");
        let (status, response) = emu.call("ListDevices", region, &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status:?} with {response}"
        );
        let elsewhere = response["devices"].as_array().cloned().unwrap_or_default();
        let ids: Vec<String> = elsewhere.iter().map(|d| resource_id(&arn_of(d))).collect();
        let expected_ids: Vec<String> = devices.iter().map(|d| resource_id(&arn_of(d))).collect();
        assert_eq!(
            ids, expected_ids,
            "case {case:?}: expected the same devices, got {ids:?}"
        );
        let expected_prefix = format!(
            "arn:aws:devicefarm:{}:{}:{DEVICE_TYPE}:",
            region.unwrap_or(DEFAULT_REGION),
            engine::EMULATOR_ACCOUNT_ID
        );
        for device in &elsewhere {
            let arn = arn_of(device);
            assert!(
                arn.starts_with(&expected_prefix),
                "case {case:?}: expected an ARN starting {expected_prefix:?}, got {arn:?}"
            );
        }
    }
}

/// RULE: each filter selects the devices whose named attribute relates to the filter's values
/// under the filter's operator — equality for `EQUALS`, set membership for `IN`/`NOT_IN`, a
/// SUBSTRING for `CONTAINS`, and, for `OS_VERSION`, the ordering of the version's own
/// numbering — and several filters NARROW, so a device is reported only when every one of
/// them selects it.
///
/// Each row's expectation is computed from the UNFILTERED answer by this test's own
/// predicate, so no row restates the fleet.
#[tokio::test]
async fn filters_select_the_devices_their_attribute_and_operator_name() {
    let emu = Emulator::new();
    let all = listed_devices(&emu, "the whole fleet", &json!({})).await;
    let one_arn = arn_of(&all[0]);
    let one_model = member(&all[0], "model");

    type Predicate = Box<dyn Fn(&Value) -> bool>;
    // (case, filters, the predicate the selected devices satisfy, may select nothing)
    let cases: Vec<(String, Value, Predicate, bool)> = vec![
        (
            "PLATFORM EQUALS one platform".to_string(),
            json!([device_filter("PLATFORM", "EQUALS", &["ANDROID"])]),
            Box::new(|device| member(device, "platform") == "ANDROID"),
            false,
        ),
        (
            "PLATFORM EQUALS the other platform".to_string(),
            json!([device_filter("PLATFORM", "EQUALS", &["IOS"])]),
            Box::new(|device| member(device, "platform") == "IOS"),
            false,
        ),
        (
            "FORM_FACTOR EQUALS TABLET".to_string(),
            json!([device_filter("FORM_FACTOR", "EQUALS", &["TABLET"])]),
            Box::new(|device| member(device, "formFactor") == "TABLET"),
            false,
        ),
        (
            "DEVICE_TYPE EQUALS VIRTUAL".to_string(),
            json!([device_filter("DEVICE_TYPE", "EQUALS", &["VIRTUAL"])]),
            Box::new(|device| member(device, "type") == "VIRTUAL"),
            false,
        ),
        (
            "AVAILABILITY EQUALS BUSY".to_string(),
            json!([device_filter("AVAILABILITY", "EQUALS", &["BUSY"])]),
            Box::new(|device| member(device, "availability") == "BUSY"),
            false,
        ),
        (
            "AVAILABILITY EQUALS a value no device has".to_string(),
            json!([device_filter("AVAILABILITY", "EQUALS", &["NOT_AN_AVAILABILITY"])]),
            Box::new(|_| false),
            true,
        ),
        (
            "MANUFACTURER IN a set of two".to_string(),
            json!([device_filter("MANUFACTURER", "IN", &["Apple", "Google"])]),
            Box::new(|device| matches!(member(device, "manufacturer").as_str(), "Apple" | "Google")),
            false,
        ),
        (
            "MANUFACTURER NOT_IN that set".to_string(),
            json!([device_filter("MANUFACTURER", "NOT_IN", &["Apple", "Google"])]),
            Box::new(|device| {
                !matches!(member(device, "manufacturer").as_str(), "Apple" | "Google")
            }),
            false,
        ),
        (
            "MODEL CONTAINS a substring several models share".to_string(),
            json!([device_filter("MODEL", "CONTAINS", &["Galaxy"])]),
            Box::new(|device| member(device, "model").contains("Galaxy")),
            false,
        ),
        (
            "MODEL CONTAINS a one-letter substring".to_string(),
            json!([device_filter("MODEL", "CONTAINS", &["i"])]),
            Box::new(|device| member(device, "model").contains('i')),
            false,
        ),
        (
            "MODEL CONTAINS a substring no model has".to_string(),
            json!([device_filter("MODEL", "CONTAINS", &["Zephyr"])]),
            Box::new(|_| false),
            true,
        ),
        (
            format!("MODEL EQUALS the whole model {one_model:?}"),
            json!([device_filter("MODEL", "EQUALS", &[one_model.as_str()])]),
            Box::new({
                let one_model = one_model.clone();
                move |device| member(device, "model") == one_model
            }),
            false,
        ),
        (
            "OS_VERSION GREATER_THAN 9: 10 is above it, not below".to_string(),
            json!([device_filter("OS_VERSION", "GREATER_THAN", &["9"])]),
            Box::new(|device| version_cmp(&member(device, "os"), "9") == Ordering::Greater),
            false,
        ),
        (
            "OS_VERSION GREATER_THAN_OR_EQUALS 10".to_string(),
            json!([device_filter("OS_VERSION", "GREATER_THAN_OR_EQUALS", &["10"])]),
            Box::new(|device| {
                matches!(
                    version_cmp(&member(device, "os"), "10"),
                    Ordering::Greater | Ordering::Equal
                )
            }),
            false,
        ),
        (
            "OS_VERSION LESS_THAN 10".to_string(),
            json!([device_filter("OS_VERSION", "LESS_THAN", &["10"])]),
            Box::new(|device| version_cmp(&member(device, "os"), "10") == Ordering::Less),
            false,
        ),
        (
            "OS_VERSION LESS_THAN_OR_EQUALS 9".to_string(),
            json!([device_filter("OS_VERSION", "LESS_THAN_OR_EQUALS", &["9"])]),
            Box::new(|device| {
                matches!(
                    version_cmp(&member(device, "os"), "9"),
                    Ordering::Less | Ordering::Equal
                )
            }),
            false,
        ),
        (
            "OS_VERSION IN two versions".to_string(),
            json!([device_filter("OS_VERSION", "IN", &["10", "11"])]),
            Box::new(|device| {
                let os = member(device, "os");
                version_cmp(&os, "10") == Ordering::Equal
                    || version_cmp(&os, "11") == Ordering::Equal
            }),
            false,
        ),
        (
            "OS_VERSION NOT_IN those versions".to_string(),
            json!([device_filter("OS_VERSION", "NOT_IN", &["10", "11"])]),
            Box::new(|device| {
                let os = member(device, "os");
                version_cmp(&os, "10") != Ordering::Equal
                    && version_cmp(&os, "11") != Ordering::Equal
            }),
            false,
        ),
        (
            "OS_VERSION GREATER_THAN a version above every device".to_string(),
            json!([device_filter("OS_VERSION", "GREATER_THAN", &["99"])]),
            Box::new(|_| false),
            true,
        ),
        (
            format!("ARN EQUALS one device's own ARN {one_arn:?}"),
            json!([device_filter("ARN", "EQUALS", &[one_arn.as_str()])]),
            Box::new({
                let one_arn = one_arn.clone();
                move |device| arn_of(device) == one_arn
            }),
            false,
        ),
        (
            "ARN NOT_IN one device's own ARN".to_string(),
            json!([device_filter("ARN", "NOT_IN", &[one_arn.as_str()])]),
            Box::new({
                let one_arn = one_arn.clone();
                move |device| arn_of(device) != one_arn
            }),
            false,
        ),
        (
            "FLEET_TYPE EQUALS PUBLIC: the service's own fleet".to_string(),
            json!([device_filter("FLEET_TYPE", "EQUALS", &["PUBLIC"])]),
            Box::new(|_| true),
            false,
        ),
        (
            "FLEET_TYPE EQUALS PRIVATE: no device is an account's own".to_string(),
            json!([device_filter("FLEET_TYPE", "EQUALS", &["PRIVATE"])]),
            Box::new(|_| false),
            true,
        ),
        (
            "REMOTE_ACCESS_ENABLED EQUALS TRUE".to_string(),
            json!([device_filter("REMOTE_ACCESS_ENABLED", "EQUALS", &["TRUE"])]),
            Box::new(|device| device["remoteAccessEnabled"] == json!(true)),
            false,
        ),
        (
            "REMOTE_ACCESS_ENABLED EQUALS false, however it is spelled".to_string(),
            json!([device_filter("REMOTE_ACCESS_ENABLED", "EQUALS", &["false"])]),
            Box::new(|device| device["remoteAccessEnabled"] == json!(false)),
            false,
        ),
        (
            "REMOTE_DEBUG_ENABLED is documented as ignored, so it narrows nothing".to_string(),
            json!([device_filter("REMOTE_DEBUG_ENABLED", "EQUALS", &["TRUE"])]),
            Box::new(|_| true),
            false,
        ),
        (
            "INSTANCE_LABELS CONTAINS a label: no published device has an instance".to_string(),
            json!([device_filter("INSTANCE_LABELS", "CONTAINS", &["golden"])]),
            Box::new(|_| false),
            true,
        ),
        (
            "two filters NARROW: Android phones only".to_string(),
            json!([
                device_filter("PLATFORM", "EQUALS", &["ANDROID"]),
                device_filter("FORM_FACTOR", "EQUALS", &["PHONE"]),
            ]),
            Box::new(|device| {
                member(device, "platform") == "ANDROID" && member(device, "formFactor") == "PHONE"
            }),
            false,
        ),
        (
            "three filters NARROW further".to_string(),
            json!([
                device_filter("PLATFORM", "EQUALS", &["ANDROID"]),
                device_filter("FORM_FACTOR", "EQUALS", &["PHONE"]),
                device_filter("OS_VERSION", "GREATER_THAN_OR_EQUALS", &["11"]),
            ]),
            Box::new(|device| {
                member(device, "platform") == "ANDROID"
                    && member(device, "formFactor") == "PHONE"
                    && version_cmp(&member(device, "os"), "11") != Ordering::Less
            }),
            false,
        ),
        (
            "contradictory filters select nothing".to_string(),
            json!([
                device_filter("PLATFORM", "EQUALS", &["ANDROID"]),
                device_filter("MANUFACTURER", "EQUALS", &["Apple"]),
            ]),
            Box::new(|_| false),
            true,
        ),
        (
            "an empty filter list selects the whole fleet".to_string(),
            json!([]),
            Box::new(|_| true),
            false,
        ),
    ];

    for (case, filters, predicate, may_be_empty) in &cases {
        let selected = listed_devices(&emu, case, &json!({ "filters": filters })).await;
        let expected: Vec<Value> = all
            .iter()
            .filter(|device| predicate(device))
            .cloned()
            .collect();
        assert_eq!(
            &selected, &expected,
            "case {case:?}: expected {} devices {expected:?}, got {} devices {selected:?}",
            expected.len(),
            selected.len()
        );
        assert_eq!(
            expected.is_empty(),
            *may_be_empty,
            "case {case:?}: expected a selection that is{} empty, got {} devices",
            if *may_be_empty { "" } else { " not" },
            expected.len()
        );
        assert!(
            selected.len() <= all.len(),
            "case {case:?}: expected a filter to select from the fleet, got {} of {}",
            selected.len(),
            all.len()
        );
    }
}

/// RULE: an attribute supports only the operators the model lists for it, and every operator
/// but `IN` and `NOT_IN` takes exactly one value — so a filter outside either rule is refused
/// with the modelled HTTP 400 `ArgumentException`, never answered with a selection and never
/// a 501.
#[tokio::test]
async fn a_filter_the_service_cannot_apply_is_refused() {
    let emu = Emulator::new();

    for (attribute, supported) in FILTER_SUPPORT {
        for operator in OPERATORS {
            // A value of the arity this operator takes, and one the attribute could plausibly
            // carry, so the only judgement under test is the attribute/operator pair.
            let values: &[&str] = if matches!(operator, "IN" | "NOT_IN") {
                &["10", "11"]
            } else {
                &["10"]
            };
            let case = format!("{attribute} {operator}");
            let request = json!({ "filters": [device_filter(attribute, operator, values)] });
            let (status, response) = emu.call("ListDevices", REGION, &request).await;
            if supported.contains(&operator) {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the documented pair to be applied, got {status:?} \
                     with {response}"
                );
                assert!(
                    response["devices"].is_array(),
                    "case {case:?}: expected a selection, got {response}"
                );
            } else {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected a 400 refusal, got {status:?} with {response}"
                );
                assert_eq!(
                    error_code(&response),
                    "ArgumentException",
                    "case {case:?}: expected ArgumentException, got {response}"
                );
                let message = response["message"].as_str().unwrap_or_default();
                assert!(
                    message.contains(attribute) && message.contains(operator),
                    "case {case:?}: expected a refusal naming both, got {message:?}"
                );
            }
        }
    }

    // (case, the filter, whether it is refused)
    let arity_cases: Vec<(&str, Value, bool)> = vec![
        (
            "EQUALS with one value",
            device_filter("PLATFORM", "EQUALS", &["ANDROID"]),
            false,
        ),
        (
            "EQUALS with two values",
            device_filter("PLATFORM", "EQUALS", &["ANDROID", "IOS"]),
            true,
        ),
        ("EQUALS with no value", device_filter("PLATFORM", "EQUALS", &[]), true),
        (
            "CONTAINS with two values",
            device_filter("MODEL", "CONTAINS", &["Pixel", "Galaxy"]),
            true,
        ),
        (
            "GREATER_THAN with two values",
            device_filter("OS_VERSION", "GREATER_THAN", &["10", "11"]),
            true,
        ),
        (
            "IN with one value",
            device_filter("MANUFACTURER", "IN", &["Apple"]),
            false,
        ),
        (
            "IN with three values",
            device_filter("MANUFACTURER", "IN", &["Apple", "Google", "Samsung"]),
            false,
        ),
        ("IN with no value", device_filter("MANUFACTURER", "IN", &[]), true),
        (
            "NOT_IN with no value",
            device_filter("MANUFACTURER", "NOT_IN", &[]),
            true,
        ),
    ];
    for (case, filter, refused) in &arity_cases {
        let (status, response) = emu
            .call("ListDevices", REGION, &json!({ "filters": [filter] }))
            .await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected a 400 refusal, got {status:?} with {response}"
            );
            assert_eq!(
                error_code(&response),
                "ArgumentException",
                "case {case:?}: expected ArgumentException, got {response}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status:?} with {response}"
            );
        }
    }

    // Every refusal above left the fleet readable.
    let devices = listed_devices(&emu, "the fleet after every refusal", &json!({})).await;
    assert!(
        !devices.is_empty(),
        "case the fleet after every refusal: expected the fleet, got no device"
    );
}

/// RULE: a request that names something the service does not hold is refused with the modelled
/// HTTP 400 — `ArgumentException` for an ARN that does not name the resource type the member
/// expects or a `nextToken` this operation never issued, and `NotFoundException` for a
/// well-formed ARN that resolves to no resource.
#[tokio::test]
async fn device_requests_naming_absent_resources_are_refused() {
    let emu = Emulator::new();
    let project_arn = arn_of(&emu.create(&json!({ "name": "device-fleet-reader" })).await);
    let unpublished_device_arn = format!(
        "arn:aws:devicefarm:us-west-2:{}:{DEVICE_TYPE}:00000000000000000000000000000000",
        engine::EMULATOR_ACCOUNT_ID
    );

    // (case, operation, request, expected error code)
    let cases: Vec<(String, &str, Value, &str)> = vec![
        (
            "GetDevice for a device ARN the fleet does not publish".to_string(),
            "GetDevice",
            json!({ "arn": unpublished_device_arn.clone() }),
            "NotFoundException",
        ),
        (
            "GetDevice given a project ARN".to_string(),
            "GetDevice",
            json!({ "arn": project_arn.clone() }),
            "ArgumentException",
        ),
        (
            "GetDevice given an upload ARN".to_string(),
            "GetDevice",
            json!({ "arn": foreign_arn("upload") }),
            "ArgumentException",
        ),
        (
            "ListDevices given a device-pool ARN for its project".to_string(),
            "ListDevices",
            json!({ "arn": foreign_arn(DEVICE_POOL_TYPE) }),
            "ArgumentException",
        ),
        (
            "ListDevices for a project ARN no project has".to_string(),
            "ListDevices",
            json!({ "arn": foreign_arn("project") }),
            "NotFoundException",
        ),
        (
            "ListDevices resumed from a token it never issued".to_string(),
            "ListDevices",
            json!({ "nextToken": "not-a-device-arn" }),
            "ArgumentException",
        ),
        (
            "ListDevices resumed from a project ARN".to_string(),
            "ListDevices",
            json!({ "nextToken": project_arn.clone() }),
            "ArgumentException",
        ),
    ];

    for (case, operation, request, expected_code) in &cases {
        let (status, response) = emu.call(operation, REGION, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status:?} with {response}"
        );
        assert_eq!(
            error_code(&response),
            *expected_code,
            "case {case:?}: expected {expected_code}, got {response}"
        );
    }

    // Device Farm words an ARN that resolves to nothing by the resource type its own ARN
    // carries.
    let (_, response) = emu
        .call(
            "GetDevice",
            REGION,
            &json!({ "arn": unpublished_device_arn.clone() }),
        )
        .await;
    assert_eq!(
        response["message"],
        json!(format!("No {DEVICE_TYPE} found for arn {unpublished_device_arn}")),
        "case the sentence for an unpublished device: got {}",
        response["message"]
    );

    // The project the devices are listed for narrows nothing: a project that exists answers
    // the whole fleet, exactly as a request naming no project does.
    let for_project = listed_devices(
        &emu,
        "the fleet for an existing project",
        &json!({ "arn": project_arn }),
    )
    .await;
    let whole_fleet = listed_devices(&emu, "the whole fleet", &json!({})).await;
    assert_eq!(
        for_project, whole_fleet,
        "case the fleet for an existing project: expected the whole fleet, got {for_project:?}"
    );
}
