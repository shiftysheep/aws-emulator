// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER MANAGED KMS key an elastic cluster is encrypted with, end to end over the
//! wire, with KMS mounted beside this service.
//!
//! RULE: `kmsKeyId` is "the KMS key identifier to use to encrypt the new elastic cluster …
//! you can use the KMS key alias instead of the ARN"
//! (`smithy_query(query="doc",shape="CreateClusterInput",member="kmsKeyId")`), so the value a
//! request carries is a REFERENCE and the key behind it is KMS's to resolve. Three things
//! follow, and this suite asserts each over a table of inputs:
//!
//! 1. The cluster records the KEY: `cluster.kmsKeyId` is the ARN `kms:DescribeKey` reports for
//!    the reference (`KeyMetadata$Arn`), whichever of the forms a key identifier takes named
//!    it, so `alias/` never reaches a response.
//! 2. A key KMS will not encrypt under refuses the create — the identifier resolves to no key,
//!    the key's `KeyState` admits no cryptographic use, or no data key can be generated under
//!    it — with the answer KMS gave, and nothing is created: no cluster of that name is listed
//!    and the key gains no grant. Once the only thing that blocked it is lifted, the identical
//!    request is the one that succeeds.
//! 3. A cluster encrypted with such a key holds a KMS GRANT on it for the service principal
//!    this service calls KMS as, permitting the key operations an encrypted cluster needs and
//!    retirable by that same principal — and `DeleteCluster` retires it, so `kms:ListGrants`
//!    reports none for that grantee once the cluster is gone.
//!
//! The last two suites are KMS's own half of the same contract: a grant's grantee "is the
//! identity that gets the permissions specified in the grant", and "if the grantee principal
//! is an Amazon Web Services service, the GranteePrincipal field contains an Amazon Web
//! Services service principal"
//! (`smithy_query(query="doc",shape="GrantListEntry",member="GranteePrincipal")` in the KMS
//! model), so a `GranteePrincipal` naming an AWS service by its published principal name is a
//! principal KMS resolves — the request reaches AUTHORIZATION, where the key's own policy
//! decides it, rather than being refused for the shape of the value.
//!
//! The rows span what the rule generalises over: the FORM of the key reference (its ARN, its
//! key id, an alias name, an alias ARN), the WAY a key fails the rule (absent key, absent
//! alias, two unusable key states, two kinds of key no data key can be generated under), and
//! the form a grant principal is named in. No row writes a key id, a key ARN, a grant id or a
//! request id: each of those is generated per run and is read from what KMS reported.
//!
//! KMS is mounted beside this service over ONE engine, exactly as `core/router/src/lib.rs`
//! mounts them, so this service's in-process callback reaches this very KMS; the suite needs
//! this service and the key service it depends on and nothing else, so it lives in this
//! crate's own test binary rather than in the router's.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for. A KMS key is a regional resource, so it is
/// also where a reference carrying no Region of its own is resolved.
const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The `X-Amz-Target` prefix KMS routes on (its service shape is `TrentService`).
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The service principal this service calls KMS as, for [`REGION`] — written out here rather
/// than imported, so a service that names another principal fails this suite.
const SERVICE_PRINCIPAL: &str = "docdb-elastic.us-west-2.amazonaws.com";

/// The KMS operations the grant an encrypted cluster holds must permit, in the order
/// `GrantOperation` declares its values — which is the order a grant reader reports them in
/// (`smithy_query(query="shape",shape="GrantOperation")` in the KMS model). Spelled out here
/// so a service that takes another set fails this suite.
const GRANT_OPERATIONS: [&str; 5] = [
    "Decrypt",
    "GenerateDataKey",
    "GenerateDataKeyWithoutPlaintext",
    "CreateGrant",
    "DescribeKey",
];

/// How many grants one cluster takes on the key it is encrypted with.
const GRANTS_PER_CLUSTER: usize = 1;

