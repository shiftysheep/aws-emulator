// SPDX-License-Identifier: CC0-1.0

//! The AWS KMS key an EMR Studio encrypts its Workspace and notebook files with, end to end
//! over the wire, with AWS KMS (and, for the authorization rows, IAM) mounted beside Amazon
//! EMR on one engine.
//!
//! THE RULES these cases assert, on BOTH writers of a Studio's `EncryptionKeyArn`:
//!
//! * the member is "the KMS key identifier (ARN) used to encrypt Amazon EMR Studio workspace
//!   and notebook files when backed up to Amazon S3" (`CreateStudio$EncryptionKeyArn` and
//!   `UpdateStudio$EncryptionKeyArn` docs), so the writer RESOLVES it against AWS KMS before
//!   it stores anything: an identifier KMS holds no key for is refused, and so is a key KMS
//!   reports in a state that admits no cryptographic use — whichever state that is;
//! * a Studio's key may only ever be SET: once it carries one, a request naming a different
//!   key is refused and the Studio keeps the key it holds, while a request naming the key it
//!   already holds asks for no change;
//! * the Studio encrypts AS its `ServiceRole`, so a key that role may not use is refused —
//!   whether the role's own identity policies withhold or deny the operations the Studio
//!   performs under the key, or the key's own key policy admits neither the role nor the
//!   account;
//! * a refused request changes nothing: no Studio is created for a refused create, and a
//!   refused update leaves the Studio's key as it was.
//!
//! Everything asserted is read back through `DescribeStudio` and `ListStudios`, and every
//! key is created through AWS KMS itself, so nothing below is taken from a value this suite
//! invented.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_flow_lifecycle::{assert_refused, at};
use crate::refusal_messages::{message, studio_request, wrapped_request_id};
use crate::step_input_read_authorization::iam_ok;

/// The Region every call of this suite is addressed to.
const REGION: &str = "us-east-1";

/// The bucket the Studios of this suite back their Workspaces up to, which is also the
/// resource the authorization rows grant the storage reads on.
const BUCKET: &str = "emr-studio-keys";

/// The one sentence the Studio backend states when the `ServiceRole` cannot reach what a
/// Studio backs its Workspaces up to — its backup location, or the KMS keys that location is
/// encrypted under — which is what every row of this suite's authorization tables is refused
/// with, on either writer.
const ROLE_CANNOT_REACH_THE_KEY: &str =
    "'ServiceRole' does not have permission to access the 'S3 Location' or associated KMS \
     key(s). Review the policies for the service role and the resource policies for the S3 \
     location and KMS key(s) to ensure that permission is granted.";

/// A key ARN of the form AWS KMS issues one in, naming a key no `CreateKey` of this suite
/// ever wrote — so KMS holds nothing under it.
const ABSENT_KEY_ARN: &str =
    "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-4000-8000-000000000000";

/// Amazon EMR and AWS KMS on one engine, the shape the router mounts them in.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_emr_elasticmapreduce::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, answered as `(status, payload)`.
async fn json_call(
    router: &MultiServiceRouter,
    host_prefix: &str,
    signing: &str,
    target: &str,
    body: Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{host_prefix}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20261109/{REGION}/{signing}/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}

/// One Amazon EMR call, answered as `(status, payload)`.
async fn emr(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    json_call(
        router,
        "elasticmapreduce",
        "elasticmapreduce",
        &format!("ElasticMapReduce.{operation}"),
        body,
    )
    .await
}

/// One Amazon EMR call that must be served.
async fn emr_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, payload) = emr(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {payload}"
    );
    payload
}

