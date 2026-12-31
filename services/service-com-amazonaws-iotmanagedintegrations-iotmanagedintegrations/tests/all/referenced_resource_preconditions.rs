// SPDX-License-Identifier: CC0-1.0

//! What a request has to carry, and what the store has to hold, BEFORE a call of this
//! service writes anything — end to end over the wire.
//!
//! Every case drives the real restJson1 request path (`MultiServiceRouter::dispatch`), so the
//! statuses, headers and bodies asserted here are the ones a client sees. Each rule is stated
//! once and then checked over a TABLE of inputs rather than over one recorded request.
//!
//! RULE 1 (a reference to a resource of this service). An operation whose request names
//! another resource of this service by identifier RESOLVES that reference against the store
//! of the region the request was signed for, before it writes anything: a value the region
//! holds no such resource under is answered with the modelled `ResourceNotFoundException`
//! (HTTP 404, wire code `ResourceNotFoundException`), nothing is persisted, and a value the
//! region does hold is stored and read back. The sentence is the one the RESOLVING path
//! words — `StartDeviceDiscovery`'s `ControllerIdentifier` and `CreateManagedThing`'s /
//! `UpdateManagedThing`'s `CredentialLockerId` each state their own, fixed, quoting nothing
//! of the request — and the identifier is reported on `ResourceId` instead.
//!
//! RULE 2 (an OTA task's devices). `CreateOtaTask` carries the devices it rolls out to on a
//! target list or a target query string, and a request carrying neither is answered with the
//! modelled `ValidationException` (HTTP 400) and this fixed sentence. It is judged on what the
//! REQUEST carries, so it is settled BEFORE any reference the request names is resolved: a
//! request that also names a configuration or a target this region holds nothing under is
//! still answered with the input refusal.
//!
//! RULE 3 (the provisioning account configuration record). `DeleteProvisioningProfile`
//! resolves the account's provisioning configuration record for the request's region before
//! the profile the request addressed, so an account that has never created a provisioning
//! profile there is told that RECORD is missing; once a region holds one, an identifier
//! nothing holds states the profile's own absence instead.
//!
//! RULE 4 (the order of one member's clauses). A member whose value broke BOTH the expression
//! it had to match and a bound on that value is stated with the EXPRESSION first, whichever
//! operation carried it and whichever bound was broken.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::ops::types::DISCOVERY_TYPE_VALUES;
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::state::{
    CREDENTIAL_LOCKER_RESOURCE_TYPE, MANAGED_THING_RESOURCE_TYPE,
    PROVISIONING_PROFILE_RESOURCE_TYPE,
};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the requests are signed for unless a case names another.
const REGION: &str = "us-east-1";

/// Another region, for the rows about a resource that exists only elsewhere.
const OTHER_REGION: &str = "eu-central-1";

/// The wire error code the model's `ResourceNotFoundException` (`@httpError` 404) renders
/// under, and the one its `ValidationException` (`@httpError` 400) renders under.
const NOT_FOUND: &str = "ResourceNotFoundException";
const VALIDATION: &str = "ValidationException";

/// The whole `Message` each refusal carries, written out here rather than read from the
/// crate's own constants so this suite pins the wording a client reads.
///
/// Each is FIXED text: it quotes no identifier and no other request value.
const CONTROLLER_ABSENT: &str = "Controller for Managed Thing not found.";
const CREDENTIAL_LOCKER_ABSENT: &str = "CredentialLockerId in request not found.";
const NO_OTA_TARGET: &str = "Provide at least target list or query string for OTA task";
const ACCOUNT_CONFIGURATION_ABSENT: &str = "Account configuration record not found";
const PROVISIONING_PROFILE_ABSENT: &str = "Provisioning Profile resource not found";

/// The routes under test (`smithy_query(query="digest")`).
const DISCOVERIES: &str = "/device-discoveries";
const MANAGED_THINGS: &str = "/managed-things";
const CREDENTIAL_LOCKERS: &str = "/credential-lockers";
const OTA_TASKS: &str = "/ota-tasks";
const PROVISIONING_PROFILES: &str = "/provisioning-profiles";

/// An identifier of the right shape for every reference below (`^[A-Za-z0-9]+$` and inside
/// every one of their `@length` bounds) that nothing of this service ever minted, so a
/// request naming it names no resource at all.
const UNHELD: &str = "nothingisheldunderthisid0001";