/// The clause a refusal relayed from KMS CLOSES with, whatever answer it relays: there is no
/// proxy in front of an in-process call.
const RELAY_SUFFIX: &str = "; Proxy: null)";

/// This service and KMS over ONE shared engine, as `core/router/src/lib.rs` mounts them —
/// with the engine handed back, so a suite can read the account's event history out of the
/// very store the services write it to.
fn emulator_over(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(engine),
    ));
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// This service and KMS over one engine of their own.
fn emulator() -> MultiServiceRouter {
    emulator_over(&Arc::new(engine::InMemoryEngine::new()))
}

/// Every KMS call the account's event history records as made BY this service, as
/// `<eventName>` paired with the resources the record names — the records CloudTrail reports
/// with `userIdentity.invokedBy` naming the service that made the call, and the `Resources` a
/// lookup by resource selects such a record on.
fn kms_calls_made_by_this_service(
    engine: &Arc<engine::InMemoryEngine>,
) -> Vec<(String, Vec<String>)> {
    let log = ::service_common::on_behalf_of_calls::management_event_log(&**engine)
        .expect("the account's event history");
    let recorded = log.lock();
    recorded
        .iter()
        .filter(|event| {
            event.call.event_source == "kms.amazonaws.com"
                && event.call.invoked_by.as_deref() == Some("docdb-elastic.amazonaws.com")
        })
        .map(|event| {
            (
                event.call.event_name.clone(),
                event
                    .call
                    .resources
                    .iter()
                    .map(|resource| {
                        format!("{}/{}", resource.resource_type, resource.resource_name)
                    })
                    .collect(),
            )
        })
        .collect()
}

/// A SigV4 `Authorization` header for `signing_name` in [`REGION`].
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One `restJson1` call to this service.
async fn docdb(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization("docdb-elastic"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    answered(router, request).await
}

/// One `awsJson1_1` call to KMS.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("authorization", authorization("kms"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{KMS_TARGET_PREFIX}.{operation}"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    answered(router, request).await
}

/// The status and the parsed body of one dispatched request.
async fn answered(
    router: &MultiServiceRouter,
    request: http::Request<bytes::Bytes>,
) -> (u16, Value) {
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A KMS call that must be served, or a panic naming the case and what came back instead.
async fn kms_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answer) = kms(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from kms:{operation}, got {status} with {answer}"
    );
    answer
}

/// The wire error code of an error response (`__type`, bare or namespaced).
fn error_code(body: &Value) -> String {
    let raw = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// The `message` of an error response, under either spelling.
fn message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// A member of `value` as a string, or `"<unset>"` when it is absent.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// A `CreateCluster` body naming `kms_key_id` when one is given.
fn create_body(name: &str, kms_key_id: Option<&str>) -> Value {
    let mut body = json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
        "shardInstanceCount": 1,
    });
    if let Some(key) = kms_key_id {
        body["kmsKeyId"] = json!(key);
    }
    body
}

/// Create one cluster, answered with the status and the body.
async fn create_cluster(
    router: &MultiServiceRouter,
    name: &str,
    kms_key_id: Option<&str>,
) -> (u16, Value) {
    docdb(router, "POST", "/cluster", Some(create_body(name, kms_key_id))).await
}

/// The ARN of the cluster named `name`, or `None` when `ListClusters` reports none.
async fn listed_cluster(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, answer) = docdb(router, "GET", "/clusters", None).await;
    assert_eq!(
        status, 200,
        "ListClusters must be served, got {status} with {answer}"
    );
    answer
        .get("clusters")?
        .as_array()?
        .iter()
        .find(|cluster| member(cluster, "clusterName") == name)
        .map(|cluster| member(cluster, "clusterArn"))
}

/// Every grant `kms:ListGrants` reports on `key_arn` whose grantee is `grantee`.
async fn grants_for(router: &MultiServiceRouter, key_arn: &str, grantee: &str) -> Vec<Value> {
    let listed = kms_ok(router, "list grants", "ListGrants", &json!({"KeyId": key_arn})).await;
    listed
        .get("Grants")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|grant| member(grant, "GranteePrincipal") == grantee)
        .collect()
}

