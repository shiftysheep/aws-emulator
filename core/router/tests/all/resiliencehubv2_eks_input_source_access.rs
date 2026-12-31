// SPDX-License-Identifier: CC0-1.0

//! Whether a Resilience Hub v2 input source may discover from an Amazon EKS cluster is Amazon
//! EKS's answer, not Resilience Hub's.
//!
//! RULE: a service's resources are discovered under the IAM role its `permissionModel` names,
//! so `CreateInputSource` writes an `eks` source only where the component that owns the
//! cluster — Amazon EKS — reports that role as admitted to it; where EKS reports no such
//! admission, the create is refused `AccessDeniedException` (HTTP 403) naming the cluster the
//! request supplied and nothing is stored, so `ListInputSources` still reports none. Where EKS
//! reports on something other than that admission — a cluster that keeps no access entries at
//! all, because it authenticates through the `aws-auth` ConfigMap alone — nothing is refused
//! on the strength of an answer about the role nobody gave.
//!
//! Two crates have to agree for that to hold — Resilience Hub asks, Amazon EKS answers whether
//! the role is admitted to the cluster — so this suite mounts the two on one shared engine; the
//! Resilience Hub crate's own suites pin everything about an input source that needs no other
//! service.
//!
//! The rows differ along what the rule generalises over: whether Amazon EKS holds the cluster
//! at all, whether it holds an access entry for the service's invoker role or only for another
//! principal, whether the cluster keeps access entries at all, and whether the configuration
//! names a cluster in the first place.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for, and so the Region the clusters and the service
/// belong to.
const REGION: &str = "us-east-1";

/// The invoker role the services below name: discovery runs as this role, so it is the
/// principal Amazon EKS is asked about.
const INVOKER_ROLE: &str = "ResilienceHubRole";

/// Another principal of the account, for the cluster that admits somebody else.
const BYSTANDER_ROLE: &str = "SomeOtherRole";

/// The modelled Resilience Hub routes this suite drives.
const CREATE_SERVICE: &str = "/v2/create-service";
const CREATE_INPUT_SOURCE: &str = "/v2/create-input-source";
const LIST_INPUT_SOURCES: &str = "/v2/list-input-sources";

/// The Amazon EKS route a cluster is created through.
const CREATE_CLUSTER: &str = "/clusters";

/// A SigV4 `Authorization` header whose credential scope names `signing_name` in [`REGION`]:
/// what routes the request to the service that signs under that name. The signature itself is
/// never checked, since this router runs with request authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY00000000/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    )
}

/// Resilience Hub v2 beside Amazon EKS, on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_resiliencehubv2_ngrhservicecore::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(engine),
    );
    router
}

/// Drive one request at `signing_name` and answer its status, its `x-amzn-errortype` (empty on
/// a success) and its parsed body.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, String, Value) {
    let payload = body.map(|json| json.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(payload))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, error_type, parsed)
}

/// The ARN of an IAM role of this account, as IAM holds it: the principal an access entry is
/// filed under.
fn role_arn(role_name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{role_name}",
        engine::emulator_account_id()
    )
}

/// The ARN of the Amazon EKS cluster named `name` in [`REGION`].
fn cluster_arn(name: &str) -> String {
    format!(
        "arn:aws:eks:{REGION}:{}:cluster/{name}",
        engine::emulator_account_id()
    )
}

