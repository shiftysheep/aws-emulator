// SPDX-License-Identifier: CC0-1.0

//! The Cloud Map resources Amazon ECS PROVISIONS for Service Connect, driven end to end over
//! the shared wire harness in [`crate::ecs_wire`] with the Cloud Map (service discovery)
//! service mounted beside this one on ONE engine, the way the production router mounts them.
//!
//! The rules under test, each asserted over a table that spans its class rather than over one
//! request:
//!
//! * `ClusterServiceConnectDefaultsRequest$namespace` is "The namespace name or full Amazon
//!   Resource Name (ARN) of the Cloud Map namespace ... If you enter an existing namespace name
//!   or ARN, then that namespace will be used. Any namespace type is supported. ... If you enter
//!   a new name, a Cloud Map namespace will be created" — so a cluster's Service Connect
//!   default is RESOLVED against Cloud Map at the call, a name nothing holds provisions an HTTP
//!   namespace of that name, and the cluster reads back the namespace's own ARN whichever form
//!   the request spelled;
//! * an ARN names ONE namespace, so an ARN that resolves to no namespace of this account — one
//!   deleted in Cloud Map among them — is refused with the `NamespaceNotFoundException` both
//!   cluster writes model ("The specified namespace wasn't found") and leaves the cluster with
//!   no default pointing at nothing, while a value outside the member's own form is refused for
//!   that form before anything is resolved;
//! * `ServiceConnectService$discoveryName` is "The name of the new Cloud Map service that
//!   Amazon ECS creates for this Amazon ECS service ... If this field isn't specified,
//!   `portName` is used", and a service that states no `namespace` takes its cluster's default
//!   — so every `services[]` entry of such a service is one Cloud Map service in the CLUSTER's
//!   default namespace, which the service's stored configuration then names, and which is what
//!   makes `DeleteNamespace` refuse that namespace while the service is registered in it. (The
//!   entry shapes a service that names its namespace ITSELF is discovered under are
//!   [`crate::service_connect_cloud_map_services`]'s.)
//! * That default is RESOLVED rather than echoed: the deployment of a service whose
//!   configuration turns Service Connect on and leaves `namespace` out reads back the Cloud Map
//!   namespace ARN of the cluster's default, however the request that set that default spelled
//!   it, through both operations that write a Service Connect configuration — while a service
//!   that names a namespace of its own overrides it, and nothing is created in a namespace no
//!   service joined.
//!
//! Every namespace and service asserted on is read back through CLOUD MAP's own reads
//! (`GetNamespace`, `ListNamespaces`, `ListServices`), so a resource that is not in Cloud Map's
//! own store cannot pass. Every clock-owed move is POLLED for until it holds, never slept for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, cloud_map, cloud_map_answered, cluster_with_capacity, create_cluster, list, ok,
    poll_until, refusal, register_capacity, string, ACCOUNT, SIGNED_REGION,
};

/// The task-definition family every service below runs, the container it declares and the
/// NAMED port mapping a Service Connect entry publishes — `PortMapping$name` is "the name that
/// you use in the `serviceConnectConfiguration`".
const FAMILY: &str = "scprovisionfamily";
const CONTAINER: &str = "web";
const PORT_NAME: &str = "webport";
const CONTAINER_PORT: i64 = 8080;

/// What every Cloud Map namespace ARN of this account and Region starts with.
fn namespace_arn_prefix() -> String {
    format!("arn:aws:servicediscovery:{SIGNED_REGION}:{ACCOUNT}:namespace/")
}

/// A router with this service and Cloud Map on one engine, holding one task-definition
/// revision with a named port mapping.
async fn fixture() -> MultiServiceRouter {
    let case = "fixture";
    let router = crate::ecs_wire::emulator_with_cloud_map();
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
                "portMappings": [{
                    "name": PORT_NAME,
                    "containerPort": CONTAINER_PORT,
                    "protocol": "tcp",
                }],
            }],
        }),
        case,
    )
    .await;
    router
}