/// One AWS KMS call that must be served.
async fn kms_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, payload) = json_call(
        router,
        "kms",
        "kms",
        &format!("TrentService.{operation}"),
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// A key AWS KMS really holds, answered as `(KeyId, Arn)` — created with `policy` when one is
/// given, and with the default key policy `CreateKey` writes otherwise.
async fn created_key(
    router: &MultiServiceRouter,
    case: &str,
    policy: Option<String>,
) -> (String, String) {
    let mut body = json!({});
    if let Some(document) = policy {
        body["Policy"] = json!(document);
        // The document a row attaches may admit nobody of this account, which is exactly what
        // the lockout safety check stands in front of; the row is about what the key policy
        // then DECIDES, so the check is bypassed the way a client bypasses it.
        body["BypassPolicyLockoutSafetyCheck"] = json!(true);
    }
    let key = kms_ok(router, case, "CreateKey", body).await;
    let metadata = at(&key, &["KeyMetadata"]);
    let key_id = metadata["KeyId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey reports a KeyId, got {key}"))
        .to_string();
    let key_arn = metadata["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey reports an Arn, got {key}"))
        .to_string();
    (key_id, key_arn)
}

/// Assert `payload` is the Studio backend's refusal of `sentence`: HTTP 400, the modelled
/// client error, and the sentence followed by that backend's service detail.
///
/// The request id in the detail is the response's OWN, so it is read out of the message and
/// lifted into the expected text ([`wrapped_request_id`], which also pins its form): what a
/// case compares is the sentence and every fixed label around it.
fn assert_backend_refusal(case: &str, status: u16, payload: &Value, sentence: &str) {
    assert_refused(case, status, payload, "InvalidRequestException");
    let said = message(case, payload);
    let request_id = wrapped_request_id(case, &said);
    let expected = format!(
        "{sentence} (Service: AWSEditors; Status Code: 400; Error Code: \
         InvalidRequestException; Request ID: {request_id}; Proxy: null)"
    );
    assert_eq!(
        said, expected,
        "case {case:?}: expected {expected:?}, got {said:?}"
    );
}

/// The `EncryptionKeyArn` `DescribeStudio` reports for `studio_id`, or `None` when it reports
/// none.
async fn described_key(router: &MultiServiceRouter, case: &str, studio_id: &str) -> Option<String> {
    let studio = emr_ok(
        router,
        case,
        "DescribeStudio",
        json!({ "StudioId": studio_id }),
    )
    .await;
    at(&studio, &["Studio", "EncryptionKeyArn"])
        .as_str()
        .map(str::to_string)
}

