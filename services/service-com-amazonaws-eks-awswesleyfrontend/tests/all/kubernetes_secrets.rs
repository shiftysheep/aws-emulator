// SPDX-License-Identifier: CC0-1.0

//! The core/v1 SECRETS a cluster's Kubernetes API server holds: the collection write,
//! what a read of one reports, and who may read it.
//!
//! RULE under test: **`POST /api/v1/namespaces/<ns>/secrets` is a supported core/v1
//! collection write — it answers `201 Created` with the Secret that was stored for a
//! principal RBAC admits, and `403 Forbidden` for one it does not; `405
//! MethodNotAllowed` is the answer only for a verb the resource genuinely does not
//! serve. The stored object is what every later read reports: `data` in the base64 the
//! member is declared in, the `type` the manifest named or `Opaque` when it named none,
//! and `stringData` merged into `data` by the write that carried it and never reported
//! back ("provided as a write-only input field for convenience. All keys and values are
//! merged into the data field on write, overwriting any existing values").**
//!
//! Secrets are the objects the most important access-policy distinction is about — the
//! Kubernetes `view` role "does not allow viewing secrets" while `admin` carries them,
//! and Amazon EKS publishes `AmazonEKSAdminViewPolicy` as the read-only mirror of
//! `admin` — so the second suite reads ONE stored Secret as a principal holding each of
//! those two policies and nothing else.
//!
//! The rows differ along what the rule generalises over: which member carries the values
//! (`data`, `stringData`, both, and neither), whether the manifest names a `type`, how
//! many keys it holds, and the namespace it is created in (one Kubernetes creates with
//! the cluster, and one the client created).
//!
//! The harnesses are the crate's own: the wire client in `tests/all/wire.rs`, and the
//! kubeconfig-built Kubernetes client in `tests/all/kubernetes_api.rs`.

use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_secrets::DEFAULT_SECRET_TYPE;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    access_policy_arn, ACCESS_SCOPE_TYPE_CLUSTER, CLUSTER_ADMIN_ACCESS_POLICY_NAME,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, ApiAnswer, Kubeconfig};
use crate::wire::{call, emulator, encode_label, Answer};

/// The namespace Kubernetes creates with every cluster, which most rows are created in.
const DEFAULT_NAMESPACE: &str = "default";

/// A namespace the client creates itself, so a row is created in one the cluster did not
/// start with.
const CLIENT_NAMESPACE: &str = "secret-holder";

/// One row of the write table: the manifest a client submits, and what the stored object
/// must report for it.
struct Write {
    case: &'static str,
    namespace: &'static str,
    name: &'static str,
    manifest: fn() -> serde_json::Value,
    /// The `data` the stored object reports, base64 as the member is declared.
    expected_data: fn() -> serde_json::Value,
    /// The `type` it reports.
    expected_type: &'static str,
}

/// `value` in the base64 the `data` member of a Secret carries it in.
fn encoded(value: &str) -> String {
    ::aws_smithy_types::base64::encode(value.as_bytes())
}

fn writes() -> Vec<Write> {
    vec![
        Write {
            case: "data given in base64, with no type of its own",
            namespace: DEFAULT_NAMESPACE,
            name: "secret-data",
            manifest: || {
                serde_json::json!({
                    "metadata": { "name": "secret-data" },
                    "data": { "password": encoded("hunter2") },
                })
            },
            expected_data: || serde_json::json!({ "password": encoded("hunter2") }),
            expected_type: DEFAULT_SECRET_TYPE,
        },
        Write {
            case: "stringData alone, which the write encodes into data",
            namespace: DEFAULT_NAMESPACE,
            name: "secret-string-data",
            manifest: || {
                serde_json::json!({
                    "metadata": { "name": "secret-string-data" },
                    "stringData": { "token": "s3cr3t", "user": "admin" },
                })
            },
            expected_data: || {
                serde_json::json!({
                    "token": encoded("s3cr3t"),
                    "user": encoded("admin"),
                })
            },
            expected_type: DEFAULT_SECRET_TYPE,
        },
        Write {
            case: "both members, where stringData overwrites the key they share",
            namespace: DEFAULT_NAMESPACE,
            name: "secret-both",
            manifest: || {
                serde_json::json!({
                    "metadata": { "name": "secret-both" },
                    "data": {
                        "shared": encoded("from-data"),
                        "only-data": encoded("kept"),
                    },
                    "stringData": { "shared": "from-string-data" },
                })
            },
            expected_data: || {
                serde_json::json!({
                    "shared": encoded("from-string-data"),
                    "only-data": encoded("kept"),
                })
            },
            expected_type: DEFAULT_SECRET_TYPE,
        },
        Write {
            case: "a type of its own, in a namespace the client created",
            namespace: CLIENT_NAMESPACE,
            name: "secret-typed",
            manifest: || {
                serde_json::json!({
                    "metadata": { "name": "secret-typed" },
                    "type": "kubernetes.io/basic-auth",
                    "stringData": { "username": "app", "password": "pw" },
                })
            },
            expected_data: || {
                serde_json::json!({
                    "username": encoded("app"),
                    "password": encoded("pw"),
                })
            },
            expected_type: "kubernetes.io/basic-auth",
        },
        Write {
            case: "a manifest carrying no values at all",
            namespace: DEFAULT_NAMESPACE,
            name: "secret-empty",
            manifest: || serde_json::json!({ "metadata": { "name": "secret-empty" } }),
            // An empty `data` is left out rather than reported as an empty object, as
            // the API server reports a Secret carrying none.
            expected_data: || serde_json::Value::Null,
            expected_type: DEFAULT_SECRET_TYPE,
        },
    ]
}