/// Create one Cloud Map HTTP namespace through CLOUD MAP's own API and answer its `(Id, Arn)`.
async fn http_namespace(router: &MultiServiceRouter, name: &str, case: &str) -> (String, String) {
    let filed = cloud_map(router, "CreateHttpNamespace", json!({ "Name": name }), case).await;
    let operation = cloud_map(
        router,
        "GetOperation",
        json!({ "OperationId": string(&filed, "OperationId", case) }),
        case,
    )
    .await;
    let id = string(&operation["Operation"]["Targets"], "NAMESPACE", case);
    let read = cloud_map(router, "GetNamespace", json!({ "Id": id.clone() }), case).await;
    (id, string(&read["Namespace"], "Arn", case))
}

/// The namespace a cluster reports as its Service Connect default, and `None` for a cluster
/// that holds none.
async fn default_namespace(router: &MultiServiceRouter, cluster: &str, case: &str) -> Option<String> {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    list(&body, "clusters", case)
        .first()
        .and_then(|cluster| cluster.pointer("/serviceConnectDefaults/namespace").cloned())
        .and_then(|namespace| namespace.as_str().map(str::to_string))
}

/// The id a Cloud Map namespace ARN carries.
fn namespace_id_of(arn: &str, case: &str) -> String {
    arn.strip_prefix(&namespace_arn_prefix())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a Cloud Map namespace ARN, got {arn:?}")
        })
        .to_string()
}

/// Set the cluster `cluster`'s Service Connect default to `namespace` through `operation`,
/// creating the cluster the way that operation needs it.
async fn set_default_namespace(
    router: &MultiServiceRouter,
    operation: &str,
    cluster: &str,
    namespace: &str,
    case: &str,
) {
    let defaults = json!({ "namespace": namespace });
    if operation == "CreateCluster" {
        ok(
            router,
            "CreateCluster",
            json!({ "clusterName": cluster, "serviceConnectDefaults": defaults }),
            case,
        )
        .await;
    } else {
        create_cluster(router, cluster, case).await;
        ok(
            router,
            "UpdateCluster",
            json!({ "cluster": cluster, "serviceConnectDefaults": defaults }),
            case,
        )
        .await;
    }
}

/// The two operations that set a cluster's Service Connect default: the rule is theirs
/// together, so every row below is asserted of both.
const CLUSTER_WRITES: [&str; 2] = ["CreateCluster", "UpdateCluster"];

