// SPDX-License-Identifier: CC0-1.0

//! The AWS KMS GRANT an Amazon Connect instance's encrypted storage configuration holds on the
//! customer managed key its data is written under, across the two services that own the two
//! halves: Amazon Connect writes the configuration, KMS owns the key, its policy and its
//! grants.
//!
//! RULE: **a storage configuration whose `EncryptionConfig` names a KMS key says that this
//! instance's data of that resource type is written and read under a key the caller owns, and
//! Amazon Connect may use such a key only with an authorization KMS itself holds — so
//! associating one TAKES a grant on the key KMS resolves that name to, for the principal the
//! instance presents (its own service-linked role, the `ServiceRole` `DescribeInstance`
//! reports), limited to the operations writing and reading that data needs
//! ([`GRANT_OPERATIONS`]); `kms:ListGrants` on the key then reports it, which is how a client
//! finds it, since grants are looked up by grantee principal; and disassociating the
//! configuration RETIRES it. A configuration that names no key of the account's takes none, on
//! that key or any other. A key KMS will not let the service take that grant on is a key the
//! data cannot be written under, so the association is refused as the key it could not find
//! and NOTHING is stored.**
//!
//! The grant is taken over the in-process callback, so a single-service router has no KMS to
//! take it on: that is why this suite lives here rather than in either service's own crate.
//!
//! The rows span what the rule generalises over: the storage TYPE whose settings carry the
//! encryption configuration (an S3 bucket and a Kinesis video stream, with the resource type
//! each stores), the FORM of the key identifier the configuration names the key by (its ARN,
//! its key id, an alias of it), and the configurations that name no key at all. No row writes
//! a grant id, a key id, an instance id or a creation date: every one of those is generated per
//! run, so each is read from what the service that minted it reported.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for, and so the Region the instance, its
/// configurations and the key live in.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The account's root user, as a key policy's principal names it.
const ACCOUNT_ROOT: &str = "arn:aws:iam::000000000000:root";

/// The `X-Amz-Target` prefix KMS routes on (its service shape is `TrentService`).
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The KMS operations the grant Amazon Connect takes must permit, spelled out here rather than
/// imported so a wrong list in the implementation fails this suite: the key is used to encrypt
/// the instance's stored data — directly and through the data key envelope encryption asks for
/// — and to decrypt it again, as `GrantOperation` names those operations
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
const GRANT_OPERATIONS: [&str; 3] = ["Encrypt", "Decrypt", "GenerateDataKey"];

/// The one `EncryptionType` an `EncryptionConfig` names a KMS key under
/// (`smithy_query(query="shape",shape="EncryptionType")` of the Connect model).
const KMS_ENCRYPTION_TYPE: &str = "KMS";

/// How long a poll keeps looking before it gives up. Generous on purpose: grant listing is
/// eventually consistent, and this only bounds a wait that would otherwise never end, so
/// neither a slow nor a loaded host decides the outcome.
const POLL_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(10);

/// Amazon Connect and AWS KMS over ONE shared engine, as `core/router/src/lib.rs` mounts them,
/// so Connect's in-process callback reaches this very KMS.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the two services, not SigV4: each call carries a credential scope so
    // the router can name the service it addresses.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_connect_amazonconnectservice::EmulatedService::new(engine),
    );
    router
}

/// One answered request: its status, the `x-amzn-errortype` error code the protocol names a
/// modelled error shape with (empty on a success), and the parsed JSON body.
struct Answered {
    status: u16,
    error_code: String,
    body: Value,
}

/// One request to the service whose SigV4 signing name is `signing_name`, with `headers` beside
/// the signing ones.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    headers: &[(&str, String)],
    payload: Bytes,
) -> Answered {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, value);
    }
    let response = router
        .dispatch(builder.body(payload).expect("a well-formed test request"))
        .await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answered {
        status,
        error_code,
        body,
    }
}