/// The emulator, a cluster whose Kubernetes API this suite dials, and the kubeconfig a
/// client builds from it. `bootstrap_creator_admin` decides whether the dialling
/// principal starts out as the cluster's administrator.
async fn provisioned_cluster(
    router: &MultiServiceRouter,
    name: &str,
    bootstrap_creator_admin: bool,
) -> Kubeconfig {
    let body = serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
        "accessConfig": {
            "authenticationMode": "API",
            "bootstrapClusterCreatorAdminPermissions": bootstrap_creator_admin,
        },
    });
    let created: Answer = call(router, REGION, "POST", "/clusters", &body.to_string()).await;
    assert_eq!(
        created.status, 200,
        "setup {name}: expected 200 from CreateCluster, got {created:?}"
    );
    let described = poll_until_active(router, REGION, name).await;
    kubeconfig_of(name, &described)
}

/// Hold one answer to the object it must be: the kind, the name, the namespace, the
/// `data` and the `type` — and never a `stringData`, which no read reports.
fn assert_secret(case: &str, answer: &ApiAnswer, row: &Write) {
    assert_eq!(
        answer.body["kind"],
        serde_json::json!("Secret"),
        "case {case:?}: expected a Secret, got {answer:?}"
    );
    assert_eq!(
        answer.body["metadata"]["name"],
        serde_json::json!(row.name),
        "case {case:?}: expected the name it was stored under, got {answer:?}"
    );
    assert_eq!(
        answer.body["metadata"]["namespace"],
        serde_json::json!(row.namespace),
        "case {case:?}: expected the namespace it was created in, got {answer:?}"
    );
    let expected_data = (row.expected_data)();
    assert_eq!(
        answer.body.get("data").cloned().unwrap_or_default(),
        expected_data,
        "case {case:?}: expected data {expected_data:?}, got {:?}",
        answer.body.get("data")
    );
    assert_eq!(
        answer.body["type"],
        serde_json::json!(row.expected_type),
        "case {case:?}: expected type {:?}, got {:?}",
        row.expected_type,
        answer.body["type"]
    );
    assert!(
        answer.body.get("stringData").is_none(),
        "case {case:?}: stringData is write-only and is never reported, got {answer:?}"
    );
}

/// RULE: the secrets collection serves the create, and what it stored is what every
/// read reports.
#[tokio::test]
async fn the_secrets_collection_stores_what_a_create_submits() {
    let router = emulator();
    let config = provisioned_cluster(&router, "secrets-write", true).await;

    // The namespace one row is created in, which the cluster did not start with.
    let namespace = dial(
        &config,
        "the namespace a row is created in",
        "POST",
        "/api/v1/namespaces",
        Some(&serde_json::json!({ "metadata": { "name": CLIENT_NAMESPACE } })),
    )
    .await;
    assert_eq!(
        namespace.status, 201,
        "setup: the namespace must be created, got {namespace:?}"
    );

    for row in writes() {
        let case = row.case;
        let collection = format!("/api/v1/namespaces/{}/secrets", row.namespace);
        let created = dial(&config, case, "POST", &collection, Some(&(row.manifest)())).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: a create answers 201 with the stored Secret, got {created:?}"
        );
        assert_secret(case, &created, &row);

        // Read back through the GET of the object itself: the create's answer has to be
        // the object that was STORED.
        let object = format!("{collection}/{}", row.name);
        let read = dial(&config, case, "GET", &object, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored Secret must be readable again, got {read:?}"
        );
        assert_secret(case, &read, &row);
        assert_eq!(
            read.body["metadata"]["uid"], created.body["metadata"]["uid"],
            "case {case:?}: a read reports the object the create minted, got {read:?}"
        );

        // And in the collection listing of its namespace.
        let listed = dial(&config, case, "GET", &collection, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the collection must be listable, got {listed:?}"
        );
        assert_eq!(
            listed.body["kind"],
            serde_json::json!("SecretList"),
            "case {case:?}: expected a SecretList, got {listed:?}"
        );
        assert!(
            listed.body["items"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .any(|item| item["metadata"]["name"] == serde_json::json!(row.name)),
            "case {case:?}: the listing must carry the stored Secret, got {listed:?}"
        );

        // A second create of the same name collides rather than overwriting.
        let again = dial(&config, case, "POST", &collection, Some(&(row.manifest)())).await;
        assert_eq!(
            again.status, 409,
            "case {case:?}: a second create of one name collides, got {again:?}"
        );

        // A delete gives the object up, after which the read reports it absent.
        let deleted = dial(&config, case, "DELETE", &object, None).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: the delete must be served, got {deleted:?}"
        );
        let gone = dial(&config, case, "GET", &object, None).await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: the deleted Secret must be absent, got {gone:?}"
        );
    }
}