#[tokio::test]
async fn a_cluster_default_namespace_is_resolved_or_provisioned_in_cloud_map() {
    let router = fixture().await;

    // The namespaces this account already holds, created through CLOUD MAP's own API: an
    // API-only one, and a private DNS one — "Any namespace type is supported".
    let (held_id, held_arn) = http_namespace(&router, "scheld-namespace", "fixture").await;
    let dns_filed = cloud_map(
        &router,
        "CreatePrivateDnsNamespace",
        json!({ "Name": "scheld.example.com", "Vpc": "vpc-0123456789abcdef0" }),
        "fixture",
    )
    .await;
    let dns_operation = cloud_map(
        &router,
        "GetOperation",
        json!({ "OperationId": string(&dns_filed, "OperationId", "fixture") }),
        "fixture",
    )
    .await;
    let dns_id = string(&dns_operation["Operation"]["Targets"], "NAMESPACE", "fixture");

    // Every row: how the request names the namespace, the namespace id it must end up naming
    // (`None` where the name is one nothing holds, so the namespace is this call's own), and
    // the `Name` and `Type` Cloud Map must report for it.
    type Row = (&'static str, String, Option<String>, &'static str, &'static str);
    let rows: Vec<Row> = vec![
        (
            "a name nothing holds, which provisions the namespace",
            "scfresh-namespace".to_string(),
            None,
            "scfresh-namespace",
            "HTTP",
        ),
        (
            "the name of a namespace this account holds",
            "scheld-namespace".to_string(),
            Some(held_id.clone()),
            "scheld-namespace",
            "HTTP",
        ),
        (
            "the ARN of that same namespace",
            held_arn.clone(),
            Some(held_id.clone()),
            "scheld-namespace",
            "HTTP",
        ),
        (
            "the name of a private DNS namespace",
            "scheld.example.com".to_string(),
            Some(dns_id.clone()),
            "scheld.example.com",
            "DNS_PRIVATE",
        ),
    ];

    for (index, (case, requested, expected_id, expected_name, expected_type)) in
        rows.iter().enumerate()
    {
        for operation in CLUSTER_WRITES {
            let case = format!("{case} through {operation}");
            let cluster = format!("scdefault-{index}-{}", operation.to_lowercase());
            set_default_namespace(&router, operation, &cluster, requested, &case).await;

            // The cluster names the namespace by ARN, never by the reference it was given.
            let reported = default_namespace(&router, &cluster, &case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected a default namespace"));
            assert!(
                reported.starts_with(&namespace_arn_prefix()),
                "case {case:?}: expected a Cloud Map namespace ARN, got {reported:?}"
            );
            let resolved = namespace_id_of(&reported, &case);
            if let Some(expected_id) = expected_id {
                assert_eq!(
                    &resolved, expected_id,
                    "case {case:?}: expected the namespace this account already holds, got \
                     {resolved:?}"
                );
            }

            // And Cloud Map holds that namespace, with the name the request named it by — a
            // namespace Amazon ECS asked Cloud Map to CREATE appears once that create has
            // settled, so the read is polled for rather than made once
            // ([`crate::service_connect_namespace_create`]).
            let read = poll_until(
                &case,
                "Cloud Map to hold the namespace the cluster names",
                || async {
                    cloud_map_answered(&router, "GetNamespace", json!({ "Id": resolved.clone() }))
                        .await
                        .1
                },
                |answered| answered.pointer("/Namespace/Id") == Some(&json!(resolved)),
            )
            .await;
            assert_eq!(
                (
                    string(&read["Namespace"], "Name", &case).as_str(),
                    string(&read["Namespace"], "Type", &case).as_str(),
                    string(&read["Namespace"], "Arn", &case).as_str(),
                ),
                (*expected_name, *expected_type, reported.as_str()),
                "case {case:?}: expected Cloud Map to hold the namespace the cluster names, got \
                 {read}"
            );
        }
    }

    // A name is provisioned ONCE: the second cluster to default to it resolves the namespace
    // the first created rather than making another of that name.
    let case = "one namespace per name";
    let listed = cloud_map(&router, "ListNamespaces", json!({}), case).await;
    let of_that_name = list(&listed, "Namespaces", case)
        .into_iter()
        .filter(|namespace| namespace["Name"] == json!("scfresh-namespace"))
        .count();
    assert_eq!(
        of_that_name, 1,
        "case {case:?}: expected exactly one namespace of the provisioned name, got {listed}"
    );
}

#[tokio::test]
async fn a_default_namespace_no_namespace_answers_to_is_refused() {
    let router = fixture().await;

    // A namespace this account held and DELETED in Cloud Map: its ARN names a namespace that
    // is not there any more. The removal is the delete operation's, so it is polled for.
    let (gone_id, gone_arn) = http_namespace(&router, "scgone-namespace", "fixture").await;
    cloud_map(
        &router,
        "DeleteNamespace",
        json!({ "Id": gone_id.clone() }),
        "fixture",
    )
    .await;
    poll_until(
        "fixture",
        "the deleted namespace to leave Cloud Map",
        || cloud_map(&router, "ListNamespaces", json!({}), "fixture"),
        |listed| {
            !listed["Namespaces"]
                .as_array()
                .is_some_and(|namespaces| {
                    namespaces
                        .iter()
                        .any(|namespace| namespace["Id"] == json!(gone_id))
                })
        },
    )
    .await;

    // Every row: the namespace the request names, and what the refusal carries — the sentence
    // itself for a value refused for its FORM, and `None` for a reference no namespace answers
    // to, whose message is the namespace lookup's own refusal relayed
    // ([`crate::service_connect_namespace_create`]). The rows span what can leave a reference
    // naming no namespace — one deleted in Cloud Map, one this account never held, one of
    // another Region, and a value outside the member's own form, which is refused for that form
    // before anything is resolved.
    let unheld = format!("{}ns-0123456789abcdef", namespace_arn_prefix());
    let elsewhere = format!("arn:aws:servicediscovery:eu-west-1:{ACCOUNT}:namespace/{gone_id}");
    let rows: Vec<(&str, String, Option<String>, &str)> = vec![
        (
            "the ARN of a namespace deleted in Cloud Map",
            gone_arn.clone(),
            None,
            "NamespaceNotFoundException",
        ),
        (
            "the ARN of a namespace this account never held",
            unheld.clone(),
            None,
            "NamespaceNotFoundException",
        ),
        (
            "the ARN of a namespace of another Region",
            elsewhere.clone(),
            None,
            "NamespaceNotFoundException",
        ),
        (
            "a value outside the form a namespace reference takes",
            "not a namespace".to_string(),
            Some("Namespace (not a namespace) must match ^[!-~&&[^<>/\"]]{1,1024}$.".to_string()),
            "InvalidParameterException",
        ),
    ];

    for (index, (case, requested, expected, expected_code)) in rows.iter().enumerate() {
        for operation in CLUSTER_WRITES {
            let case = format!("{case} through {operation}");
            let cluster = format!("screfused-{index}-{}", operation.to_lowercase());
            let mut request = json!({ "serviceConnectDefaults": { "namespace": requested } });
            if operation == "CreateCluster" {
                request["clusterName"] = json!(cluster);
            } else {
                create_cluster(&router, &cluster, &case).await;
                request["cluster"] = json!(cluster);
            }
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                code.as_str(),
                *expected_code,
                "case {case:?}: expected the namespace refusal, got {code} with {message:?}"
            );
            match expected {
                Some(expected) => assert_eq!(
                    message.as_str(),
                    expected.as_str(),
                    "case {case:?}: expected the namespace refusal, got {message:?}"
                ),
                // The lookup Amazon ECS made is what refused this reference, so what it reports
                // is that call's own refusal relayed, with that call's own request id.
                None => {
                    crate::service_connect_namespace_create::relayed_namespace_not_found_request_id(
                        &message, &case,
                    );
                }
            }
            // The refused call set no default: a cluster `CreateCluster` refused is not there
            // at all, and one `UpdateCluster` refused still holds the default it had, which is
            // none.
            if operation == "UpdateCluster" {
                let reported = default_namespace(&router, &cluster, &case).await;
                assert_eq!(
                    reported, None,
                    "case {case:?}: a refused update must set no default, got {reported:?}"
                );
            }
        }
    }
}

/// The Cloud Map service names one namespace holds, read through CLOUD MAP's own
/// `ListServices` — the read a client discovering the namespace's services makes.
async fn registered_services(
    router: &MultiServiceRouter,
    namespace_id: &str,
    case: &str,
) -> Vec<String> {
    let listed = cloud_map(
        router,
        "ListServices",
        json!({
            "Filters": [{ "Name": "NAMESPACE_ID", "Values": [namespace_id], "Condition": "EQ" }],
        }),
        case,
    )
    .await;
    let mut names: Vec<String> = list(&listed, "Services", case)
        .iter()
        .map(|service| string(service, "Name", case))
        .collect();
    names.sort();
    names
}

/// That same listing once it reports `wanted`, looked for until it does; answers the names it
/// settled as.
async fn poll_registered_services(
    router: &MultiServiceRouter,
    namespace_id: &str,
    wanted: &[&str],
    case: &str,
) -> Vec<String> {
    let expected: Vec<String> = wanted.iter().map(|name| (*name).to_string()).collect();
    poll_until(
        case,
        &format!("the namespace to hold the Cloud Map services {expected:?}"),
        || async {
            json!(registered_services(router, namespace_id, case).await)
        },
        |listed| listed == &json!(expected),
    )
    .await;
    expected
}

#[tokio::test]
async fn a_service_that_names_no_namespace_joins_its_clusters_default() {
    let router = fixture().await;

    // Every row: the service's own `serviceConnectConfiguration`, the Cloud Map services its
    // cluster's DEFAULT namespace must then hold for it, and the namespace its stored
    // configuration names. None of the rows names a namespace: what they span is what such a
    // service is discovered as in the default namespace — an entry with its own discovery name,
    // one taking the port mapping's name, two entries at once, and a CLIENT of the namespace,
    // which joins it and publishes nothing. Each row gets a cluster, and so a default
    // namespace, of its own.
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "an entry with its own discovery name",
            json!({
                "enabled": true,
                "services": [{ "portName": PORT_NAME, "discoveryName": "storefront" }],
            }),
            vec!["storefront"],
        ),
        (
            "an entry taking the port mapping's name",
            json!({ "enabled": true, "services": [{ "portName": PORT_NAME }] }),
            vec![PORT_NAME],
        ),
        (
            "two entries of one service",
            json!({
                "enabled": true,
                "services": [
                    { "portName": PORT_NAME, "discoveryName": "checkout" },
                    { "portName": PORT_NAME, "discoveryName": "inventory" },
                ],
            }),
            vec!["checkout", "inventory"],
        ),
        (
            "a client of the namespace, which publishes nothing",
            json!({ "enabled": true }),
            Vec::new(),
        ),
    ];

    for (index, (case, service_connect, expected)) in rows.iter().enumerate() {
        // The cluster defaults to a namespace Amazon ECS provisions for it, so the service
        // below has a default to join and nothing else is in that namespace.
        let cluster = format!("scdefaulted-{index}");
        cluster_with_capacity(&router, &cluster, case).await;
        ok(
            &router,
            "UpdateCluster",
            json!({
                "cluster": cluster,
                "serviceConnectDefaults": { "namespace": format!("scdefault-{index}") },
            }),
            case,
        )
        .await;
        let default_arn = default_namespace(&router, &cluster, case)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the cluster's default namespace"));
        let default_id = namespace_id_of(&default_arn, case);

        let service = format!("scservice-{index}");
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": service,
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "launchType": "EC2",
                "serviceConnectConfiguration": service_connect,
            }),
            case,
        )
        .await;
        poll_registered_services(&router, &default_id, expected, case).await;

        let described = ok(
            &router,
            "DescribeServices",
            json!({ "cluster": cluster, "services": [service.clone()] }),
            case,
        )
        .await;
        let deployments = list(&described["services"][0], "deployments", case);
        // The deployment names the namespace the service JOINED: a configuration that named
        // none takes the cluster's default, so a client reading the deployment is told which
        // namespace the service is in rather than having to resolve the cluster's default
        // itself.
        let reported_namespace = deployments
            .first()
            .and_then(|deployment| {
                deployment
                    .pointer("/serviceConnectConfiguration/namespace")
                    .and_then(Value::as_str)
            })
            .unwrap_or_default();
        assert_eq!(
            reported_namespace,
            default_arn.as_str(),
            "case {case:?}: expected the deployment to name the namespace the service joined, \
             got {described}"
        );
        // And the Cloud Map services it was discovered as are its own
        // `serviceConnectResources`, so each is an ARN Cloud Map's own reads answer for.
        let mut reported: Vec<String> = deployments
            .first()
            .map(|deployment| list(deployment, "serviceConnectResources", case))
            .unwrap_or_default()
            .iter()
            .map(|resource| string(resource, "discoveryName", case))
            .collect();
        reported.sort();
        assert_eq!(
            reported,
            expected
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the deployment to report its Cloud Map services, got \
             {described}"
        );
    }
}