/// The names `ListStudios` reports.
async fn listed_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let page = emr_ok(router, case, "ListStudios", json!({})).await;
    page["Studios"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|studio| studio["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// A `CreateStudio` body naming `name`, backing up to [`BUCKET`] and assuming `service_role`.
fn create_body(name: &str, service_role: &str) -> Value {
    let mut body = studio_request(name);
    body["DefaultS3Location"] = json!(format!("s3://{BUCKET}/{name}/"));
    body["ServiceRole"] = json!(service_role);
    body
}

/// A keyless Studio of this suite, answered as its minted id.
async fn keyless_studio(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    service_role: &str,
) -> String {
    let created = emr_ok(
        router,
        case,
        "CreateStudio",
        create_body(name, service_role),
    )
    .await;
    created["StudioId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateStudio reports a StudioId, got {created}"))
        .to_string()
}

/// How a key in a state admitting no cryptographic use is refused: AWS KMS's own sentence
/// about the key — its ARN, then the state as prose — which the Studio backend carries.
fn state_sentence(key_arn: &str, state_as_prose: &str) -> String {
    format!("{key_arn} is {state_as_prose}.")
}

/// How an identifier AWS KMS holds no key for is refused.
fn absent_sentence(identifier: &str) -> String {
    format!("Key '{identifier}' does not exist")
}

/// One row of [`both_studio_writers_resolve_the_encryption_key_against_kms`]: an identifier a
/// request names its key by, and the sentence the writers must refuse it with — `None` for an
/// identifier that must be accepted.
struct KeyRow {
    case: &'static str,
    identifier: String,
    refusal: Option<String>,
}

/// THE RULE on both writers: an `EncryptionKeyArn` is resolved against AWS KMS, and only a key
/// KMS holds and reports in a usable state is stored.
///
/// The rows differ along what the rule generalises over: the FORM the identifier names the key
/// by (a key ARN, the bare key id), whether KMS holds a key for it at all, and WHICH unusable
/// state KMS reports the key in — so neither the acceptance nor the refusal is keyed to one
/// identifier or one key state.
#[tokio::test]
async fn both_studio_writers_resolve_the_encryption_key_against_kms() {
    let router = emulator();
    let case = "the suite's keys";

    let (usable_id, usable_arn) = created_key(&router, case, None).await;
    let (_, disabled_arn) = created_key(&router, case, None).await;
    kms_ok(
        &router,
        case,
        "DisableKey",
        json!({ "KeyId": disabled_arn.clone() }),
    )
    .await;
    let (_, deleting_arn) = created_key(&router, case, None).await;
    kms_ok(
        &router,
        case,
        "ScheduleKeyDeletion",
        json!({ "KeyId": deleting_arn.clone(), "PendingWindowInDays": 7 }),
    )
    .await;

    let rows = [
        KeyRow {
            case: "a key ARN naming an enabled key",
            identifier: usable_arn.clone(),
            refusal: None,
        },
        KeyRow {
            case: "the bare key id of an enabled key",
            identifier: usable_id.clone(),
            refusal: None,
        },
        KeyRow {
            case: "a well-formed key ARN naming no key",
            identifier: ABSENT_KEY_ARN.to_string(),
            refusal: Some(absent_sentence(ABSENT_KEY_ARN)),
        },
        KeyRow {
            case: "a disabled key",
            identifier: disabled_arn.clone(),
            refusal: Some(state_sentence(&disabled_arn, "disabled")),
        },
        KeyRow {
            case: "a key whose deletion is scheduled",
            identifier: deleting_arn.clone(),
            refusal: Some(state_sentence(&deleting_arn, "pending deletion")),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // The CREATE path: a refused create stores no Studio at all, and an accepted one
        // reports the key it was given.
        let name = format!("create-{index}");
        let mut body = create_body(&name, "EMR_Studio_ServiceRole");
        body["EncryptionKeyArn"] = json!(row.identifier);
        let (status, payload) = emr(&router, "CreateStudio", body).await;
        match row.refusal.as_deref() {
            Some(sentence) => {
                assert_backend_refusal(row.case, status, &payload, sentence);
                let listed = listed_names(&router, row.case).await;
                assert!(
                    !listed.contains(&name),
                    "case {:?}: a refused create leaves no studio, got {listed:?}",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: the create must be served, got {status} with {payload}",
                    row.case
                );
                let studio_id = payload["StudioId"].as_str().unwrap_or_default().to_string();
                let reported = described_key(&router, row.case, &studio_id).await;
                assert_eq!(
                    reported.as_deref(),
                    Some(row.identifier.as_str()),
                    "case {:?}: the created studio must report the key it was given, got \
                     {reported:?}",
                    row.case
                );
            }
        }

        // The UPDATE path, on a Studio holding no key yet: the same answer, and a refused
        // update leaves the Studio keyless.
        let studio_id = keyless_studio(
            &router,
            row.case,
            &format!("update-{index}"),
            "EMR_Studio_ServiceRole",
        )
        .await;
        let (status, payload) = emr(
            &router,
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "EncryptionKeyArn": row.identifier }),
        )
        .await;
        let reported = described_key(&router, row.case, &studio_id).await;
        match row.refusal.as_deref() {
            Some(sentence) => {
                assert_backend_refusal(row.case, status, &payload, sentence);
                assert_eq!(
                    reported, None,
                    "case {:?}: a refused update leaves the studio keyless, got {reported:?}",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: the update must be served, got {status} with {payload}",
                    row.case
                );
                assert_eq!(
                    reported.as_deref(),
                    Some(row.identifier.as_str()),
                    "case {:?}: the updated studio must report the key it was given, got \
                     {reported:?}",
                    row.case
                );
            }
        }
    }

    // A BLANK value names no key rather than a key of its own, so both writers read it as the
    // member being absent: nothing is resolved, and the Studio carries no key.
    for blank in ["", "   "] {
        let case = format!("a blank EncryptionKeyArn {blank:?}");
        let mut body = create_body("blank", "EMR_Studio_ServiceRole");
        body["Name"] = json!(format!("blank-{}", blank.len()));
        body["EncryptionKeyArn"] = json!(blank);
        let created = emr_ok(&router, &case, "CreateStudio", body).await;
        let studio_id = created["StudioId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a StudioId is required, got {created}"))
            .to_string();
        let reported = described_key(&router, &case, &studio_id).await;
        assert_eq!(
            reported, None,
            "case {case:?}: a created studio names no key, got {reported:?}"
        );

        // And on a Studio that HOLDS a key, a blank value asks for no change rather than for a
        // replacement, so it is neither refused as one nor stored.
        emr_ok(
            &router,
            &case,
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "EncryptionKeyArn": usable_arn }),
        )
        .await;
        emr_ok(
            &router,
            &case,
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "EncryptionKeyArn": blank }),
        )
        .await;
        let reported = described_key(&router, &case, &studio_id).await;
        assert_eq!(
            reported.as_deref(),
            Some(usable_arn.as_str()),
            "case {case:?}: a blank value leaves the studio's key as it was, got {reported:?}"
        );
    }
}