/// A symmetric encryption key of this Region, made through KMS's own wire: its key id and its
/// ARN as KMS reports them, so no suite writes either.
async fn a_key(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let created = kms_ok(router, case, "CreateKey", &json!({})).await;
    let metadata = created
        .get("KeyMetadata")
        .cloned()
        .unwrap_or(Value::Null);
    (member(&metadata, "KeyId"), member(&metadata, "Arn"))
}

/// RULE 1 and 3: whichever form named the key, the cluster records the KEY — the ARN KMS
/// resolves the reference to — and holds exactly the grants an encrypted cluster needs on it,
/// which `DeleteCluster` retires.
#[tokio::test]
async fn a_cluster_records_the_key_its_reference_resolves_to_and_holds_a_grant_on_it() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_over(&engine);
    let (key_id, key_arn) = a_key(&router, "setup").await;
    let alias = "alias/docdb-elastic-suite-key";
    kms_ok(
        &router,
        "setup",
        "CreateAlias",
        &json!({"AliasName": alias, "TargetKeyId": key_arn}),
    )
    .await;
    let alias_arn = format!("arn:aws:kms:{REGION}:{ACCOUNT}:{alias}");

    // (case, the cluster's name, the reference the request names the key by) — every form a
    // key identifier takes, per `DescribeKeyRequest$KeyId` in the KMS model.
    let rows = [
        ("the key's own ARN", "key-by-arn", key_arn.clone()),
        ("the key id", "key-by-id", key_id.clone()),
        ("an alias of the key", "key-by-alias", alias.to_string()),
        ("the alias ARN", "key-by-alias-arn", alias_arn.clone()),
    ];
    for (case, name, reference) in rows {
        let before = grants_for(&router, &key_arn, SERVICE_PRINCIPAL).await.len();

        let (status, created) = create_cluster(&router, name, Some(&reference)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} with {created}"
        );
        let cluster = created.get("cluster").cloned().unwrap_or(Value::Null);
        assert_eq!(
            member(&cluster, "kmsKeyId"),
            key_arn,
            "case {case:?}: expected the cluster to record the key ARN {key_arn:?}, got {cluster}"
        );
        let cluster_arn = member(&cluster, "clusterArn");

        // The read answers the same key: what the create reported came from the record, so a
        // reader of that record reports it too.
        let (status, read_back) = docdb(
            &router,
            "GET",
            &format!("/cluster/{}", label(&cluster_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetCluster to be served, got {status} with {read_back}"
        );
        assert_eq!(
            member(&read_back["cluster"], "kmsKeyId"),
            key_arn,
            "case {case:?}: expected GetCluster to report the key ARN {key_arn:?}, got \
             {read_back}"
        );

        // The authorization the cluster holds on the key, as the key's own grant list reports
        // it: one more grant for this service's principal than the key carried before.
        let grants = grants_for(&router, &key_arn, SERVICE_PRINCIPAL).await;
        assert_eq!(
            grants.len(),
            before + GRANTS_PER_CLUSTER,
            "case {case:?}: expected {GRANTS_PER_CLUSTER} more grant(s) for \
             {SERVICE_PRINCIPAL}, got {} where there were {before}",
            grants.len()
        );
        let taken = grants.last().expect("a grant for this cluster");
        assert_eq!(
            member(taken, "KeyId"),
            key_arn,
            "case {case:?}: expected the grant to name the key ARN, got {taken}"
        );
        assert_eq!(
            member(taken, "RetiringPrincipal"),
            SERVICE_PRINCIPAL,
            "case {case:?}: expected the grant retirable by {SERVICE_PRINCIPAL}, got {taken}"
        );
        let operations: Vec<String> = taken
            .get("Operations")
            .and_then(Value::as_array)
            .map(|values| values.iter().map(|value| value.to_string()).collect())
            .unwrap_or_default();
        let expected: Vec<String> = GRANT_OPERATIONS
            .iter()
            .map(|operation| json!(operation).to_string())
            .collect();
        assert_eq!(
            operations, expected,
            "case {case:?}: expected the grant to permit {expected:?}, got {operations:?}"
        );

        // Deleting the cluster retires what it held: nothing the cluster was authorized for is
        // left once the cluster is not.
        let (status, deleted) = docdb(
            &router,
            "DELETE",
            &format!("/cluster/{}", label(&cluster_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to be served, got {status} with {deleted}"
        );
        let left = grants_for(&router, &key_arn, SERVICE_PRINCIPAL).await;
        assert_eq!(
            left.len(),
            before,
            "case {case:?}: expected the delete to retire the cluster's grant, leaving \
             {before}, got {}",
            left.len()
        );

        // None of those KMS calls was one the client made: the client called this service, and
        // the calls its cluster needed were made by this service FOR that client, which is
        // what the account's event history records them as — each naming the key it acted on,
        // the key this service RESOLVED, so a reader auditing that key finds them.
        let recorded = kms_calls_made_by_this_service(&engine);
        let on_the_key = format!("AWS::KMS::Key/{key_arn}");
        for expected in [
            "DescribeKey",
            "GenerateDataKey",
            "Decrypt",
            "CreateGrant",
            "RetireGrant",
        ] {
            assert!(
                recorded
                    .iter()
                    .any(|(name, resources)| name == expected
                        && resources.contains(&on_the_key)),
                "case {case:?}: expected the account's event history to record kms:{expected} \
                 as made by this service on {on_the_key:?}, got {recorded:?}"
            );
        }
    }
}

/// Percent-encode one `@httpLabel` value: a label is a single path segment and an ARN carries
/// both `:` and `/`, so neither may survive raw.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// What a row expects of the refusal.
enum Expected {
    /// KMS's own answer about the key, relayed: the sentence KMS worded and the code it
    /// answered under, read from the KMS call this service makes rather than written here.
    Relayed { sentence: String, code: String },
    /// This service's own judgement of the state KMS reported the key in, which states no call
    /// because none was made.
    State(&'static str),
}

/// RULE 2: a key KMS will not encrypt under refuses the create, with the answer KMS gave, and
/// leaves nothing behind.
#[tokio::test]
async fn a_key_kms_will_not_encrypt_under_refuses_the_create() {
    let router = emulator();

    // A key this Region's KMS resolves nothing for: its key id is this suite's own text, never
    // one KMS minted.
    let absent_key = format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/11111111-2222-4333-8444-555555555555");
    let absent_alias = "alias/docdb-elastic-no-such-alias";

    // A key of this Region its owner has turned off.
    let (_, disabled) = a_key(&router, "setup: a key to disable").await;
    kms_ok(
        &router,
        "setup",
        "DisableKey",
        &json!({"KeyId": disabled.clone()}),
    )
    .await;

    // A key whose deletion is scheduled, which is the other state that admits no use here.
    let (_, pending) = a_key(&router, "setup: a key to schedule for deletion").await;
    kms_ok(
        &router,
        "setup",
        "ScheduleKeyDeletion",
        &json!({"KeyId": pending.clone(), "PendingWindowInDays": 7}),
    )
    .await;

    // Two kinds of key no data key can be generated under: an asymmetric key, whose material
    // is a key pair, and a MAC key, which authenticates rather than encrypts.
    let asymmetric = kms_ok(
        &router,
        "setup",
        "CreateKey",
        &json!({"KeySpec": "RSA_2048", "KeyUsage": "ENCRYPT_DECRYPT"}),
    )
    .await;
    let asymmetric = member(&asymmetric["KeyMetadata"], "Arn");
    let mac = kms_ok(
        &router,
        "setup",
        "CreateKey",
        &json!({"KeySpec": "HMAC_256", "KeyUsage": "GENERATE_VERIFY_MAC"}),
    )
    .await;
    let mac = member(&mac["KeyMetadata"], "Arn");

    // (case, the cluster's name, the reference, what the refusal must carry, whether this
    // Region's KMS HOLDS the key the reference names — only such a key has a grant list to
    // audit afterwards)
    let rows = vec![
        (
            "a key ARN this Region resolves no key for",
            "absent-key",
            absent_key.clone(),
            relayed_describe(&router, &absent_key).await,
            false,
        ),
        (
            "an alias this Region holds no key under",
            "absent-alias",
            absent_alias.to_string(),
            relayed_describe(&router, absent_alias).await,
            false,
        ),
        (
            "a key its owner disabled",
            "disabled-key",
            disabled.clone(),
            Expected::State("Disabled"),
            true,
        ),
        (
            "a key whose deletion is scheduled",
            "pending-key",
            pending.clone(),
            Expected::State("PendingDeletion"),
            true,
        ),
        (
            "an asymmetric key",
            "asymmetric-key",
            asymmetric.clone(),
            relayed_data_key(&router, &asymmetric).await,
            true,
        ),
        (
            "a MAC key",
            "mac-key",
            mac.clone(),
            relayed_data_key(&router, &mac).await,
            true,
        ),
    ];

    for (case, name, reference, expected, kms_holds_the_key) in rows {
        let (status, refused) = create_cluster(&router, name, Some(&reference)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused}"
        );
        let said = message(&refused);
        match &expected {
            Expected::Relayed { sentence, code } => {
                let head = format!(
                    "{sentence} (Service: AWSKMS; Status Code: 400; Error Code: {code}; \
                     Request ID: "
                );
                assert!(
                    said.starts_with(&head) && said.ends_with(RELAY_SUFFIX),
                    "case {case:?}: expected a message opening {head:?} and closing \
                     {RELAY_SUFFIX:?}, got {said:?}"
                );
            }
            Expected::State(key_state) => {
                let want = format!(
                    "KMS Key is {key_state} (Service: null; Status Code: 0; Error Code: null; \
                     Request ID: null; Proxy: null)"
                );
                assert_eq!(
                    said, want,
                    "case {case:?}: expected {want:?}, got {said:?}"
                );
            }
        }

        // Nothing was created and nothing was authorized: a refused create leaves no cluster
        // of that name and no grant on the key it named.
        assert_eq!(
            listed_cluster(&router, name).await,
            None,
            "case {case:?}: expected no cluster named {name:?} to be listed"
        );
        if kms_holds_the_key {
            let grants = grants_for(&router, &reference, SERVICE_PRINCIPAL).await;
            assert!(
                grants.is_empty(),
                "case {case:?}: expected no grant for {SERVICE_PRINCIPAL} on the key, got \
                 {grants:?}"
            );
        }
    }

    // The CONTROL: only the key's state blocked the disabled row, so the identical request is
    // the one that succeeds once the owner turns the key back on.
    kms_ok(&router, "control", "EnableKey", &json!({"KeyId": disabled.clone()})).await;
    let (status, created) = create_cluster(&router, "disabled-key", Some(&disabled)).await;
    assert_eq!(
        status, 200,
        "case \"the re-enabled key\": expected the identical request to be served, got \
         {status} with {created}"
    );
    assert_eq!(
        member(&created["cluster"], "kmsKeyId"),
        disabled,
        "case \"the re-enabled key\": expected the cluster to record the key ARN, got {created}"
    );
}

/// KMS's own answer about the key `reference` names, read from `kms:DescribeKey` — the call
/// this service makes to resolve it — so no wording of this suite's own can pass the
/// assertion.
async fn relayed_describe(router: &MultiServiceRouter, reference: &str) -> Expected {
    let (status, refused) = kms(router, "DescribeKey", &json!({"KeyId": reference})).await;
    assert_eq!(
        status, 400,
        "setup: kms:DescribeKey on {reference:?} must be refused, got {status} with {refused}"
    );
    Expected::Relayed {
        sentence: message(&refused),
        code: error_code(&refused),
    }
}

/// KMS's own answer about generating a data key under the key `reference` names, read from the
/// call this service makes to mint the cluster's storage key.
async fn relayed_data_key(router: &MultiServiceRouter, reference: &str) -> Expected {
    let (status, refused) = kms(
        router,
        "GenerateDataKey",
        &json!({"KeyId": reference, "KeySpec": "AES_256"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "setup: kms:GenerateDataKey on {reference:?} must be refused, got {status} with {refused}"
    );
    Expected::Relayed {
        sentence: message(&refused),
        code: error_code(&refused),
    }
}

/// RULE (KMS's half): an AWS SERVICE named by its published principal name is one of the
/// identities a grant's principal members denote, so such a request is resolved and
/// authorized; a value in neither of the forms a grant principal takes names no identity at
/// all.
#[tokio::test]
async fn a_grant_principal_may_name_an_aws_service() {
    let router = emulator();
    let (_, key_arn) = a_key(&router, "setup").await;

    // (case, the grantee the request names) — the regional principal a service's use of a
    // regional key carries, the global form, and another service's, so no case is keyed to one
    // service's name.
    let accepted = [
        ("this service's regional principal", SERVICE_PRINCIPAL),
        ("a global service principal", "docdb-elastic.amazonaws.com"),
        ("another service's principal", "ecr.us-west-2.amazonaws.com"),
        (
            "an identity of the account, as an ARN",
            "arn:aws:iam::000000000000:root",
        ),
    ];
    for (case, grantee) in accepted {
        let (status, answer) = kms(
            &router,
            "CreateGrant",
            &json!({
                "KeyId": key_arn,
                "GranteePrincipal": grantee,
                "RetiringPrincipal": grantee,
                "Operations": ["Decrypt"],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected kms:CreateGrant to be served, got {status} with {answer}"
        );
        let grants = grants_for(&router, &key_arn, grantee).await;
        assert_eq!(
            grants.len(),
            1,
            "case {case:?}: expected exactly one grant for {grantee:?}, got {grants:?}"
        );
    }

    // (case, a value in NEITHER form)
    let refused = [
        ("a bare word", "docdb-elastic"),
        ("a host of no AWS endpoint zone", "docdb-elastic.example.com"),
        (
            "an ARN naming no identity",
            "arn:aws:iam::000000000000:policy/ReadOnly",
        ),
        ("a key ARN", "arn:aws:kms:us-west-2:000000000000:key/abc"),
    ];
    for (case, grantee) in refused {
        let (status, answer) = kms(
            &router,
            "CreateGrant",
            &json!({
                "KeyId": key_arn,
                "GranteePrincipal": grantee,
                "Operations": ["Decrypt"],
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "InvalidArnException",
            "case {case:?}: expected InvalidArnException, got {answer}"
        );
        assert_eq!(
            message(&answer),
            format!("ARN is not valid: {grantee}"),
            "case {case:?}: expected the refusal to name the value, got {answer}"
        );
    }
}

/// RULE: a key whose own policy explicitly denies `kms:CreateGrant` refuses the grant with the
/// authorization verdict — and with it the create that needs one, which is answered the
/// denial KMS gave and leaves nothing behind. Lift the deny and the identical create succeeds.
#[tokio::test]
async fn a_key_policy_denying_create_grant_refuses_the_grant_and_the_cluster() {
    let router = emulator();
    let (_, key_arn) = a_key(&router, "setup").await;
    let root = format!("arn:aws:iam::{ACCOUNT}:root");

    // The policy KMS itself wrote for the key, kept so the control below can put it back.
    let original = kms_ok(
        &router,
        "setup",
        "GetKeyPolicy",
        &json!({"KeyId": key_arn, "PolicyName": "default"}),
    )
    .await;
    let original = member(&original, "Policy");

    let denying = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "Root",
                "Effect": "Allow",
                "Principal": {"AWS": root},
                "Action": "kms:*",
                "Resource": "*",
            },
            {
                "Sid": "NoGrants",
                "Effect": "Deny",
                "Principal": {"AWS": root},
                "Action": "kms:CreateGrant",
                "Resource": "*",
            },
        ],
    });
    kms_ok(
        &router,
        "setup",
        "PutKeyPolicy",
        &json!({
            "KeyId": key_arn,
            "PolicyName": "default",
            "Policy": denying.to_string(),
        }),
    )
    .await;

    // A grant asked for DIRECTLY meets the deny: the grantee is resolved, the key policy is
    // evaluated, and the answer is the authorization verdict rather than anything about the
    // shape of the request.
    let (status, direct) = kms(
        &router,
        "CreateGrant",
        &json!({
            "KeyId": key_arn,
            "GranteePrincipal": SERVICE_PRINCIPAL,
            "RetiringPrincipal": SERVICE_PRINCIPAL,
            "Operations": ["Decrypt"],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a direct grant\": expected HTTP 400, got {status} with {direct}"
    );
    assert_eq!(
        error_code(&direct),
        "AccessDeniedException",
        "case \"a direct grant\": expected AccessDeniedException, got {direct}"
    );
    let denial = message(&direct);
    let clause = format!(
        "is not authorized to perform: kms:CreateGrant on resource: {key_arn} with an explicit \
         deny in a resource-based policy."
    );
    assert!(
        denial.starts_with("User: ") && denial.ends_with(&clause),
        "case \"a direct grant\": expected a denial naming the caller and ending {clause:?}, got \
         {denial:?}"
    );

    // The create that needs that grant is answered the SAME verdict, relayed: nothing about
    // the request is invalid, so it is this service's own authorization refusal.
    let (status, refused) = create_cluster(&router, "denied-grant-cluster", Some(&key_arn)).await;
    assert_eq!(
        status, 403,
        "case \"a create needing the grant\": expected HTTP 403, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "AccessDeniedException",
        "case \"a create needing the grant\": expected AccessDeniedException, got {refused}"
    );
    let said = message(&refused);
    assert!(
        said.contains("Error Code: AccessDeniedException")
            && said.ends_with(RELAY_SUFFIX)
            && said.contains(&clause),
        "case \"a create needing the grant\": expected the denial relayed from KMS, got {said:?}"
    );
    assert_eq!(
        listed_cluster(&router, "denied-grant-cluster").await,
        None,
        "case \"a create needing the grant\": expected no cluster to be listed"
    );
    let grants = grants_for(&router, &key_arn, SERVICE_PRINCIPAL).await;
    assert!(
        grants.is_empty(),
        "case \"a create needing the grant\": expected no grant left on the key, got {grants:?}"
    );

    // The CONTROL: only the deny blocked it, so the identical create is served once the key's
    // own policy is back.
    kms_ok(
        &router,
        "control",
        "PutKeyPolicy",
        &json!({"KeyId": key_arn, "PolicyName": "default", "Policy": original}),
    )
    .await;
    let (status, created) = create_cluster(&router, "denied-grant-cluster", Some(&key_arn)).await;
    assert_eq!(
        status, 200,
        "case \"the restored policy\": expected the identical request to be served, got \
         {status} with {created}"
    );
    assert_eq!(
        member(&created["cluster"], "kmsKeyId"),
        key_arn,
        "case \"the restored policy\": expected the cluster to record the key ARN, got {created}"
    );
    assert_eq!(
        grants_for(&router, &key_arn, SERVICE_PRINCIPAL).await.len(),
        GRANTS_PER_CLUSTER,
        "case \"the restored policy\": expected the cluster's grant on the key"
    );
}