#[tokio::test]
async fn a_namespace_holding_a_service_connect_service_cannot_be_deleted() {
    let router = fixture().await;
    let case = "a namespace holding a Service Connect service";

    let cluster = "scinuse";
    cluster_with_capacity(&router, cluster, case).await;
    // The namespace the service joins is CLOUD MAP's resource, created through its own API —
    // a service's own `namespace` names one, and Amazon ECS creates a namespace only for the
    // cluster DEFAULT.
    let (namespace_id, _) = http_namespace(&router, "scinuse-namespace", case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": "scinuse-service",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
            "serviceConnectConfiguration": {
                "enabled": true,
                "namespace": "scinuse-namespace",
                "services": [{ "portName": PORT_NAME, "discoveryName": "orders" }],
            },
        }),
        case,
    )
    .await;
    let registered = poll_registered_services(&router, &namespace_id, &["orders"], case).await;

    // "If the namespace still contains one or more services, the request fails": the Cloud Map
    // service the Service Connect entry is discovered as holds the namespace open.
    let (status, refused) = cloud_map_answered(
        &router,
        "DeleteNamespace",
        json!({ "Id": namespace_id.clone() }),
    )
    .await;
    assert!(
        status != 200
            && refused["__type"]
                .as_str()
                .unwrap_or_default()
                .contains("ResourceInUse"),
        "case {case:?}: expected the in-use refusal while {registered:?} is registered, got \
         {status} with {refused}"
    );

    // And once that service is gone from the namespace, the same delete is answered — so what
    // refused the first call was the registration and nothing else.
    cloud_map(
        &router,
        "DeleteService",
        json!({ "Id": cloud_map_service_id(&router, &namespace_id, "orders", case).await }),
        case,
    )
    .await;
    cloud_map(
        &router,
        "DeleteNamespace",
        json!({ "Id": namespace_id.clone() }),
        case,
    )
    .await;
}