/// Create an Amazon EKS cluster named `name`, with `authentication_mode` deciding whether the
/// cluster keeps access entries at all.
async fn create_cluster(router: &MultiServiceRouter, name: &str, authentication_mode: &str) {
    let (status, _, body) = call(
        router,
        "eks",
        "POST",
        CREATE_CLUSTER,
        Some(json!({
            "name": name,
            "roleArn": role_arn("eksClusterRole"),
            "resourcesVpcConfig": {"subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"]},
            "accessConfig": {
                "authenticationMode": authentication_mode,
                // Nothing may be admitted to the cluster except what a row admits, so the
                // creator's own bootstrap entry is not written.
                "bootstrapClusterCreatorAdminPermissions": false,
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: creating the cluster {name:?} expected HTTP 200, got {status} {body:?}"
    );
}

/// Admit `principal_arn` to the cluster `name` through an access entry.
async fn admit(router: &MultiServiceRouter, name: &str, principal_arn: &str) {
    let (status, _, body) = call(
        router,
        "eks",
        "POST",
        &format!("{CREATE_CLUSTER}/{name}/access-entries"),
        Some(json!({"principalArn": principal_arn})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: admitting {principal_arn} to {name:?} expected HTTP 200, got {status} {body:?}"
    );
}

/// Create a Resilience Hub service named `name` whose discovery runs as `invoker_role_name`,
/// and answer its ARN.
async fn create_service(
    router: &MultiServiceRouter,
    name: &str,
    invoker_role_name: &str,
) -> String {
    let (status, _, body) = call(
        router,
        "resiliencehub",
        "POST",
        CREATE_SERVICE,
        Some(json!({
            "name": name,
            "regions": [REGION],
            "permissionModel": {"invokerRoleName": invoker_role_name},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: creating the service {name:?} expected HTTP 200, got {status} {body:?}"
    );
    body["service"]["serviceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no service.serviceArn in {body:?}"))
        .to_string()
}

/// The `inputSourceSummaries` `ListInputSources` reports for `service_arn`.
async fn listed_sources(router: &MultiServiceRouter, case: &str, service_arn: &str) -> Vec<Value> {
    let (status, _, body) = call(
        router,
        "resiliencehub",
        "GET",
        &format!("{LIST_INPUT_SOURCES}?serviceArn={service_arn}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing the input sources expected HTTP 200, got {status} {body:?}"
    );
    body["inputSourceSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row: the cluster the configuration names and how Amazon EKS stands towards it, and
/// whether the create is then served.
struct Row {
    case: &'static str,
    /// The cluster to create in Amazon EKS first, as `(name, authenticationMode)`, and `None`
    /// for a row whose cluster Amazon EKS is never given.
    cluster: Option<(&'static str, &'static str)>,
    /// The principal to admit to that cluster, if any.
    admitted: Option<String>,
    /// The `resourceConfiguration` the create carries.
    configuration: Value,
    /// Whether the create is served.
    served: bool,
}

/// `API_AND_CONFIG_MAP` and `API` both serve the access-entry plane; `CONFIG_MAP` keeps no
/// access entries at all, which is what a cluster created through this API defaults to
/// (`smithy_query(query="shape", shape="CreateAccessConfigRequest")`: "If you create a cluster
/// by using the EKS API ... the default is CONFIG_MAP"). The three are the whole of the
/// modelled `AuthenticationMode` enum.
const API_AND_CONFIG_MAP: &str = "API_AND_CONFIG_MAP";
const API_ONLY: &str = "API";
const CONFIG_MAP: &str = "CONFIG_MAP";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cluster that admits the invoker role",
            cluster: Some(("admits-invoker", API_AND_CONFIG_MAP)),
            admitted: Some(role_arn(INVOKER_ROLE)),
            configuration: json!({
                "eks": {
                    "clusterArn": cluster_arn("admits-invoker"),
                    "namespaces": ["default", "checkout"],
                }
            }),
            served: true,
        },
        Row {
            case: "a cluster that admits the invoker role and nothing else",
            cluster: Some(("admits-invoker-only", API_ONLY)),
            admitted: Some(role_arn(INVOKER_ROLE)),
            configuration: json!({
                "eks": {
                    "clusterArn": cluster_arn("admits-invoker-only"),
                    "namespaces": ["default"],
                }
            }),
            served: true,
        },
        Row {
            case: "a cluster Amazon EKS does not hold",
            cluster: None,
            admitted: None,
            configuration: json!({
                "eks": {
                    "clusterArn": cluster_arn("never-created"),
                    "namespaces": ["default"],
                }
            }),
            served: false,
        },
        Row {
            case: "a cluster that admits another principal only",
            cluster: Some(("admits-another", API_AND_CONFIG_MAP)),
            admitted: Some(role_arn(BYSTANDER_ROLE)),
            configuration: json!({
                "eks": {
                    "clusterArn": cluster_arn("admits-another"),
                    "namespaces": ["default"],
                }
            }),
            served: false,
        },
        Row {
            case: "a cluster that admits nobody",
            cluster: Some(("admits-nobody", API_AND_CONFIG_MAP)),
            admitted: None,
            configuration: json!({
                "eks": {
                    "clusterArn": cluster_arn("admits-nobody"),
                    "namespaces": ["default"],
                }
            }),
            served: false,
        },
        Row {
            case: "a cluster authenticating through the aws-auth ConfigMap alone",
            cluster: Some(("config-map-only", CONFIG_MAP)),
            admitted: None,
            configuration: json!({
                "eks": {
                    "clusterArn": cluster_arn("config-map-only"),
                    "namespaces": ["default"],
                }
            }),
            served: true,
        },
        Row {
            case: "a configuration naming no cluster at all",
            cluster: None,
            admitted: None,
            configuration: json!({
                "cfnStackArn": format!(
                    "arn:aws:cloudformation:{REGION}:{}:stack/checkout/0123",
                    engine::emulator_account_id()
                )
            }),
            served: true,
        },
    ]
}

#[tokio::test]
async fn an_eks_input_source_is_written_only_where_amazon_eks_admits_the_invoker_role() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        if let Some((name, authentication_mode)) = row.cluster {
            create_cluster(&router, name, authentication_mode).await;
            if let Some(principal) = &row.admitted {
                admit(&router, name, principal).await;
            }
        }
        // One service per row, so what a row's create stores is read on that row alone.
        let service_arn =
            create_service(&router, &format!("EksService{index}"), INVOKER_ROLE).await;

        let (status, error_type, body) = call(
            &router,
            "resiliencehub",
            "POST",
            CREATE_INPUT_SOURCE,
            Some(json!({
                "serviceArn": service_arn,
                "resourceConfiguration": row.configuration,
            })),
        )
        .await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} {body:?}"
            );
            let listed = listed_sources(&router, case, &service_arn).await;
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: expected the one created source to be listed, got {listed:?}"
            );
            continue;
        }

        assert_eq!(
            (status, error_type.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected a 403 AccessDeniedException, got {status} {body:?}"
        );
        let expected_cluster = row.configuration["eks"]["clusterArn"]
            .as_str()
            .expect("a refused row names a cluster");
        assert_eq!(
            body["message"].as_str(),
            Some(
                format!(
                    "The invoker role does not have access to the EKS cluster: {expected_cluster}"
                )
                .as_str()
            ),
            "case {case:?}: unexpected refusal wording {:?}",
            body["message"]
        );
        let listed = listed_sources(&router, case, &service_arn).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused create must store no input source, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn admitting_the_invoker_role_turns_the_refused_create_into_a_served_one() {
    let router = emulator();
    let case = "admitted after the refusal";
    create_cluster(&router, "admitted-later", API_AND_CONFIG_MAP).await;
    let service_arn = create_service(&router, "AdmittedLaterService", INVOKER_ROLE).await;
    let configuration = json!({
        "eks": {"clusterArn": cluster_arn("admitted-later"), "namespaces": ["default"]}
    });
    let create = json!({
        "serviceArn": service_arn,
        "resourceConfiguration": configuration,
    });

    // The verdict is taken on every call rather than cached on the service, so the same
    // request is refused before the role is admitted and served after — with no further call
    // to Resilience Hub in between.
    let (status, error_type, body) = call(
        &router,
        "resiliencehub",
        "POST",
        CREATE_INPUT_SOURCE,
        Some(create.clone()),
    )
    .await;
    assert_eq!(
        (status, error_type.as_str()),
        (403, "AccessDeniedException"),
        "case {case:?}: expected a 403 before the role is admitted, got {status} {body:?}"
    );

    admit(&router, "admitted-later", &role_arn(INVOKER_ROLE)).await;

    let (status, _, body) = call(
        &router,
        "resiliencehub",
        "POST",
        CREATE_INPUT_SOURCE,
        Some(create),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create to be served once the role is admitted, got \
         {status} {body:?}"
    );
    let listed = listed_sources(&router, case, &service_arn).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the one created source to be listed, got {listed:?}"
    );
}