/// THE RULE: the first key a Studio is given is accepted and every later request naming a
/// DIFFERENT key is refused, while one naming the key the Studio already holds asks for no
/// change.
///
/// The rows differ along what the rule generalises over: the key a second update names — the
/// one the Studio holds, two other keys KMS also holds, named by an ARN and by a bare key id,
/// and one KMS holds no key for — so the refusal follows the key the Studio carries rather
/// than the shape of one request, and it is decided before any key is resolved.
#[tokio::test]
async fn a_studios_encryption_key_is_immutable_once_it_is_set() {
    let router = emulator();
    let case = "an immutable key";

    let (_, first_arn) = created_key(&router, case, None).await;
    let (_, second_arn) = created_key(&router, case, None).await;
    let (third_id, _) = created_key(&router, case, None).await;

    let studio_id = keyless_studio(&router, case, "immutable", "EMR_Studio_ServiceRole").await;
    assert_eq!(
        described_key(&router, case, &studio_id).await,
        None,
        "case {case:?}: a studio created without a key holds none"
    );

    // Setting the FIRST key is accepted, and the studio reports it.
    emr_ok(
        &router,
        case,
        "UpdateStudio",
        json!({ "StudioId": &studio_id, "EncryptionKeyArn": &first_arn }),
    )
    .await;
    assert_eq!(
        described_key(&router, case, &studio_id).await.as_deref(),
        Some(first_arn.as_str()),
        "case {case:?}: the first key a studio is given is the key it holds"
    );

    // Naming the key it already holds is no change at all.
    emr_ok(
        &router,
        case,
        "UpdateStudio",
        json!({ "StudioId": &studio_id, "EncryptionKeyArn": &first_arn, "Name": "renamed" }),
    )
    .await;
    assert_eq!(
        described_key(&router, case, &studio_id).await.as_deref(),
        Some(first_arn.as_str()),
        "case {case:?}: naming the held key changes nothing"
    );

    // Every other key is refused, and the studio keeps the one it holds.
    for (row, identifier) in [
        ("another key of the account", second_arn.as_str()),
        ("a third key, named by its key id", third_id.as_str()),
        ("a key ARN naming no key", ABSENT_KEY_ARN),
    ] {
        let (status, payload) = emr(
            &router,
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "EncryptionKeyArn": identifier }),
        )
        .await;
        assert_backend_refusal(
            row,
            status,
            &payload,
            "'EncryptionKeyArn' is an immutable property.",
        );
        assert_eq!(
            described_key(&router, row, &studio_id).await.as_deref(),
            Some(first_arn.as_str()),
            "case {row:?}: a refused update leaves the studio's key as it was"
        );
    }
}

