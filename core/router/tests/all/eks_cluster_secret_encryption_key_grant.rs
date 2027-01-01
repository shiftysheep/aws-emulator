// SPDX-License-Identifier: CC0-1.0

//! The AWS KMS GRANT an Amazon EKS cluster whose Kubernetes secrets are encrypted holds on
//! the key they are encrypted under, across the two services that own the two halves:
//! Amazon EKS writes the cluster, AWS KMS owns the key and its grants.
//!
//! RULE: **a cluster whose `encryptionConfig` names a KMS key has its Kubernetes Secrets
//! written and read under a key the caller owns, and Amazon EKS may use such a key only
//! with an authorization KMS itself holds — so a call that leaves the cluster encrypted
//! TAKES one grant on the key KMS resolves that reference to, for this service's regional
//! service principal, NAMED for the cluster (`eks-grant-` then the cluster's own name),
//! permitting the key operations the control plane performs for it
//! ([`GRANT_OPERATIONS`]) and made on behalf of that one cluster (`SourceArn`), under the
//! encryption context those operations carry ([`ENCRYPTION_CONTEXT_KEY`]);
//! `kms:ListGrants` on the key then reports it, which is how a key owner finds it, and a
//! cluster that is gone holds none. A cluster created with no `encryptionConfig` takes
//! none at all.**
//!
//! The grant lives in the KMS store, so a single-service router has no KMS to hold it:
//! that is why this suite lives here rather than in the EKS crate's own.
//!
//! The rows span what the rule generalises over: the FORM of the key reference the
//! configuration names (the key's ARN, an alias ARN, a bare alias name), whether the
//! entry names its `resources` at all, and the cluster that names no key. No row writes a
//! grant id or a key id: both are generated per run, so each is read from the service that
//! minted it.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for, and so the Region the cluster and the key
/// live in.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix KMS routes on (its service shape is `TrentService`).
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The KMS operations the grant Amazon EKS takes must permit, spelled out here rather than
/// imported so a wrong list in the implementation fails this suite: the control plane asks
/// the key to encrypt a Secret's data key, to decrypt it again, and reads the key's own
/// metadata, as `GrantOperation` names those operations
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
const GRANT_OPERATIONS: [&str; 3] = ["Encrypt", "Decrypt", "DescribeKey"];

/// The fixed prefix of the `Name` Amazon EKS gives the grant it takes for a cluster,
/// spelled out here rather than imported so a wrong prefix in the implementation fails
/// this suite.
const GRANT_NAME_PREFIX: &str = "eks-grant-";

/// The encryption-context key the cryptographic operations a cluster's control plane
/// performs on its secrets carry, and which the grant is constrained by. In AWS's own
/// `aws:` tag namespace, so no caller can produce it.
const ENCRYPTION_CONTEXT_KEY: &str = "aws:eks:context";

/// How long a poll keeps looking before it gives up. Generous on purpose: it only bounds a
/// wait that would otherwise never end, so neither a slow nor a loaded host decides the
/// outcome.
const POLL_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(10);

/// Amazon EKS and AWS KMS over ONE shared engine, as `core/router/src/lib.rs` mounts them,
/// so the grant EKS writes lands in this very KMS.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the two services, not SigV4: each call carries a credential scope
    // so the router can name the service it addresses.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(engine),
    );
    router
}

/// One answered request: its status and the parsed JSON body.
struct Answered {
    status: u16,
    body: Value,
}

/// One request to the service whose SigV4 signing name is `signing_name`.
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
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answered { status, body }
}