/// RULE: what a principal may do to a Secret follows the access policy its access entry
/// associates — the read-only mirror of `admin` may read one, and the `view` policy,
/// which "does not allow viewing secrets", may not.
#[tokio::test]
async fn reading_a_secret_follows_the_policy_the_principal_holds() {
    let router = emulator();
    let principal_arn = ::service_common::caller_principal::ambient_user_arn();

    // (case, the cluster, the policy the principal is left holding, whether it may read)
    type Graded = (&'static str, &'static str, &'static str, bool);
    let rows: [Graded; 2] = [
        (
            "the read-only mirror of admin",
            "secrets-admin-view",
            "AmazonEKSAdminViewPolicy",
            true,
        ),
        (
            "the read-only policy that does not carry secrets",
            "secrets-view",
            "AmazonEKSViewPolicy",
            false,
        ),
    ];

    for (case, cluster, policy, reads) in rows {
        // The cluster's creator starts as its administrator, which is what stores the
        // Secret the row then reads.
        let config = provisioned_cluster(&router, cluster, true).await;
        let path = format!("/api/v1/namespaces/{DEFAULT_NAMESPACE}/secrets/graded");
        let created = dial(
            &config,
            case,
            "POST",
            &format!("/api/v1/namespaces/{DEFAULT_NAMESPACE}/secrets"),
            Some(&serde_json::json!({
                "metadata": { "name": "graded" },
                "stringData": { "token": "graded-value" },
            })),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the administrator must be able to store the Secret, got {created:?}"
        );

        // Then the creator's own administrative grant is revoked and the row's policy
        // put in its place, so the identity dialling below holds that policy ALONE.
        let revoked = call(
            &router,
            REGION,
            "DELETE",
            &format!(
                "/clusters/{}/access-entries/{}/access-policies/{}",
                encode_label(cluster),
                encode_label(&principal_arn),
                encode_label(&access_policy_arn(CLUSTER_ADMIN_ACCESS_POLICY_NAME))
            ),
            "",
        )
        .await;
        assert_eq!(
            revoked.status, 200,
            "case {case:?}: the creator's cluster-admin association must be revoked, got \
             {revoked:?}"
        );
        let associated = call(
            &router,
            REGION,
            "POST",
            &format!(
                "/clusters/{}/access-entries/{}/access-policies",
                encode_label(cluster),
                encode_label(&principal_arn)
            ),
            &serde_json::json!({
                "policyArn": access_policy_arn(policy),
                "accessScope": { "type": ACCESS_SCOPE_TYPE_CLUSTER },
            })
            .to_string(),
        )
        .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: the row's policy must be associated, got {associated:?}"
        );

        let read = dial(&config, case, "GET", &path, None).await;
        let expected = if reads { 200 } else { 403 };
        assert_eq!(
            read.status, expected,
            "case {case:?}: expected HTTP {expected} reading the Secret, got {read:?}"
        );
        if reads {
            assert_eq!(
                read.body["data"]["token"],
                serde_json::json!(encoded("graded-value")),
                "case {case:?}: an admitted read reports the stored value, got {read:?}"
            );
        } else {
            assert_eq!(
                read.body["reason"],
                serde_json::json!("Forbidden"),
                "case {case:?}: a refused read is Forbidden, got {read:?}"
            );
        }

        // The CONTROL, on the same identity: both policies carry the ConfigMaps of a
        // namespace, so a refused Secret read is about the resource rather than about
        // the identity having no permissions at all.
        let configmaps = dial(
            &config,
            case,
            "GET",
            &format!("/api/v1/namespaces/{DEFAULT_NAMESPACE}/configmaps"),
            None,
        )
        .await;
        assert_eq!(
            configmaps.status, 200,
            "case {case:?}: both policies admit a read of the namespace's ConfigMaps, got \
             {configmaps:?}"
        );
    }
}