/// The trust policy every Studio service role of this suite carries: a Studio assumes the role
/// it is given, and what assumes it is Amazon EMR.
fn trust_policy() -> String {
    "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":\
     {\"Service\":\"elasticmapreduce.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}"
        .to_string()
}

/// The identity policy one authorization row's role carries: the bucket-level reads a Studio's
/// backup location needs, plus whatever the row states about the key.
fn role_policy(key_statements: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\"Action\":\
         [\"s3:ListBucket\",\"s3:GetEncryptionConfiguration\"],\"Resource\":\
         \"arn:aws:s3:::{BUCKET}\"}}{key_statements}]}}"
    )
}

/// One `Allow`/`Deny` statement over `actions` on every resource, as a row writes it after the
/// storage grant.
fn key_statement(effect: &str, actions: &str) -> String {
    format!(",{{\"Effect\":\"{effect}\",\"Action\":[{actions}],\"Resource\":\"*\"}}")
}

/// One row of [`a_key_the_studios_service_role_cannot_use_is_refused`]: what the role's own
/// policies state about the Studio's key operations, what the key's own policy states, and
/// whether the update naming that key must be served.
struct AccessRow {
    case: &'static str,
    /// The statements the role carries beside the storage grant.
    key_statements: String,
    /// The key policy the row's key is created with, or `None` for the default one
    /// `CreateKey` writes.
    key_policy: Option<String>,
    /// Whether the update naming the row's key has to be served.
    accepted: bool,
}

/// THE RULE: a Studio encrypts under its key AS its `ServiceRole`, so a key that role may not
/// use is refused with the one sentence this backend states when the role cannot reach what a
/// Studio backs its Workspaces up to.
///
/// The rows differ along what the rule generalises over: which side states the permission (the
/// role's own identity policies, the key's own key policy), whether it grants, denies or says
/// nothing, and whether a grant covers every operation the Studio performs under the key or
/// only one of them.
#[tokio::test]
async fn a_key_the_studios_service_role_cannot_use_is_refused() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let both = "\"kms:GenerateDataKey\",\"kms:Decrypt\"";

    let rows = [
        AccessRow {
            case: "a role granted every operation the Studio performs under the key",
            key_statements: key_statement("Allow", both),
            key_policy: None,
            accepted: true,
        },
        AccessRow {
            case: "a role granted the backup location and nothing on any key",
            key_statements: String::new(),
            key_policy: None,
            accepted: false,
        },
        AccessRow {
            case: "a role granted only one of the two operations",
            key_statements: key_statement("Allow", "\"kms:Decrypt\""),
            key_policy: None,
            accepted: false,
        },
        AccessRow {
            case: "a role denied the key operations beside the grant",
            key_statements: format!(
                "{}{}",
                key_statement("Allow", both),
                key_statement("Deny", both)
            ),
            key_policy: None,
            accepted: false,
        },
        AccessRow {
            case: "a granted role and a key policy admitting neither it nor the account",
            key_statements: key_statement("Allow", both),
            key_policy: Some(format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"arn:aws:iam::{account}:role/emr-studio-key-0\"}},\
                 \"Action\":\"kms:*\",\"Resource\":\"*\"}}]}}"
            )),
            accepted: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let role_name = format!("emr-studio-key-{index}");
        let role_arn = service_role(&router, row.case, &role_name, &row.key_statements).await;

        // The Studio itself is created BEFORE the key is named, so what the row decides is the
        // key and never the storage grant: a create this role could not make would fail here.
        let studio_id = keyless_studio(&router, row.case, &role_name, &role_arn).await;

        let (_, key_arn) = created_key(&router, row.case, row.key_policy.clone()).await;
        let (status, payload) = emr(
            &router,
            "UpdateStudio",
            json!({ "StudioId": &studio_id, "EncryptionKeyArn": &key_arn }),
        )
        .await;
        let reported = described_key(&router, row.case, &studio_id).await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: the update must be served, got {status} with {payload}",
                row.case
            );
            assert_eq!(
                reported.as_deref(),
                Some(key_arn.as_str()),
                "case {:?}: the studio must report the key it was given, got {reported:?}",
                row.case
            );
        } else {
            assert_backend_refusal(row.case, status, &payload, ROLE_CANNOT_REACH_THE_KEY);
            assert_eq!(
                reported, None,
                "case {:?}: a refused update leaves the studio keyless, got {reported:?}",
                row.case
            );
        }
    }
}