/// One Amazon EKS call (`restJson1`).
async fn eks(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answered {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    send(
        router,
        "eks",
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

/// A member of `value` as a string, or `"<unset>"` when it is absent — so an assertion
/// reports the missing member rather than panicking on it.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// `CreateCluster` with `encryption_config`, otherwise the smallest request this service
/// accepts; `None` names no configuration at all.
async fn create_cluster(
    router: &MultiServiceRouter,
    name: &str,
    encryption_config: Option<&Value>,
) -> Answered {
    let mut body = json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
    });
    if let Some(encryption_config) = encryption_config {
        body["encryptionConfig"] = encryption_config.clone();
    }
    eks(router, "POST", "/clusters", Some(&body)).await
}

/// The grants `kms:ListGrants` reports on `key` whose grantee is `principal` — the grants
/// an Amazon EKS cluster holds, found the way a key owner finds them.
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

/// Look at the grants `key` carries for `principal` again and again until `settled` holds
/// of them, and answer them then.
///
/// The CONDITION is waited for rather than a span of wall clock: the deadline is generous
/// and only bounds a wait that would never end.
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
            "case {case:?}: kms:ListGrants never reported {expectation} for {principal}; it \
             last reported {found:?}"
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

/// The principal a grant taken for an Amazon EKS cluster is held by: the service principal
/// this service's control plane reaches AWS KMS as in the cluster's own Region.
fn eks_principal() -> String {
    format!("eks.{REGION}.amazonaws.com")
}

/// RULE: a cluster created with an `encryptionConfig` naming a key of the account's holds
/// one grant on the key that reference resolved to — whichever form named it and whether
/// or not the entry named its `resources` — permitting exactly the control plane's key
/// operations and made on behalf of that cluster; deleting the cluster retires it; a
/// cluster that names no key takes none.
#[tokio::test]
async fn an_encrypted_cluster_takes_and_retires_its_grant_on_the_key() {
    let router = emulator();
    let case = "setup";

    // The key the rows name, made through KMS's own wire so every row names a key that
    // service really holds rather than an ARN this suite wrote.
    let created = kms_ok(&router, case, "CreateKey", &json!({})).await;
    let key_arn = member(&created["KeyMetadata"], "Arn");
    let key_id = member(&created["KeyMetadata"], "KeyId");
    let alias = "alias/eks-secrets-suite";
    kms_ok(
        &router,
        case,
        "CreateAlias",
        &json!({ "AliasName": alias, "TargetKeyId": key_id }),
    )
    .await;
    let alias_arn = format!("arn:aws:kms:{REGION}:000000000000:{alias}");

    // (case, the cluster name, the encryptionConfig as sent, whether it names a key)
    let rows: Vec<(&str, &str, Option<Value>, bool)> = vec![
        (
            "the key's own ARN, with resources named",
            "grant-key-arn",
            Some(json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": key_arn.clone() },
            }])),
            true,
        ),
        (
            "the key's own ARN, with resources omitted",
            "grant-no-resources",
            Some(json!([{ "provider": { "keyArn": key_arn.clone() } }])),
            true,
        ),
        (
            "an alias ARN of the key",
            "grant-alias-arn",
            Some(json!([{ "provider": { "keyArn": alias_arn.clone() } }])),
            true,
        ),
        (
            "a bare alias name of the key",
            "grant-bare-alias",
            Some(json!([{ "provider": { "keyArn": alias } }])),
            true,
        ),
        (
            "a cluster name of mixed case with underscores and digits",
            "Grant_Mixed_99",
            Some(json!([{ "provider": { "keyArn": key_arn.clone() } }])),
            true,
        ),
        ("no encryptionConfig at all", "grant-unencrypted", None, false),
    ];

    for (case, cluster, encryption_config, names_a_key) in rows {
        let created = create_cluster(&router, cluster, encryption_config.as_ref()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateCluster must succeed, got {} {}",
            created.status, created.body
        );
        let cluster_arn = member(&created.body["cluster"], "arn");

        if !names_a_key {
            let none = grants_for(&router, case, &key_arn, &eks_principal()).await;
            assert!(
                none.is_empty(),
                "case {case:?}: a cluster naming no key takes no grant, got {none:?}"
            );
            continue;
        }

        let held = grants_until(
            &router,
            case,
            &key_arn,
            &eks_principal(),
            "one grant for this cluster",
            |found| {
                found
                    .iter()
                    .filter(|grant| {
                        grant["Constraints"]["SourceArn"] == json!(cluster_arn.clone())
                    })
                    .count()
                    == 1
            },
        )
        .await;
        let grant = held
            .iter()
            .find(|grant| grant["Constraints"]["SourceArn"] == json!(cluster_arn.clone()))
            .unwrap_or_else(|| panic!("case {case:?}: the cluster's grant must be among {held:?}"));
        assert_eq!(
            member(grant, "KeyId"),
            key_arn,
            "case {case:?}: the grant is on the key the reference resolved to, got {grant}"
        );
        assert_eq!(
            member(grant, "Name"),
            format!("{GRANT_NAME_PREFIX}{cluster}"),
            "case {case:?}: the grant is named for the cluster it was taken for, got {grant}"
        );
        assert_eq!(
            grant["Constraints"]["EncryptionContextEquals"],
            json!({ ENCRYPTION_CONTEXT_KEY: cluster_arn.clone() }),
            "case {case:?}: the grant is confined to the context the control plane's \
             operations on this cluster's secrets carry, got {grant}"
        );
        assert_eq!(
            member(grant, "GranteePrincipal"),
            eks_principal(),
            "case {case:?}: the grantee is the service principal Amazon EKS reaches the key \
             as, got {grant}"
        );
        assert_eq!(
            member(grant, "RetiringPrincipal"),
            eks_principal(),
            "case {case:?}: the principal that took the grant retires it, got {grant}"
        );
        assert_eq!(
            operations_of(grant),
            GRANT_OPERATIONS
                .iter()
                .map(|operation| (*operation).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: the grant permits exactly the control plane's key operations, \
             got {}",
            grant["Operations"]
        );

        // A second call that changes nothing about the encryption does not take a second
        // grant: the authorization is the cluster's, not the call's.
        let again = create_cluster(&router, cluster, encryption_config.as_ref()).await;
        assert_eq!(
            again.status, 409,
            "case {case:?}: a repeated create of the same cluster is refused, got {} {}",
            again.status, again.body
        );
        let still = grants_for(&router, case, &key_arn, &eks_principal()).await;
        assert_eq!(
            still
                .iter()
                .filter(|grant| grant["Constraints"]["SourceArn"] == json!(cluster_arn.clone()))
                .count(),
            1,
            "case {case:?}: the cluster still holds exactly one grant, got {still:?}"
        );

        // The cluster that the grant was taken for goes, and the authorization with it.
        let deleted = eks(&router, "DELETE", &format!("/clusters/{cluster}"), None).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteCluster must succeed, got {} {}",
            deleted.status, deleted.body
        );
        let left = grants_until(
            &router,
            case,
            &key_arn,
            &eks_principal(),
            "no grant for this cluster",
            |found| {
                !found
                    .iter()
                    .any(|grant| grant["Constraints"]["SourceArn"] == json!(cluster_arn.clone()))
            },
        )
        .await;
        assert!(
            !left
                .iter()
                .any(|grant| grant["Constraints"]["SourceArn"] == json!(cluster_arn.clone())),
            "case {case:?}: deleting the cluster retires its grant, got {left:?}"
        );
    }
}