/// How a request spells the namespace it names: the two forms every `namespace` member
/// documents ("The namespace name or full Amazon Resource Name (ARN) of the Cloud Map
/// namespace"), over a namespace Cloud Map already holds and over a name nothing holds — which
/// a cluster default provisions.
#[derive(Clone, Copy)]
enum Spelling {
    /// The ARN of a namespace Cloud Map holds.
    HeldArn,
    /// The name of that same namespace.
    HeldName,
    /// A name Cloud Map holds no namespace of.
    UnheldName,
}

/// One Cloud Map service as CLOUD MAP's own `GetService` reports it, read by the id the
/// `discoveryArn` a deployment published ends with — the read a client that holds that ARN
/// makes.
async fn cloud_map_service_of(
    router: &MultiServiceRouter,
    discovery_arn: &str,
    case: &str,
) -> Value {
    let id = discovery_arn.rsplit('/').next().unwrap_or(discovery_arn);
    let read = cloud_map(router, "GetService", json!({ "Id": id }), case).await;
    read["Service"].clone()
}

/// The PRIMARY deployment of one reported service — the deployment whose
/// `serviceConnectConfiguration` names the namespace the service joined.
fn primary_deployment(service: &Value, case: &str) -> Value {
    let deployments = list(service, "deployments", case);
    deployments
        .iter()
        .find(|deployment| deployment["status"] == json!("PRIMARY"))
        .or_else(|| deployments.first())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {service}"))
}