/// A Studio service role of this suite, created with the trust policy a Studio needs and an
/// identity policy granting the backup location plus whatever `key_statements` states about the
/// key — answered as the role's ARN, so no case spells an ARN of its own.
async fn service_role(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    key_statements: &str,
) -> String {
    iam_ok(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy()),
        ],
    )
    .await;
    iam_ok(
        router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "studio".to_string()),
            ("PolicyDocument", role_policy(key_statements)),
        ],
    )
    .await;
    format!(
        "arn:aws:iam::{}:role/{role_name}",
        engine::emulator_account_id()
    )
}

/// One key-policy statement, naming `principal` and stating `effect` over `actions`.
fn key_policy_statement(effect: &str, principal: &str, actions: &str) -> String {
    format!(
        "{{\"Effect\":\"{effect}\",\"Principal\":{{\"AWS\":\"{principal}\"}},\"Action\":\
         [{actions}],\"Resource\":\"*\"}}"
    )
}

/// One key policy document, out of the statements a row wrote.
fn key_policy_document(statements: &[String]) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
        statements.join(",")
    )
}

/// The key policy a create row attaches, stated by WHICH principal each of its statements names
/// — the row's own service role, the ACCOUNT (by its root ARN, the way the default key policy
/// names it), or another role of the account — so no row has to spell an ARN the fixture mints.
#[derive(Default)]
struct RowKeyPolicy {
    /// `(effect, actions)` statements naming the row's own service role.
    for_the_role: Vec<(&'static str, &'static str)>,
    /// `(effect, actions)` statements naming the account.
    for_the_account: Vec<(&'static str, &'static str)>,
    /// `(effect, actions)` statements naming a role of the account no Studio assumes.
    for_another_role: Vec<(&'static str, &'static str)>,
}

impl RowKeyPolicy {
    /// The document, with every statement's principal resolved to the ARN it names.
    fn document(&self, role_arn: &str, account_root: &str, another_role_arn: &str) -> String {
        let mut statements = Vec::new();
        for (principal, group) in [
            (role_arn, &self.for_the_role),
            (account_root, &self.for_the_account),
            (another_role_arn, &self.for_another_role),
        ] {
            for (effect, actions) in group {
                statements.push(key_policy_statement(effect, principal, actions));
            }
        }
        key_policy_document(&statements)
    }
}

/// One row of [`create_studio_exercises_the_keys_policy_for_its_service_role`]: what the role's
/// own identity policies state about the Studio's key operations, what the key's own key policy
/// states, and whether the CREATE naming that key must be served.
struct CreateAccessRow {
    case: &'static str,
    /// The statements the role carries beside the storage grant.
    key_statements: String,
    /// The key policy the row's key carries, or `None` for the default one `CreateKey` writes.
    key_policy: Option<RowKeyPolicy>,
    /// Whether the create naming the row's key has to be served.
    accepted: bool,
}