/// RULE (the same one, on the other call that leaves a cluster encrypted):
/// `AssociateEncryptionConfig` on a cluster created without encryption takes that
/// cluster's grant on the key it names.
#[tokio::test]
async fn associating_an_encryption_configuration_takes_the_clusters_grant() {
    let case = "an association on a running cluster";
    let router = emulator();

    let created = kms_ok(&router, case, "CreateKey", &json!({})).await;
    let key_arn = member(&created["KeyMetadata"], "Arn");

    let cluster = "grant-associated";
    let made = create_cluster(&router, cluster, None).await;
    assert_eq!(
        made.status, 200,
        "case {case:?}: CreateCluster must succeed, got {} {}",
        made.status, made.body
    );
    let cluster_arn = member(&made.body["cluster"], "arn");
    let none = grants_for(&router, case, &key_arn, &eks_principal()).await;
    assert!(
        none.is_empty(),
        "case {case:?}: a cluster created without encryption holds no grant, got {none:?}"
    );

    // The association is only taken once the cluster is running, which the clock owes it:
    // reached by LOOKING AGAIN rather than by waiting a span out.
    let since = ::std::time::Instant::now();
    loop {
        let read = eks(&router, "GET", &format!("/clusters/{cluster}"), None).await;
        if read.body["cluster"]["status"] == json!("ACTIVE") {
            break;
        }
        assert!(
            since.elapsed() < POLL_DEADLINE,
            "case {case:?}: the cluster never reached ACTIVE, it last read {}",
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let associated = eks(
        &router,
        "POST",
        &format!("/clusters/{cluster}/encryption-config/associate"),
        Some(&json!({
            "encryptionConfig": [{ "provider": { "keyArn": key_arn.clone() } }],
        })),
    )
    .await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: AssociateEncryptionConfig must succeed, got {} {}",
        associated.status, associated.body
    );

    let held = grants_until(
        &router,
        case,
        &key_arn,
        &eks_principal(),
        "one grant for the associated cluster",
        |found| found.len() == 1,
    )
    .await;
    assert_eq!(
        held[0]["Constraints"]["SourceArn"],
        json!(cluster_arn.clone()),
        "case {case:?}: the grant is made on behalf of this cluster, got {}",
        held[0]
    );
    assert_eq!(
        member(&held[0], "Name"),
        format!("{GRANT_NAME_PREFIX}{cluster}"),
        "case {case:?}: the grant is named for the cluster it was taken for, got {}",
        held[0]
    );
    assert_eq!(
        held[0]["Constraints"]["EncryptionContextEquals"],
        json!({ ENCRYPTION_CONTEXT_KEY: cluster_arn.clone() }),
        "case {case:?}: the grant is confined to the context the control plane's operations \
         on this cluster's secrets carry, got {}",
        held[0]
    );
    assert_eq!(
        operations_of(&held[0]),
        GRANT_OPERATIONS
            .iter()
            .map(|operation| (*operation).to_string())
            .collect::<BTreeSet<String>>(),
        "case {case:?}: the grant permits exactly the control plane's key operations, got {}",
        held[0]["Operations"]
    );

    // And the configuration the association put on the cluster reports what it encrypts,
    // whether or not the request spelled it out.
    let since = ::std::time::Instant::now();
    loop {
        let read = eks(&router, "GET", &format!("/clusters/{cluster}"), None).await;
        if read.body["cluster"]["encryptionConfig"] != Value::Null {
            assert_eq!(
                read.body["cluster"]["encryptionConfig"],
                json!([{ "resources": ["secrets"], "provider": { "keyArn": key_arn.clone() } }]),
                "case {case:?}: expected the stored configuration, got {}",
                read.body["cluster"]["encryptionConfig"]
            );
            break;
        }
        assert!(
            since.elapsed() < POLL_DEADLINE,
            "case {case:?}: the association never reached the cluster, it last read {}",
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