/// One service of `cluster` as `DescribeServices` reports it.
async fn described_service(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    case: &str,
) -> Value {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service] }),
        case,
    )
    .await;
    list(&described, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the service {service} back, got {described}")
        })
}

/// The `serviceConnectConfiguration$namespace` one deployment reports, and `None` for a
/// deployment whose configuration carries no namespace at all.
fn deployment_namespace(deployment: &Value) -> Option<String> {
    deployment
        .pointer("/serviceConnectConfiguration/namespace")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The one `serviceConnectResources` entry of a deployment that publishes exactly one, with the
/// Cloud Map service its `discoveryArn` resolves to asserted to be that discovery name in
/// `namespace_id` — the registration a client locates by the ARN the deployment published.
async fn assert_sole_resource(
    router: &MultiServiceRouter,
    deployment: &Value,
    discovery_name: &str,
    namespace_id: &str,
    case: &str,
) {
    let resources = list(deployment, "serviceConnectResources", case);
    assert_eq!(
        resources.len(),
        1,
        "case {case:?}: expected the deployment to publish one Service Connect resource, got \
         {deployment}"
    );
    let resource = &resources[0];
    assert_eq!(
        string(resource, "discoveryName", case),
        discovery_name,
        "case {case:?}: expected the port mapping's name as the discovery name, got {resource}"
    );
    let discovery_arn = string(resource, "discoveryArn", case);
    let held = cloud_map_service_of(router, &discovery_arn, case).await;
    assert_eq!(
        (
            string(&held, "Name", case).as_str(),
            string(&held, "NamespaceId", case).as_str(),
            string(&held, "Arn", case).as_str(),
        ),
        (discovery_name, namespace_id, discovery_arn.as_str()),
        "case {case:?}: expected Cloud Map to hold the published registration, got {held}"
    );
}

/// The port a published entry's one client alias is reached on.
const CLIENT_PORT: i64 = 7070;

#[tokio::test]
async fn an_omitted_namespace_reads_back_as_the_clusters_default_namespace() {
    let router = fixture().await;

    // A namespace no service below joins: whatever a row's service registers, it registers
    // nothing here.
    let (unrelated_id, _) = http_namespace(&router, "scunrelated-namespace", "fixture").await;

    /// Every row: how the request that set the CLUSTER's default spelled the namespace, and
    /// whether the service names a namespace of its OWN — "you can set the namespace of each
    /// service individually in the ServiceConnectConfiguration to override this default
    /// parameter" — instead of leaving it out.
    struct Row {
        case: &'static str,
        spelling: Spelling,
        names_its_own: bool,
    }
    let rows: [Row; 4] = [
        Row {
            case: "a default spelled as the ARN of a namespace Cloud Map holds",
            spelling: Spelling::HeldArn,
            names_its_own: false,
        },
        Row {
            case: "a default spelled as the name of a namespace Cloud Map holds",
            spelling: Spelling::HeldName,
            names_its_own: false,
        },
        Row {
            case: "a default spelled as a name nothing holds, which Amazon ECS provisions",
            spelling: Spelling::UnheldName,
            names_its_own: false,
        },
        Row {
            case: "a service that names a namespace of its own, overriding the default",
            spelling: Spelling::HeldArn,
            names_its_own: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;

        // The namespace the CLUSTER defaults to, spelled as this row spells it.
        let requested_default = match row.spelling {
            Spelling::HeldArn => {
                http_namespace(&router, &format!("scdefaultheld-{index}"), case)
                    .await
                    .1
            }
            Spelling::HeldName => {
                let name = format!("scdefaultnamed-{index}");
                http_namespace(&router, &name, case).await;
                name
            }
            Spelling::UnheldName => format!("scdefaultfresh-{index}"),
        };
        let cluster = format!("scomitted-{index}");
        ok(
            &router,
            "CreateCluster",
            json!({
                "clusterName": cluster,
                "serviceConnectDefaults": { "namespace": requested_default },
            }),
            case,
        )
        .await;
        register_capacity(&router, &cluster, case).await;
        let default_arn = default_namespace(&router, &cluster, case)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the cluster's default namespace"));
        let default_id = namespace_id_of(&default_arn, case);

        // The namespace a row that overrides the default names for itself, by its own name.
        let own_name = format!("scown-{index}");
        let own_id = if row.names_its_own {
            Some(http_namespace(&router, &own_name, case).await.0)
        } else {
            None
        };

        // The service: Service Connect on, one published entry whose discovery name is left to
        // default to the port mapping's name, and a namespace only an overriding row states.
        let mut configuration = json!({
            "enabled": true,
            "services": [{
                "portName": PORT_NAME,
                "clientAliases": [{ "port": CLIENT_PORT }],
            }],
        });
        if row.names_its_own {
            configuration["namespace"] = json!(own_name);
        }
        let service = format!("scomittedsvc-{index}");
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": service,
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "launchType": "EC2",
                "serviceConnectConfiguration": configuration,
            }),
            case,
        )
        .await;

        // Where the registration belongs, and the namespace that must hold none of it: the
        // service's own namespace where it named one, and the cluster's default otherwise.
        let (joined_id, empty_id) = match &own_id {
            Some(own_id) => (own_id.clone(), default_id.clone()),
            None => (default_id.clone(), unrelated_id.clone()),
        };
        poll_registered_services(&router, &joined_id, &[PORT_NAME], case).await;

        let described = described_service(&router, &cluster, &service, case).await;
        let deployment = primary_deployment(&described, case);
        let reported = deployment_namespace(&deployment);
        match &own_id {
            // A service that named a namespace of its own joined THAT one, however it spelled
            // it — never the cluster's default.
            Some(_) => {
                let own_arn = format!("{}{}", namespace_arn_prefix(), joined_id);
                assert!(
                    reported
                        .as_deref()
                        .is_some_and(|namespace| namespace == own_name || namespace == own_arn),
                    "case {case:?}: expected the deployment to name the namespace the service \
                     stated, got {reported:?}"
                );
            }
            // A service that named none joined the cluster's default, and the deployment names
            // that namespace by the ARN the cluster holds it as.
            None => assert_eq!(
                reported.as_deref(),
                Some(default_arn.as_str()),
                "case {case:?}: expected the deployment to name the cluster's default namespace, \
                 got {described}"
            ),
        }
        assert_sole_resource(&router, &deployment, PORT_NAME, &joined_id, case).await;

        // And nothing was created in the namespace this row's service never joined.
        let untouched = registered_services(&router, &empty_id, case).await;
        assert!(
            untouched.is_empty(),
            "case {case:?}: expected no Cloud Map service in the namespace the service did not \
             join, got {untouched:?}"
        );
    }
}