/// THE RULE, on the CREATE: a Studio encrypts under its `EncryptionKeyArn` AS its `ServiceRole`,
/// so `CreateStudio` decides that use the way IAM decides a call the role would make — an
/// explicit `Deny` from either the role's identity policies or the key's own key policy refuses,
/// and otherwise an `Allow` from either grants, asked of every operation the Studio performs
/// under the key — and a request the key cannot serve is refused with nothing created.
///
/// The rows differ along what the rule generalises over: which side states the permission (the
/// role's identity policies, the key's key policy), what it states (an `Allow`, an explicit
/// `Deny`, nothing at all), which principal the key policy names (the role itself, the account,
/// another role), and whether a grant covers every operation the Studio performs under the key
/// or only one of them. Every key is minted by AWS KMS itself and every role by IAM, so nothing
/// here is asserted against a value this suite invented.
#[tokio::test]
async fn create_studio_exercises_the_keys_policy_for_its_service_role() {
    let router = emulator();
    let account = engine::emulator_account_id();
    let account_root = format!("arn:aws:iam::{account}:root");
    let both = "\"kms:GenerateDataKey\",\"kms:Decrypt\"";

    // The principal the rows whose key policy admits nobody the Studio is name: a role of this
    // account IAM really holds, which no Studio of this suite assumes.
    let another_role_arn = service_role(
        &router,
        "the role no Studio assumes",
        "emr-studio-create-key-bystander",
        "",
    )
    .await;

    let rows = [
        CreateAccessRow {
            case: "an identity grant and the key policy CreateKey writes",
            key_statements: key_statement("Allow", both),
            key_policy: None,
            accepted: true,
        },
        CreateAccessRow {
            case: "a key policy granting the role, and an identity policy silent on the key",
            key_statements: String::new(),
            key_policy: Some(RowKeyPolicy {
                for_the_role: vec![("Allow", "\"kms:*\"")],
                ..RowKeyPolicy::default()
            }),
            accepted: true,
        },
        CreateAccessRow {
            case: "a key policy granting the account, and an identity grant",
            key_statements: key_statement("Allow", both),
            key_policy: Some(RowKeyPolicy {
                for_the_account: vec![("Allow", "\"kms:*\"")],
                ..RowKeyPolicy::default()
            }),
            accepted: true,
        },
        CreateAccessRow {
            case: "a key policy denying the role over an identity grant",
            key_statements: key_statement("Allow", both),
            key_policy: Some(RowKeyPolicy {
                for_the_account: vec![("Allow", "\"kms:*\"")],
                for_the_role: vec![("Deny", both)],
                ..RowKeyPolicy::default()
            }),
            accepted: false,
        },
        CreateAccessRow {
            case: "a key policy denying the role one of the two operations",
            key_statements: key_statement("Allow", both),
            key_policy: Some(RowKeyPolicy {
                for_the_account: vec![("Allow", "\"kms:*\"")],
                for_the_role: vec![("Deny", "\"kms:GenerateDataKey\"")],
                ..RowKeyPolicy::default()
            }),
            accepted: false,
        },
        CreateAccessRow {
            case: "a key policy admitting neither the role nor the account, and an identity grant",
            key_statements: key_statement("Allow", both),
            key_policy: Some(RowKeyPolicy {
                for_another_role: vec![("Allow", "\"kms:*\"")],
                ..RowKeyPolicy::default()
            }),
            accepted: false,
        },
        CreateAccessRow {
            case: "a key policy granting the role only one of the two operations",
            key_statements: String::new(),
            key_policy: Some(RowKeyPolicy {
                for_the_role: vec![("Allow", "\"kms:Decrypt\"")],
                ..RowKeyPolicy::default()
            }),
            accepted: false,
        },
        CreateAccessRow {
            case: "the key policy CreateKey writes, and a role granted nothing on any key",
            key_statements: String::new(),
            key_policy: None,
            accepted: false,
        },
        CreateAccessRow {
            case: "the key policy CreateKey writes, and a role denied the key operations",
            key_statements: format!(
                "{}{}",
                key_statement("Allow", both),
                key_statement("Deny", both)
            ),
            key_policy: None,
            accepted: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let role_name = format!("emr-studio-create-key-{index}");
        let role_arn = service_role(&router, row.case, &role_name, &row.key_statements).await;
        let policy = row
            .key_policy
            .as_ref()
            .map(|policy| policy.document(&role_arn, &account_root, &another_role_arn));
        let (_, key_arn) = created_key(&router, row.case, policy).await;

        let name = format!("create-key-{index}");
        let mut body = create_body(&name, &role_arn);
        body["EncryptionKeyArn"] = json!(&key_arn);
        let (status, payload) = emr(&router, "CreateStudio", body).await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: the create must be served, got {status} with {payload}",
                row.case
            );
            let studio_id = payload["StudioId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: CreateStudio reports a StudioId, got {payload}",
                        row.case
                    )
                })
                .to_string();
            let reported = described_key(&router, row.case, &studio_id).await;
            assert_eq!(
                reported.as_deref(),
                Some(key_arn.as_str()),
                "case {:?}: the created studio must report the key it was given, got {reported:?}",
                row.case
            );
        } else {
            assert_backend_refusal(row.case, status, &payload, ROLE_CANNOT_REACH_THE_KEY);
            let listed = listed_names(&router, row.case).await;
            assert!(
                !listed.contains(&name),
                "case {:?}: a refused create leaves no studio, got {listed:?}",
                row.case
            );
        }
    }
}