/// One Amazon Connect call (`restJson1`).
async fn connect(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answered {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    send(
        router,
        "connect",
        method,
        uri,
        &[("content-type", "application/json".to_string())],
        payload,
    )
    .await
}

/// One AWS KMS call (`awsJson1_1`, `X-Amz-Target: TrentService.<Operation>`).
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answered {
    send(
        router,
        "kms",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1".to_string()),
            ("x-amz-target", format!("{KMS_TARGET_PREFIX}.{operation}")),
        ],
        Bytes::from(body.to_string()),
    )
    .await
}

/// One AWS KMS call that must be served.
async fn kms_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let answered = kms(router, operation, body).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: kms:{operation} must succeed, got {} {}",
        answered.status, answered.body
    );
    answered.body
}

/// A member of `value` as a string, or `"<unset>"` when it is absent — so an assertion reports
/// the missing member rather than panicking on it.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// `CreateInstance`, handing back the instance's id and the `ServiceRole` every reader reports
/// for it — the principal the grant below must be taken for, read off the service rather than
/// rebuilt here.
async fn create_instance(router: &MultiServiceRouter, case: &str, alias: &str) -> (String, String) {
    let created = connect(
        router,
        "PUT",
        "/instance",
        Some(&json!({
            "IdentityManagementType": "CONNECT_MANAGED",
            "InstanceAlias": alias,
            "InboundCallsEnabled": true,
            "OutboundCallsEnabled": true,
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateInstance must succeed, got {} {}",
        created.status, created.body
    );
    let id = member(&created.body, "Id");
    let described = connect(router, "GET", &format!("/instance/{id}"), None).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeInstance must succeed, got {} {}",
        described.status, described.body
    );
    let service_role = member(&described.body["Instance"], "ServiceRole");
    assert!(
        service_role.starts_with(&format!("arn:aws:iam::{ACCOUNT}:role/aws-service-role/")),
        "case {case:?}: expected a service-linked role ARN, got {service_role}"
    );
    (id, service_role)
}

/// `AssociateInstanceStorageConfig`.
async fn associate(
    router: &MultiServiceRouter,
    instance_id: &str,
    resource_type: &str,
    storage_config: &Value,
) -> Answered {
    connect(
        router,
        "PUT",
        &format!("/instance/{instance_id}/storage-config"),
        Some(&json!({ "ResourceType": resource_type, "StorageConfig": storage_config })),
    )
    .await
}

/// `DisassociateInstanceStorageConfig`.
async fn disassociate(
    router: &MultiServiceRouter,
    instance_id: &str,
    association_id: &str,
    resource_type: &str,
) -> Answered {
    connect(
        router,
        "DELETE",
        &format!(
            "/instance/{instance_id}/storage-config/{association_id}?resourceType={resource_type}"
        ),
        None,
    )
    .await
}

/// `DescribeInstanceStorageConfig`.
async fn storage_config(
    router: &MultiServiceRouter,
    instance_id: &str,
    association_id: &str,
    resource_type: &str,
) -> Answered {
    connect(
        router,
        "GET",
        &format!(
            "/instance/{instance_id}/storage-config/{association_id}?resourceType={resource_type}"
        ),
        None,
    )
    .await
}

/// The grants `kms:ListGrants` reports on `key` whose grantee is `principal` — the grants taken
/// FOR that one instance, found the way a client finds them.
async fn grants_for(
    router: &MultiServiceRouter,
    case: &str,
    key: &str,
    principal: &str,
) -> Vec<Value> {
    let listed = kms_ok(router, case, "ListGrants", &json!({ "KeyId": key })).await;
    listed["Grants"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|grant| member(grant, "GranteePrincipal") == principal)
        .collect()
}

/// Look at the grants `key` carries for `principal` again and again until `settled` holds of
/// them, and answer them then.
///
/// Grant listing is eventually consistent, so the CONDITION is waited for rather than a span of
/// wall clock: the deadline is generous and only bounds a wait that would never end.
async fn grants_until(
    router: &MultiServiceRouter,
    case: &str,
    key: &str,
    principal: &str,
    expectation: &str,
    settled: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    let since = ::std::time::Instant::now();
    loop {
        let found = grants_for(router, case, key, principal).await;
        if settled(&found) {
            return found;
        }
        assert!(
            since.elapsed() < POLL_DEADLINE,
            "case {case:?}: kms:ListGrants never reported {expectation} for {principal}; it last \
             reported {found:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `Operations` one grant permits, as a set.
fn operations_of(grant: &Value) -> BTreeSet<String> {
    grant["Operations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|operation| operation.as_str().unwrap_or_default().to_string())
        .collect()
}

/// An `S3` storage configuration whose bucket is encrypted under `key`, or under nothing when
/// `key` is `None`.
fn s3_config(bucket: &str, key: Option<&str>) -> Value {
    let mut config = json!({
        "StorageType": "S3",
        "S3Config": { "BucketName": bucket, "BucketPrefix": "connect" },
    });
    if let Some(key) = key {
        config["S3Config"]["EncryptionConfig"] =
            json!({ "EncryptionType": KMS_ENCRYPTION_TYPE, "KeyId": key });
    }
    config
}

/// A `KINESIS_VIDEO_STREAM` storage configuration encrypted under `key`, which that storage
/// type's settings require.
fn kinesis_video_config(key: &str) -> Value {
    json!({
        "StorageType": "KINESIS_VIDEO_STREAM",
        "KinesisVideoStreamConfig": {
            "Prefix": "media",
            "RetentionPeriodHours": 1,
            "EncryptionConfig": { "EncryptionType": KMS_ENCRYPTION_TYPE, "KeyId": key },
        },
    })
}

/// A key policy of the default root statement plus `extra`.
fn key_policy(extra: &[Value]) -> String {
    let mut statements = vec![json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": { "AWS": ACCOUNT_ROOT },
        "Action": "kms:*",
        "Resource": "*",
    })];
    statements.extend(extra.iter().cloned());
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// RULE: a storage configuration whose encryption names a key of the account's takes the
/// instance's grant on the key KMS resolves that name to — whichever storage type carries the
/// encryption and whichever identifier form named the key — and disassociating it retires that
/// grant; a configuration naming no key takes none.
#[tokio::test]
async fn an_encrypted_storage_configuration_takes_and_retires_the_instances_grant() {
    let router = emulator();

    // The key the rows name, made through KMS's own wire so every row names a key that service
    // really holds rather than an ARN this suite wrote.
    let created = kms_ok(&router, "setup", "CreateKey", &json!({})).await;
    let key_arn = member(&created["KeyMetadata"], "Arn");
    let key_id = member(&created["KeyMetadata"], "KeyId");
    let alias = "alias/connect-storage-suite";
    kms_ok(
        &router,
        "setup",
        "CreateAlias",
        &json!({ "AliasName": alias, "TargetKeyId": key_id }),
    )
    .await;

    // (case, the resource type stored, the configuration, whether it names a key)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "call recordings in a bucket encrypted under the key ARN",
            "CALL_RECORDINGS",
            s3_config("recordings-by-arn", Some(&key_arn)),
            true,
        ),
        (
            "chat transcripts in a bucket encrypted under the bare key id",
            "CHAT_TRANSCRIPTS",
            s3_config("transcripts-by-key-id", Some(&key_id)),
            true,
        ),
        (
            "exported reports in a bucket encrypted under an alias of the key",
            "SCHEDULED_REPORTS",
            s3_config("reports-by-alias", Some(alias)),
            true,
        ),
        (
            "media streams in a Kinesis video stream encrypted under the key ARN",
            "MEDIA_STREAMS",
            kinesis_video_config(&key_arn),
            true,
        ),
        (
            "attachments in a bucket with no encryption configuration",
            "ATTACHMENTS",
            s3_config("attachments-unencrypted", None),
            false,
        ),
    ];

    for (case, resource_type, config, names_a_key) in rows {
        let (instance_id, service_role) =
            create_instance(&router, case, &format!("slr-{resource_type}")).await;
        let baseline = grants_for(&router, case, &key_arn, &service_role).await;
        assert!(
            baseline.is_empty(),
            "case {case:?}: a new instance holds no grant on the key, got {baseline:?}"
        );

        let associated = associate(&router, &instance_id, resource_type, &config).await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: AssociateInstanceStorageConfig must succeed, got {} {}",
            associated.status, associated.body
        );
        let association_id = member(&associated.body, "AssociationId");

        // Read the configuration back through the service's own reader: the association is a
        // stored record, not a reported success.
        let read = storage_config(&router, &instance_id, &association_id, resource_type).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: DescribeInstanceStorageConfig must succeed, got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["StorageConfig"]["StorageType"], config["StorageType"],
            "case {case:?}: the stored configuration keeps its storage type, got {}",
            read.body["StorageConfig"]
        );

        if !names_a_key {
            let none = grants_for(&router, case, &key_arn, &service_role).await;
            assert!(
                none.is_empty(),
                "case {case:?}: a configuration naming no key takes no grant, got {none:?}"
            );
            continue;
        }

        let held = grants_until(
            &router,
            case,
            &key_arn,
            &service_role,
            "one grant for the instance's role",
            |found| found.len() == 1,
        )
        .await;
        let grant = &held[0];
        assert_eq!(
            member(grant, "GranteePrincipal"),
            service_role,
            "case {case:?}: the grantee is the instance's own role, got {grant}"
        );
        assert_eq!(
            member(grant, "RetiringPrincipal"),
            service_role,
            "case {case:?}: the role the grant was taken for retires it, got {grant}"
        );
        assert_eq!(
            member(grant, "KeyId"),
            key_arn,
            "case {case:?}: the grant is on the key the identifier resolved to, got {grant}"
        );
        assert_eq!(
            operations_of(grant),
            GRANT_OPERATIONS
                .iter()
                .map(|operation| (*operation).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: the grant permits exactly the storage operations, got {}",
            grant["Operations"]
        );

        // Removing the configuration the grant was taken for leaves no authorization behind.
        let removed = disassociate(&router, &instance_id, &association_id, resource_type).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: DisassociateInstanceStorageConfig must succeed, got {} {}",
            removed.status, removed.body
        );
        let left = grants_until(
            &router,
            case,
            &key_arn,
            &service_role,
            "no grant for the instance's role",
            <[Value]>::is_empty,
        )
        .await;
        assert!(
            left.is_empty(),
            "case {case:?}: disassociating retires the grant, got {left:?}"
        );
    }
}

/// RULE: a key KMS will not let the service take the instance's grant on is a key the data
/// cannot be written under, so the association is refused as the key it could not find —
/// naming that key — and nothing is stored.
///
/// The rows differ along the way the key withholds the grant: a policy that denies grant
/// creation outright, and one that denies it only for calls arriving through this service's own
/// path to the key (`kms:ViaService`), which is the clause a key policy written for an Amazon
/// Connect instance's storage is scoped by.
#[tokio::test]
async fn a_key_that_withholds_grant_creation_refuses_the_association() {
    let rows: Vec<(&str, Value)> = vec![
        (
            "a policy that denies grant creation outright",
            json!({
                "Effect": "Deny",
                "Principal": { "AWS": ACCOUNT_ROOT },
                "Action": "kms:CreateGrant",
                "Resource": "*",
            }),
        ),
        (
            "a policy that denies grant creation through this service's path to the key",
            json!({
                "Effect": "Deny",
                "Principal": { "AWS": ACCOUNT_ROOT },
                "Action": "kms:CreateGrant",
                "Resource": "*",
                "Condition": {
                    "StringEquals": {
                        "kms:ViaService": format!("connect.{REGION}.amazonaws.com"),
                    },
                },
            }),
        ),
    ];

    for (case, denial) in rows {
        let router = emulator();
        let created = kms_ok(&router, case, "CreateKey", &json!({})).await;
        let key_arn = member(&created["KeyMetadata"], "Arn");
        kms_ok(
            &router,
            case,
            "PutKeyPolicy",
            &json!({
                "KeyId": key_arn,
                "PolicyName": "default",
                "Policy": key_policy(&[denial]),
            }),
        )
        .await;

        let (instance_id, service_role) = create_instance(&router, case, "slr-withheld").await;
        let refused = associate(
            &router,
            &instance_id,
            "CALL_RECORDINGS",
            &s3_config("recordings-withheld", Some(&key_arn)),
        )
        .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected the association to be refused 404, got {} {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {} {}",
            refused.error_code, refused.body
        );
        assert_eq!(
            refused.body["Message"],
            json!(format!("KMS key not found : {key_arn}")),
            "case {case:?}: expected the refusal to name the key, got {}",
            refused.body
        );

        // Nothing was stored for the refused association, and nothing was left on the key.
        let listed = connect(
            &router,
            "GET",
            &format!("/instance/{instance_id}/storage-configs?resourceType=CALL_RECORDINGS"),
            None,
        )
        .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListInstanceStorageConfigs must succeed, got {} {}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.body["StorageConfigs"],
            json!([]),
            "case {case:?}: a refused association stores no configuration, got {}",
            listed.body
        );
        let left = grants_for(&router, case, &key_arn, &service_role).await;
        assert!(
            left.is_empty(),
            "case {case:?}: a refused association leaves no grant on the key, got {left:?}"
        );
    }
}