/// One HTTP answer, reduced to what the assertions read.
struct Reply {
    status: u16,
    /// The restJson1 error code, from `x-amzn-errortype`.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    fn member(&self, name: &str) -> Option<&Value> {
        self.body.get(name).filter(|value| !value.is_null())
    }

    fn string(&self, name: &str) -> Option<&str> {
        self.member(name).and_then(Value::as_str)
    }

    /// The reason an error body carries, on the member the model declares for it.
    fn message(&self) -> &str {
        self.string("Message").unwrap_or_default()
    }

    /// The elements of a collection read's page.
    fn items(&self, member: &str) -> Vec<Value> {
        self.member(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

/// A router holding one `iotmanagedintegrations` service over a fresh shared engine: the same
/// assembly `core/router` performs, with one service mounted.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// Send one request, signed for `region`, and reduce the answer. The `Authorization`
/// credential scope is what routes the request to this service and names its region.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> Reply {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize the request body"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://iotmanagedintegrations.{region}.amazonaws.com{path_and_query}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTESTTEST/20260101/{region}/\
                 iotmanagedintegrations/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        error_type,
        body,
    }
}

/// [`call_in`] in [`REGION`].
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> Reply {
    call_in(router, REGION, method, path_and_query, body).await
}

/// Assert one answer is the refusal `code` with `status` and exactly the sentence `message`.
fn assert_refused(case: &str, reply: &Reply, status: u16, code: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some(code),
        "case {case:?}: expected the modelled {code} code, got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.message(),
        message,
        "case {case:?}: expected the reason {message:?}, got {:?}",
        reply.message()
    );
}

/// The smallest `CreateManagedThing` body this service accepts, which names no reference at
/// all.
fn managed_thing_body() -> Value {
    json!({
        "Role": "DEVICE",
        "AuthenticationMaterialType": "ZWAVE_QR_BAR_CODE",
        "AuthenticationMaterial": "zwave:qr:0123456789",
    })
}

/// Create one managed thing in `region` and answer the `ManagedThingId` this service minted.
async fn managed_thing_in(router: &MultiServiceRouter, region: &str, case: &str) -> String {
    let created = call_in(router, region, "POST", MANAGED_THINGS, Some(managed_thing_body())).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateManagedThing, got {} with body {:?}",
        created.status, created.body
    );
    created
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: expected an Id, got body {:?}", created.body))
        .to_string()
}

/// Create one credential locker in `region` and answer the `CredentialLockerId` this service
/// minted: a reference a create may name is an identifier the SERVICE chose.
async fn credential_locker_in(router: &MultiServiceRouter, region: &str, case: &str) -> String {
    let created = call_in(router, region, "POST", CREDENTIAL_LOCKERS, Some(json!({}))).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateCredentialLocker, got {} with body {:?}",
        created.status, created.body
    );
    created
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: expected an Id, got body {:?}", created.body))
        .to_string()
}

/// Create one provisioning profile in `region` and answer the id it minted.
async fn provisioning_profile_in(router: &MultiServiceRouter, region: &str, case: &str) -> String {
    let created = call_in(
        router,
        region,
        "POST",
        PROVISIONING_PROFILES,
        Some(json!({"ProvisioningType": "FLEET_PROVISIONING"})),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateProvisioningProfile, got {} with body {:?}",
        created.status, created.body
    );
    created
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: expected an Id, got body {:?}", created.body))
        .to_string()
}

/// The forms a reference may take, each inside every modelled shape the references below
/// declare (`CredentialLockerId` `^[a-zA-Z0-9]*$` len 1..64 and `ManagedThingId`
/// `^[a-zA-Z0-9:_-]*$` len 1..64, `smithy_query(query="operation",
/// operation="CreateManagedThing,StartDeviceDiscovery")`): the rows differ along the value's
/// length at both ends of the bound, its character classes and its case.
fn reference_forms() -> Vec<(&'static str, String)> {
    vec![
        ("the shape of an id this service mints", UNHELD.to_string()),
        ("one character, the length minimum", "a".to_string()),
        ("64 characters, the length maximum", "f".repeat(64)),
        ("digits only", "0123456789".to_string()),
        ("mixed case", "MiXeDcAsEiD".to_string()),
    ]
}