/// THE RULE, stated over TIME: what refuses the create is the key policy AWS KMS holds at the
/// moment of the call, so the very same request — same role, same key, same body — is refused
/// while that policy admits the role neither directly nor through the account, and served once
/// KMS holds a policy that grants it.
///
/// The key's policy admits the account the key's own administration throughout, so the only
/// thing that changes between the two calls is what the policy says about the Studio's
/// operations; the role's identity policies grant them from the start, so the identity half
/// cannot be what the refusal is about.
#[tokio::test]
async fn a_create_refused_by_the_key_policy_is_served_once_the_policy_grants_the_role() {
    let router = emulator();
    let case = "a key policy that comes to grant the role";
    let account = engine::emulator_account_id();
    let account_root = format!("arn:aws:iam::{account}:root");
    let both = "\"kms:GenerateDataKey\",\"kms:Decrypt\"";
    let administration = "\"kms:PutKeyPolicy\",\"kms:GetKeyPolicy\",\"kms:DescribeKey\"";

    let role_arn = service_role(
        &router,
        case,
        "emr-studio-create-key-granted",
        &key_statement("Allow", both),
    )
    .await;
    let administered = key_policy_statement("Allow", &account_root, administration);
    let (_, key_arn) = created_key(
        &router,
        case,
        Some(key_policy_document(std::slice::from_ref(&administered))),
    )
    .await;

    let name = "create-key-granted";
    let mut body = create_body(name, &role_arn);
    body["EncryptionKeyArn"] = json!(&key_arn);

    let (status, payload) = emr(&router, "CreateStudio", body.clone()).await;
    assert_backend_refusal(case, status, &payload, ROLE_CANNOT_REACH_THE_KEY);
    let listed = listed_names(&router, case).await;
    assert!(
        !listed.contains(&name.to_string()),
        "case {case:?}: a refused create leaves no studio, got {listed:?}"
    );

    // AWS KMS is then given a policy that grants the role the operations the Studio performs
    // under the key, and nothing else about the request changes.
    kms_ok(
        &router,
        case,
        "PutKeyPolicy",
        json!({
            "KeyId": &key_arn,
            "PolicyName": "default",
            "Policy": key_policy_document(&[
                administered,
                key_policy_statement("Allow", &role_arn, both),
            ]),
            "BypassPolicyLockoutSafetyCheck": true,
        }),
    )
    .await;

    let created = emr_ok(&router, case, "CreateStudio", body).await;
    let studio_id = created["StudioId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateStudio reports a StudioId, got {created}"))
        .to_string();
    assert_eq!(
        described_key(&router, case, &studio_id).await.as_deref(),
        Some(key_arn.as_str()),
        "case {case:?}: the studio created once the policy granted the role reports that key"
    );
}