/// RULE: the grant travels with the configuration it was taken for — re-keying a configuration
/// takes the grant the new key needs and retires the one the old key carried, because an
/// authorization outlives nothing it was taken for.
#[tokio::test]
async fn re_keying_a_configuration_moves_the_grant_to_the_new_key() {
    let case = "re-keying a bucket's encryption";
    let router = emulator();

    let first = kms_ok(&router, case, "CreateKey", &json!({})).await;
    let first_arn = member(&first["KeyMetadata"], "Arn");
    let second = kms_ok(&router, case, "CreateKey", &json!({})).await;
    let second_arn = member(&second["KeyMetadata"], "Arn");

    let (instance_id, service_role) = create_instance(&router, case, "slr-rekey").await;
    let associated = associate(
        &router,
        &instance_id,
        "CALL_RECORDINGS",
        &s3_config("recordings-rekey", Some(&first_arn)),
    )
    .await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: AssociateInstanceStorageConfig must succeed, got {} {}",
        associated.status, associated.body
    );
    let association_id = member(&associated.body, "AssociationId");
    grants_until(
        &router,
        case,
        &first_arn,
        &service_role,
        "one grant on the first key",
        |found| found.len() == 1,
    )
    .await;

    let updated = connect(
        &router,
        "POST",
        &format!(
            "/instance/{instance_id}/storage-config/{association_id}\
             ?resourceType=CALL_RECORDINGS"
        ),
        Some(&json!({
            "ResourceType": "CALL_RECORDINGS",
            "StorageConfig": s3_config("recordings-rekey", Some(&second_arn)),
        })),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: UpdateInstanceStorageConfig must succeed, got {} {}",
        updated.status, updated.body
    );

    let moved_to = grants_until(
        &router,
        case,
        &second_arn,
        &service_role,
        "one grant on the replacement key",
        |found| found.len() == 1,
    )
    .await;
    assert_eq!(
        operations_of(&moved_to[0]),
        GRANT_OPERATIONS
            .iter()
            .map(|operation| (*operation).to_string())
            .collect::<BTreeSet<String>>(),
        "case {case:?}: the replacement grant permits the same operations, got {}",
        moved_to[0]["Operations"]
    );
    let left_behind = grants_until(
        &router,
        case,
        &first_arn,
        &service_role,
        "no grant on the superseded key",
        <[Value]>::is_empty,
    )
    .await;
    assert!(
        left_behind.is_empty(),
        "case {case:?}: re-keying retires the grant the old key carried, got {left_behind:?}"
    );
}