/// RULE 1 for `StartDeviceDiscovery`: a start naming a controller this region holds no managed
/// thing under is the modelled 404 with the controller reference's own sentence, and no
/// discovery job is recorded — for every `DiscoveryType` the model declares and every form the
/// identifier may take.
#[tokio::test]
async fn a_discovery_naming_an_unheld_controller_is_refused_and_starts_nothing() {
    let router = emulator();

    // A managed thing of ANOTHER region, so one row's absence is a record held elsewhere
    // rather than one nothing ever created, and one of this region that a delete removed.
    let elsewhere = managed_thing_in(&router, OTHER_REGION, "another region's thing").await;
    let deleted = managed_thing_in(&router, REGION, "a deleted thing").await;
    let removed = call(&router, "DELETE", &format!("{MANAGED_THINGS}/{deleted}"), None).await;
    assert_eq!(
        removed.status, 204,
        "seeding a deleted thing: expected HTTP 204 from DeleteManagedThing, got {} with body \
         {:?}",
        removed.status, removed.body
    );

    let mut forms = reference_forms();
    forms.push(("a thing of another region", elsewhere));
    forms.push(("a thing a delete removed", deleted));

    for (form, controller) in &forms {
        for discovery_type in DISCOVERY_TYPE_VALUES {
            let case = format!("{discovery_type}/{form}");
            let reply = call(
                &router,
                "POST",
                DISCOVERIES,
                Some(json!({
                    "DiscoveryType": discovery_type,
                    "ControllerIdentifier": controller,
                })),
            )
            .await;
            assert_refused(&case, &reply, 404, NOT_FOUND, CONTROLLER_ABSENT);
            assert_eq!(
                reply.string("ResourceId"),
                Some(controller.as_str()),
                "case {case:?}: expected the 404 to report the reference it was given, got {:?}",
                reply.string("ResourceId")
            );
            assert_eq!(
                reply.string("ResourceType"),
                Some(MANAGED_THING_RESOURCE_TYPE),
                "case {case:?}: expected the 404 to name the referenced resource's type, got {:?}",
                reply.string("ResourceType")
            );
        }
    }

    // Nothing was started: a refused request persists no job for a later reader to find.
    let listed = call(&router, "GET", DISCOVERIES, None).await;
    assert!(
        listed.items("Items").is_empty(),
        "a refused start must record no discovery job, got {:?}",
        listed.body
    );
}

