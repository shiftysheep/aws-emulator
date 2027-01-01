// SPDX-License-Identifier: CC0-1.0

//! Deleting a grant, and the tag keys this service admits from each path a request can arrive
//! on, driven as awsJson1_1 requests (`POST /`, `X-Amz-Target: AWSLicenseManager.<Operation>`)
//! through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rules under test:
//!
//! * `DeleteGrant` "deletes the specified grant": the record is KEPT and carries the deletion —
//!   the call answers the grant's ARN with the terminal `DELETED` status and the version it is
//!   at, and `GetGrant` then reports that status with the `StatusReason` the request stated.
//!   This is the same shape the license slice holds a deleted license in, and it is what lets
//!   the delete answer a `GrantStatus` at all.
//! * `Version` is "the current version of the grant", so the pair of ARN and version resolves as
//!   ONE identity: a version the record is not at names no grant, and an ARN naming no stored
//!   grant is refused in the one sentence this service states for the grant parameter. The
//!   repeat of an accepted delete changes nothing at all.
//! * the reserved `aws:` tag namespace is closed to a CALLER — "Caller is an end user and not
//!   allowed to mutate system tags" — and open to the IN-PROCESS path another emulated service's
//!   provisioning request arrives on, which is where the records such a service keeps about a
//!   resource it created come from. The two are told apart by the framework's own callback
//!   stamp on the request and by nothing in it, so nothing a client can send sets it.
//!
//! Every assertion is about STORED state: a response is checked against what an earlier,
//! different call persisted, never against a value this file hands the service and reads straight
//! back out of the same response.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{CallbackRecursionDepth, MultiServiceRouter};

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The Region the harness signs for, and the one every license and grant of this file names as
/// its home.
const SIGNING_REGION: &str = "us-east-1";

/// The principal a grant of this file shares a license with: an account other than the
/// emulator's own.
const GRANTEE: &str = "arn:aws:iam::111122223333:root";

/// The terminal status a deleted grant carries, and the one a created grant waits in — both
/// values of the modelled `GrantStatus` enum
/// (`smithy_query(query="shape",shape="GrantStatus")`).
const GRANT_DELETED: &str = "DELETED";
const GRANT_PENDING_ACCEPT: &str = "PENDING_ACCEPT";

/// The version a create mints, which is the one a delete of that grant has to carry.
const FIRST_VERSION: &str = "1";

/// Which path a request arrives on: a client's own, or the in-process callback another emulated
/// service's provisioning request rides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Path {
    Caller,
    InProcess,
}

/// This service alone, on one engine, as the production router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService::new(engine),
    );
    router
}