#[tokio::test]
async fn an_update_that_omits_the_namespace_joins_the_clusters_default() {
    let router = fixture().await;
    let case = "an update that turns Service Connect on without naming a namespace";

    let (held_id, held_arn) = http_namespace(&router, "scupdatedefault-namespace", case).await;
    let cluster = "scupdatedefault";
    ok(
        &router,
        "CreateCluster",
        json!({
            "clusterName": cluster,
            "serviceConnectDefaults": { "namespace": held_arn },
        }),
        case,
    )
    .await;
    register_capacity(&router, cluster, case).await;

    // A service created with Service Connect turned OFF joins no namespace: the default
    // applies to a configuration that turns it on, so nothing is filled in for this one.
    let service = "scupdatedefaultsvc";
    let created = ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": service,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
            "serviceConnectConfiguration": { "enabled": false },
        }),
        case,
    )
    .await;
    let disabled = primary_deployment(&created["service"], case);
    assert_absent(&disabled["serviceConnectConfiguration"], "namespace", case);
    let before = registered_services(&router, &held_id, case).await;
    assert!(
        before.is_empty(),
        "case {case:?}: a service with Service Connect off registers nothing, got {before:?}"
    );

    // The update turns it on and names no namespace, so the service joins the cluster's
    // default — which is what the deployment the update starts reads back.
    let updated = ok(
        &router,
        "UpdateService",
        json!({
            "cluster": cluster,
            "service": service,
            "serviceConnectConfiguration": {
                "enabled": true,
                "services": [{
                    "portName": PORT_NAME,
                    "clientAliases": [{ "port": CLIENT_PORT }],
                }],
            },
        }),
        case,
    )
    .await;
    poll_registered_services(&router, &held_id, &[PORT_NAME], case).await;

    for (source, reported) in [
        (
            "the update's own answer",
            primary_deployment(&updated["service"], case),
        ),
        (
            "DescribeServices",
            primary_deployment(&described_service(&router, cluster, service, case).await, case),
        ),
    ] {
        let case = format!("{case}, read through {source}");
        assert_eq!(
            deployment_namespace(&reported).as_deref(),
            Some(held_arn.as_str()),
            "case {case:?}: expected the deployment to name the cluster's default namespace, got \
             {reported}"
        );
        assert_sole_resource(&router, &reported, PORT_NAME, &held_id, &case).await;
    }
}

/// The `Id` of the Cloud Map service called `name` in `namespace_id`, read through that
/// service's own `ListServices`.
async fn cloud_map_service_id(
    router: &MultiServiceRouter,
    namespace_id: &str,
    name: &str,
    case: &str,
) -> String {
    let listed = cloud_map(
        router,
        "ListServices",
        json!({
            "Filters": [{ "Name": "NAMESPACE_ID", "Values": [namespace_id], "Condition": "EQ" }],
        }),
        case,
    )
    .await;
    list(&listed, "Services", case)
        .iter()
        .find(|service| service["Name"] == json!(name))
        .map(|service| string(service, "Id", case))
        .unwrap_or_else(|| panic!("case {case:?}: expected the Cloud Map service {name:?}"))
}