/// RULE 1, the admission half for `StartDeviceDiscovery`: a start naming a controller this
/// region DOES hold is accepted, and the job reads back carrying that controller.
#[tokio::test]
async fn a_discovery_naming_a_held_controller_is_started_and_read_back() {
    let router = emulator();
    let controller = managed_thing_in(&router, REGION, "the controller").await;

    for discovery_type in DISCOVERY_TYPE_VALUES {
        let case = format!("{discovery_type}/a controller this region holds");
        let started = call(
            &router,
            "POST",
            DISCOVERIES,
            Some(json!({
                "DiscoveryType": discovery_type,
                "ControllerIdentifier": controller.clone(),
            })),
        )
        .await;
        assert_eq!(
            started.status, 201,
            "case {case:?}: expected HTTP 201 from StartDeviceDiscovery, got {} with body {:?}",
            started.status, started.body
        );
        let id = started
            .string("Id")
            .unwrap_or_else(|| panic!("case {case:?}: expected an Id, got body {:?}", started.body))
            .to_string();

        let read = call(&router, "GET", &format!("{DISCOVERIES}/{id}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetDeviceDiscovery, got {} with body {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.string("ControllerId"),
            Some(controller.as_str()),
            "case {case:?}: the job must report the controller it was started for, got {:?}",
            read.string("ControllerId")
        );
    }
}

/// RULE 1 for the `CredentialLockerId` of both managed-thing writes: a value this region holds
/// no credential locker under is the modelled 404 with that reference's own sentence, the
/// create persists nothing and the update changes nothing.
#[tokio::test]
async fn a_managed_thing_naming_an_unheld_credential_locker_is_refused() {
    let router = emulator();

    // A locker of ANOTHER region, and one this region's delete removed: the same refusal,
    // whatever made this region hold none under the value.
    let elsewhere = credential_locker_in(&router, OTHER_REGION, "another region's locker").await;
    let deleted = credential_locker_in(&router, REGION, "a deleted locker").await;
    let removed = call(
        &router,
        "DELETE",
        &format!("{CREDENTIAL_LOCKERS}/{deleted}"),
        None,
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "seeding a deleted locker: expected HTTP 200 from DeleteCredentialLocker, got {} with \
         body {:?}",
        removed.status, removed.body
    );

    // One stored managed thing, so the update rows refuse on the REFERENCE rather than on the
    // identifier in their URI.
    let stored = managed_thing_in(&router, REGION, "the thing an update addresses").await;

    let mut forms = reference_forms();
    forms.push(("a locker of another region", elsewhere));
    forms.push(("a locker a delete removed", deleted));

    for (form, locker) in &forms {
        for (operation, method, path, body) in [
            (
                "CreateManagedThing",
                "POST",
                MANAGED_THINGS.to_string(),
                {
                    let mut body = managed_thing_body();
                    body["CredentialLockerId"] = json!(locker);
                    body
                },
            ),
            (
                "UpdateManagedThing",
                "PUT",
                format!("{MANAGED_THINGS}/{stored}"),
                json!({"CredentialLockerId": locker}),
            ),
        ] {
            let case = format!("{operation}/{form}");
            let reply = call(&router, method, &path, Some(body)).await;
            assert_refused(&case, &reply, 404, NOT_FOUND, CREDENTIAL_LOCKER_ABSENT);
            assert_eq!(
                reply.string("ResourceId"),
                Some(locker.as_str()),
                "case {case:?}: expected the 404 to report the reference it was given, got {:?}",
                reply.string("ResourceId")
            );
            assert_eq!(
                reply.string("ResourceType"),
                Some(CREDENTIAL_LOCKER_RESOURCE_TYPE),
                "case {case:?}: expected the 404 to name the referenced resource's type, got {:?}",
                reply.string("ResourceType")
            );
        }
    }

    // The create persisted nothing — only the thing the updates addressed is stored — and no
    // refused update wrote its reference onto it.
    let listed = call(&router, "GET", MANAGED_THINGS, None).await;
    let ids: Vec<String> = listed
        .items("Items")
        .iter()
        .filter_map(|item| item.get("Id").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(
        ids,
        vec![stored.clone()],
        "a refused create must persist no managed thing, got {:?}",
        listed.body
    );
    let read = call(&router, "GET", &format!("{MANAGED_THINGS}/{stored}"), None).await;
    assert!(
        read.member("CredentialLockerId").is_none(),
        "a refused update must leave the record without the reference it named, got {:?}",
        read.member("CredentialLockerId")
    );
}

/// RULE 1, the admission half for `CredentialLockerId`: a create and an update naming a locker
/// this region holds are accepted, and the read reports that locker.
#[tokio::test]
async fn a_managed_thing_naming_a_held_credential_locker_is_stored_and_read_back() {
    let router = emulator();
    let created_with = credential_locker_in(&router, REGION, "the create's locker").await;
    let updated_to = credential_locker_in(&router, REGION, "the update's locker").await;

    let mut body = managed_thing_body();
    body["CredentialLockerId"] = json!(created_with.clone());
    let created = call(&router, "POST", MANAGED_THINGS, Some(body)).await;
    assert_eq!(
        created.status, 201,
        "case \"create\": expected HTTP 201 from CreateManagedThing, got {} with body {:?}",
        created.status, created.body
    );
    let id = created.string("Id").unwrap_or_default().to_string();

    let read = call(&router, "GET", &format!("{MANAGED_THINGS}/{id}"), None).await;
    assert_eq!(
        read.string("CredentialLockerId"),
        Some(created_with.as_str()),
        "case \"create\": the read must report the locker the create named, got {:?}",
        read.string("CredentialLockerId")
    );

    let updated = call(
        &router,
        "PUT",
        &format!("{MANAGED_THINGS}/{id}"),
        Some(json!({"CredentialLockerId": updated_to.clone()})),
    )
    .await;
    assert_eq!(
        updated.status, 204,
        "case \"update\": expected HTTP 204 from UpdateManagedThing, got {} with body {:?}",
        updated.status, updated.body
    );
    let read = call(&router, "GET", &format!("{MANAGED_THINGS}/{id}"), None).await;
    assert_eq!(
        read.string("CredentialLockerId"),
        Some(updated_to.as_str()),
        "case \"update\": the read must report the locker the update named, got {:?}",
        read.string("CredentialLockerId")
    );
}

/// RULE 2: a `CreateOtaTask` naming no devices at all is refused HTTP 400 with the input
/// sentence — before any reference of the same request is resolved — and persists nothing.
#[tokio::test]
async fn an_ota_task_naming_no_devices_is_refused_before_any_reference() {
    let router = emulator();

    // The rows differ along HOW the request names no devices (both members absent, an empty
    // target list) and along what else the same request names: references this region holds
    // nothing under, which the handler would otherwise refuse with its own 404.
    let cases: Vec<(&str, Value)> = vec![
        (
            "neither member",
            json!({"S3Url": "s3://fleet-updates/firmware-1.0.bin", "OtaType": "ONE_TIME"}),
        ),
        (
            "an empty target list",
            json!({
                "S3Url": "s3://fleet-updates/firmware-1.0.bin",
                "OtaType": "CONTINUOUS",
                "Target": [],
            }),
        ),
        (
            "neither member, beside a configuration nothing holds",
            json!({
                "S3Url": "s3://fleet-updates/firmware-1.0.bin",
                "OtaType": "ONE_TIME",
                "TaskConfigurationId": UNHELD,
            }),
        ),
        (
            "an empty target list, beside a configuration nothing holds",
            json!({
                "S3Url": "s3://fleet-updates/firmware-1.0.bin",
                "OtaType": "ONE_TIME",
                "Target": [],
                "TaskConfigurationId": UNHELD,
            }),
        ),
    ];

    for (case, body) in &cases {
        let reply = call(&router, "POST", OTA_TASKS, Some(body.clone())).await;
        assert_refused(case, &reply, 400, VALIDATION, NO_OTA_TARGET);
    }

    let listed = call(&router, "GET", OTA_TASKS, None).await;
    assert!(
        listed.items("Tasks").is_empty(),
        "a refused create must persist no OTA task, got {:?}",
        listed.body
    );
}

/// RULE 2, the admission half: a create naming its devices either way — a target list, a query
/// string, or both — is accepted, and the task reads back carrying what it named.
#[tokio::test]
async fn an_ota_task_naming_its_devices_either_way_is_created() {
    let router = emulator();
    let target = managed_thing_in(&router, REGION, "the targeted device").await;

    let cases: Vec<(&str, Value)> = vec![
        (
            "a target query string alone",
            json!({
                "S3Url": "s3://fleet-updates/firmware-1.0.bin",
                "OtaType": "ONE_TIME",
                "OtaTargetQueryString": "attributes.brand:acme",
            }),
        ),
        (
            "a target list alone",
            json!({
                "S3Url": "s3://fleet-updates/firmware-1.0.bin",
                "OtaType": "CONTINUOUS",
                "Target": [target.clone()],
            }),
        ),
        (
            "both",
            json!({
                "S3Url": "s3://fleet-updates/firmware-1.0.bin",
                "OtaType": "ONE_TIME",
                "Target": [target.clone()],
                "OtaTargetQueryString": "attributes.model:lamp",
            }),
        ),
    ];

    for (case, body) in &cases {
        let created = call(&router, "POST", OTA_TASKS, Some(body.clone())).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected HTTP 201 from CreateOtaTask, got {} with body {:?}",
            created.status, created.body
        );
        let id = created.string("TaskId").unwrap_or_default().to_string();
        let read = call(&router, "GET", &format!("{OTA_TASKS}/{id}"), None).await;
        for member in ["Target", "OtaTargetQueryString"] {
            assert_eq!(
                read.member(member),
                body.get(member),
                "case {case:?}: the read must report {member:?} exactly as the create carried it, \
                 got {:?}",
                read.member(member)
            );
        }
    }
}

/// RULE 3: a delete in a region whose account has never created a provisioning profile states
/// the ACCOUNT CONFIGURATION record as the missing one; from that region's first create on, an
/// identifier nothing holds states the profile's own absence — whatever form the identifier
/// takes and whichever region the exchange is signed for.
#[tokio::test]
async fn a_provisioning_profile_delete_resolves_the_account_configuration_record_first() {
    // `ProvisioningProfileId` is `^[A-Za-z0-9-_]+$`, len 1..64
    // (`smithy_query(query="operation",operation="DeleteProvisioningProfile")`): the rows
    // differ along the identifier's length at both ends of that bound, its punctuation, its
    // character classes and its case.
    let identifiers: Vec<(&str, String)> = vec![
        ("the shape of an id this service mints", UNHELD.to_string()),
        ("one character, the length minimum", "a".to_string()),
        ("64 characters, the length maximum", "f".repeat(64)),
        ("the punctuation the pattern admits", "a-b_C-9".to_string()),
        ("digits only", "0123456789".to_string()),
        ("mixed case", "MiXeDcAsEiD".to_string()),
    ];

    for region in [REGION, OTHER_REGION] {
        let router = emulator();

        // Before any create: the account has no provisioning configuration record here, so
        // that is the record the delete reports.
        for (form, identifier) in &identifiers {
            let case = format!("{region}/no account configuration/{form}");
            let reply = call_in(
                &router,
                region,
                "DELETE",
                &format!("{PROVISIONING_PROFILES}/{identifier}"),
                None,
            )
            .await;
            assert_refused(&case, &reply, 404, NOT_FOUND, ACCOUNT_CONFIGURATION_ABSENT);
        }

        // A profile created in ANOTHER region leaves this one's account configuration record
        // absent, as every record of this service is regional.
        let other = if region == REGION { OTHER_REGION } else { REGION };
        let elsewhere = provisioning_profile_in(&router, other, "another region's profile").await;
        let case = format!("{region}/a profile of another region");
        let reply = call_in(
            &router,
            region,
            "DELETE",
            &format!("{PROVISIONING_PROFILES}/{elsewhere}"),
            None,
        )
        .await;
        assert_refused(&case, &reply, 404, NOT_FOUND, ACCOUNT_CONFIGURATION_ABSENT);

        // This region's first create writes the record, so from here on the delete reports the
        // PROFILE — for an identifier nothing ever held, and for the one its own delete just
        // removed.
        let profile = provisioning_profile_in(&router, region, "this region's profile").await;
        let removed = call_in(
            &router,
            region,
            "DELETE",
            &format!("{PROVISIONING_PROFILES}/{profile}"),
            None,
        )
        .await;
        assert_eq!(
            removed.status, 200,
            "case {region:?}: expected HTTP 200 deleting a stored profile, got {} with body {:?}",
            removed.status, removed.body
        );

        let mut after = identifiers.clone();
        after.push(("the profile this delete removed", profile));
        for (form, identifier) in &after {
            let case = format!("{region}/an account configuration record/{form}");
            let reply = call_in(
                &router,
                region,
                "DELETE",
                &format!("{PROVISIONING_PROFILES}/{identifier}"),
                None,
            )
            .await;
            assert_refused(&case, &reply, 404, NOT_FOUND, PROVISIONING_PROFILE_ABSENT);
            assert_eq!(
                reply.string("ResourceType"),
                Some(PROVISIONING_PROFILE_RESOURCE_TYPE),
                "case {case:?}: expected the 404 to name the profile's resource type, got {:?}",
                reply.string("ResourceType")
            );
        }
    }
}

/// RULE 4: one member that broke both the expression it had to match and a bound on that
/// value is stated with the expression FIRST, in the one envelope — for either bound, for a
/// member nested inside a structure as well as a top-level one, and whichever operation
/// carried it.
#[tokio::test]
async fn a_member_outside_both_its_expression_and_a_bound_states_the_expression_first() {
    let router = emulator();

    // Each row's value breaks the member's `@pattern` AND one end of its `@length`, so the
    // refusal carries two clauses for the SAME member. The expressions are quoted the way this
    // service publishes them: without the pair of anchors the model writes around a
    // whole-value match.
    let cases: Vec<(&str, &str, Value, &str, &str, String)> = vec![
        (
            // `CapabilityReportVersion`: `@length` 1..10, `@pattern` ^1\.0\.0$
            // (`smithy_query(query="shape",shape="CapabilityReportVersion")`). The empty
            // string is below the floor and outside the expression.
            "CreateManagedThing/capabilityReport.version, below its floor",
            MANAGED_THINGS,
            {
                let mut body = managed_thing_body();
                body["CapabilityReport"] = json!({"version": "", "endpoints": []});
                body
            },
            "capabilityReport.version",
            r"1\.0\.0",
            "Member must have length greater than or equal to 1".to_string(),
        ),
        (
            // `ProvisioningProfileName`: `@length` 1..36, `@pattern` ^[0-9A-Za-z_-]+$
            // (`smithy_query(query="shape",shape="ProvisioningProfileName")`). A value one
            // past the ceiling whose characters the expression does not admit.
            "CreateProvisioningProfile/name, past its ceiling",
            PROVISIONING_PROFILES,
            json!({
                "ProvisioningType": "FLEET_PROVISIONING",
                "Name": " ".repeat(37),
            }),
            "name",
            "[0-9A-Za-z_-]+",
            "Member must have length less than or equal to 36".to_string(),
        ),
    ];

    for (case, route, body, member, expression, bound) in &cases {
        let reply = call(&router, "POST", route, Some(body.clone())).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            reply.status, reply.body
        );
        let expected = format!(
            "2 validation errors detected: Value at '{member}' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {expression}; Value at '{member}' \
             failed to satisfy constraint: {bound}"
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected the expression clause before the bound clause, got {:?}",
            reply.message()
        );
    }
}