/// Send one awsJson1_1 request on `path` and return its status and body.
///
/// The same request either way but for the stamp: an in-process call carries the
/// [`CallbackRecursionDepth`] extension the callback transport puts on it, which is the one thing
/// about a request a client cannot choose for itself.
async fn call_on(
    router: &MultiServiceRouter,
    path: Path,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{SIGNING_REGION}/\
                 license-manager/aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        );
    if path == Path::InProcess {
        request = request.extension(CallbackRecursionDepth(1));
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(
                    serde_json::to_vec(body).expect("the request body serializes"),
                ))
                .expect("a well-formed request"),
        )
        .await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation}: response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// [`call_on`] for a request a CLIENT made.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_on(router, Path::Caller, operation, body).await
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|held| held.split('#').next_back().unwrap_or(held).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The sentence a failure body carries.
fn message(body: &Value) -> String {
    for member in ["message", "Message"] {
        if let Some(text) = body.get(member).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    format!("<no message in {body}>")
}

/// Mint one license for a grant to share, and answer its ARN.
async fn license(router: &MultiServiceRouter, case: &str, token: &str) -> String {
    let (status, response) = call(
        router,
        "CreateLicense",
        &json!({
            "LicenseName": format!("license-for-{token}"),
            "ProductName": "a-product",
            "ProductSKU": "a-sku",
            "Issuer": { "Name": "an-issuer" },
            "HomeRegion": SIGNING_REGION,
            "Validity": { "Begin": "2026-01-01T00:00:00Z", "End": "2027-01-01T00:00:00Z" },
            "Entitlements": [{ "Name": "seats", "Unit": "Count", "MaxCount": 10 }],
            "Beneficiary": GRANTEE,
            "ConsumptionConfiguration": {
                "RenewType": "None",
                "ProvisionalConfiguration": { "MaxTimeToLiveInMinutes": 60 },
            },
            "ClientToken": format!("license-{token}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicense to answer 200, got {status} {response}"
    );
    response["LicenseArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateLicense answered no LicenseArn: {response}"))
        .to_string()
}

/// Mint one grant on `license_arn`, and answer its ARN.
async fn grant(
    router: &MultiServiceRouter,
    case: &str,
    token: &str,
    license_arn: &str,
    tags: Option<&Value>,
) -> String {
    let mut body = json!({
        "ClientToken": format!("grant-{token}"),
        "GrantName": format!("grant-{token}"),
        "LicenseArn": license_arn,
        "Principals": [GRANTEE],
        "HomeRegion": SIGNING_REGION,
        "AllowedOperations": ["CheckoutLicense"],
    });
    if let Some(tags) = tags {
        body["Tags"] = tags.clone();
    }
    let (status, response) = call(router, "CreateGrant", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateGrant to answer 200, got {status} {response}"
    );
    assert_eq!(
        response["Status"].as_str(),
        Some(GRANT_PENDING_ACCEPT),
        "case {case:?}: expected a created grant to wait for its grantee, got {response}"
    );
    response["GrantArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateGrant answered no GrantArn: {response}"))
        .to_string()
}

/// What `GetGrant` reports for `arn`, as the `Grant` record.
async fn reported_grant(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(router, "GetGrant", &json!({ "GrantArn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetGrant to answer 200 for {arn}, got {status} {response}"
    );
    response["Grant"].clone()
}

/// RULE: `DeleteGrant` records the deletion of the grant its ARN and version name — the record is
/// KEPT and reports the terminal `DELETED` status with the reason the request stated, which is
/// what lets the call answer a `GrantStatus` at all.
///
/// The rows differ along what the delete states beside the identity: a reason, and none.
#[tokio::test(flavor = "current_thread")]
async fn a_deleted_grant_is_read_back_as_deleted_with_the_reason_the_delete_stated() {
    for (row_index, (case, reason)) in [
        ("a delete stating why", Some("the stack that owned it was removed")),
        ("a delete stating no reason at all", None),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let token = format!("deleted-{row_index}");
        let license_arn = license(&router, case, &token).await;
        let grant_arn = grant(&router, case, &token, &license_arn, None).await;

        // Before the delete the grant is not in a deletion status at all.
        let before = reported_grant(&router, case, &grant_arn).await;
        assert_eq!(
            before["GrantStatus"].as_str(),
            Some(GRANT_PENDING_ACCEPT),
            "case {case:?}: expected the created grant to be reported waiting, got {before}"
        );

        let mut body = json!({ "GrantArn": grant_arn, "Version": FIRST_VERSION });
        if let Some(reason) = reason {
            body["StatusReason"] = json!(reason);
        }
        let (status, deleted) = call(&router, "DeleteGrant", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteGrant to answer 200, got {status} {deleted}"
        );
        assert_eq!(
            deleted["GrantArn"].as_str(),
            Some(grant_arn.as_str()),
            "case {case:?}: expected the deleted grant's own ARN, got {deleted}"
        );
        assert_eq!(
            deleted["Status"].as_str(),
            Some(GRANT_DELETED),
            "case {case:?}: expected the terminal status, got {deleted}"
        );
        assert_eq!(
            deleted["Version"].as_str(),
            Some(FIRST_VERSION),
            "case {case:?}: expected the version the record is at, got {deleted}"
        );

        // The record is KEPT and carries the deletion, which is what a later read reports.
        let after = reported_grant(&router, case, &grant_arn).await;
        assert_eq!(
            after["GrantStatus"].as_str(),
            Some(GRANT_DELETED),
            "case {case:?}: expected the read to report the deletion, got {after}"
        );
        assert_eq!(
            after["StatusReason"].as_str(),
            reason,
            "case {case:?}: expected the reason the delete stated, got {after}"
        );
        // ...and nothing else about the grant moved: it is still the grant on that license,
        // shared with that principal.
        assert_eq!(
            after["LicenseArn"].as_str(),
            Some(license_arn.as_str()),
            "case {case:?}: expected the deleted grant to still name its license, got {after}"
        );
        assert_eq!(
            after["GranteePrincipalArn"].as_str(),
            Some(GRANTEE),
            "case {case:?}: expected the deleted grant to still name its principal, got {after}"
        );

        // The repeat of the accepted delete changes NOTHING: one accepted delete, one deleted
        // grant, one recorded reason.
        let (repeat_status, repeated) = call(&router, "DeleteGrant", &body).await;
        assert_eq!(
            repeat_status, 200,
            "case {case:?}: expected the repeat to answer 200, got {repeat_status} {repeated}"
        );
        let unchanged = reported_grant(&router, case, &grant_arn).await;
        assert_eq!(
            unchanged, after,
            "case {case:?}: expected the repeat to change nothing, got {unchanged}"
        );
    }
}

/// RULE: the ARN and the `Version` a delete carries resolve as ONE identity, so a pair that names
/// no stored grant is refused with a modelled 400 and nothing is deleted — over the ARN exactly
/// as the request supplied it, disclosing nothing about the record.
///
/// The rows differ along WHICH half of the identity names nothing: an ARN this store holds no
/// grant for, and a version the grant is not at.
#[tokio::test(flavor = "current_thread")]
async fn a_delete_whose_identity_names_no_grant_is_refused_and_deletes_nothing() {
    let router = emulator();
    let license_arn = license(&router, "the grant under test", "refused").await;
    let grant_arn = grant(&router, "the grant under test", "refused", &license_arn, None).await;
    // An ARN of the right grammar for a grant this store does not hold.
    let absent = format!(
        "arn:aws:license-manager::000000000000:grant:g-{}",
        "0".repeat(32)
    );

    for (case, arn, version, expected_code) in [
        (
            "an ARN this store holds no grant for",
            absent.as_str(),
            FIRST_VERSION,
            "ValidationException",
        ),
        (
            "a version the grant is not at",
            grant_arn.as_str(),
            "2",
            "InvalidParameterValueException",
        ),
    ] {
        let (status, refused) = call(
            &router,
            "DeleteGrant",
            &json!({ "GrantArn": arn, "Version": version }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a modelled 400, got {status} {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, expected_code,
            "case {case:?}: expected {expected_code}, got {code} in {refused}"
        );
        // The sentence names the ARN the request supplied and nothing about the record.
        let said = message(&refused);
        assert!(
            said.contains(arn),
            "case {case:?}: expected the sentence to carry the ARN as supplied, got {said:?}"
        );

        // ...and the grant this store DOES hold is untouched.
        let held = reported_grant(&router, case, &grant_arn).await;
        assert_eq!(
            held["GrantStatus"].as_str(),
            Some(GRANT_PENDING_ACCEPT),
            "case {case:?}: expected the stored grant to be untouched, got {held}"
        );
    }
}

/// RULE: the reserved `aws:` tag namespace is closed to a CALLER and open to the IN-PROCESS path
/// another emulated service's provisioning request arrives on — the records such a service keeps
/// about a resource it created are namespaced there and are set from inside the platform rather
/// than by anyone's API call. Where the two paths differ is the framework's own callback stamp on
/// the request and nothing in it, so nothing a client can send chooses it.
///
/// The rows differ along which operation carries the tag and which resource it tags: the tag list
/// of each of the three creates this service publishes, and its own `TagResource` over a stored
/// resource.
#[tokio::test(flavor = "current_thread")]
async fn the_reserved_tag_namespace_is_closed_to_a_caller_and_open_to_the_in_process_path() {
    // The key CloudFormation records the stack a resource belongs to under, which is in the
    // namespace this service reserves.
    let reserved = "aws:cloudformation:stack-name";
    let reserved_tags = json!([{ "Key": reserved, "Value": "a-stack" }]);

    for (row_index, case) in [
        "a license configuration's create",
        "a license's create",
        "a grant's create",
        "the tagging call over a stored resource",
    ]
    .into_iter()
    .enumerate()
    {
        for path in [Path::Caller, Path::InProcess] {
            let router = emulator();
            let token = format!("reserved-{row_index}-{path:?}");

            // The request the row is about, built so that only the tag list differs between the
            // two paths.
            let (operation, mut body): (&str, Value) = match row_index {
                0 => (
                    "CreateLicenseConfiguration",
                    json!({ "Name": format!("config-{token}"), "LicenseCountingType": "Instance" }),
                ),
                1 => (
                    "CreateLicense",
                    json!({
                        "LicenseName": format!("license-{token}"),
                        "ProductName": "a-product",
                        "ProductSKU": "a-sku",
                        "Issuer": { "Name": "an-issuer" },
                        "HomeRegion": SIGNING_REGION,
                        "Validity": {
                            "Begin": "2026-01-01T00:00:00Z",
                            "End": "2027-01-01T00:00:00Z",
                        },
                        "Entitlements": [{ "Name": "seats", "Unit": "Count", "MaxCount": 10 }],
                        "Beneficiary": GRANTEE,
                        "ConsumptionConfiguration": {
                            "RenewType": "None",
                            "ProvisionalConfiguration": { "MaxTimeToLiveInMinutes": 60 },
                        },
                        "ClientToken": format!("token-{token}"),
                    }),
                ),
                2 => {
                    let license_arn = license(&router, case, &token).await;
                    (
                        "CreateGrant",
                        json!({
                            "ClientToken": format!("token-{token}"),
                            "GrantName": format!("grant-{token}"),
                            "LicenseArn": license_arn,
                            "Principals": [GRANTEE],
                            "HomeRegion": SIGNING_REGION,
                            "AllowedOperations": ["CheckoutLicense"],
                        }),
                    )
                }
                _ => {
                    let license_arn = license(&router, case, &token).await;
                    ("TagResource", json!({ "ResourceArn": license_arn }))
                }
            };
            body["Tags"] = reserved_tags.clone();

            let (status, answered) = call_on(&router, path, operation, &body).await;
            match path {
                // A CLIENT is refused the namespace, in this service's one sentence for it, and
                // nothing of the request is stored.
                Path::Caller => {
                    assert_eq!(
                        status, 400,
                        "case {case:?} on {path:?}: expected a modelled 400, got {status} \
                         {answered}"
                    );
                    assert_eq!(
                        message(&answered),
                        "Caller is an end user and not allowed to mutate system tags",
                        "case {case:?} on {path:?}: expected this service's own sentence, got \
                         {answered}"
                    );
                }
                // The in-process path carries it, and the resource really holds it afterwards.
                Path::InProcess => {
                    assert_eq!(
                        status, 200,
                        "case {case:?} on {path:?}: expected the call to be served, got {status} \
                         {answered}"
                    );
                    let arn = ["LicenseConfigurationArn", "LicenseArn", "GrantArn"]
                        .into_iter()
                        .find_map(|member| answered.get(member).and_then(Value::as_str))
                        .map(ToString::to_string)
                        .unwrap_or_else(|| {
                            body["ResourceArn"]
                                .as_str()
                                .expect("the tagging row addresses a stored resource")
                                .to_string()
                        });
                    let (listed_status, listed) = call(
                        &router,
                        "ListTagsForResource",
                        &json!({ "ResourceArn": arn }),
                    )
                    .await;
                    assert_eq!(
                        listed_status, 200,
                        "case {case:?} on {path:?}: expected ListTagsForResource to answer 200, \
                         got {listed_status} {listed}"
                    );
                    let held: Vec<(&str, &str)> = listed["Tags"]
                        .as_array()
                        .map(|tags| {
                            tags.iter()
                                .filter_map(|tag| {
                                    Some((tag["Key"].as_str()?, tag["Value"].as_str()?))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    assert!(
                        held.contains(&(reserved, "a-stack")),
                        "case {case:?} on {path:?}: expected the reserved key on {arn}, got \
                         {held:?}"
                    );
                }
            }
        }
    }
}
