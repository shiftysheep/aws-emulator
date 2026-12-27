// SPDX-License-Identifier: CC0-1.0

//! A Service Connect `discoveryName` has to be FREE in the Cloud Map namespace the
//! configuration names — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`], with the Cloud Map (service discovery) service mounted beside this one
//! on ONE engine, the way the production router mounts them.
//!
//! The rule under test: `ServiceConnectService$discoveryName` is "the name of the new Cloud Map
//! service that Amazon ECS creates for this Amazon ECS service. This must be unique within the
//! Cloud Map namespace" — so a configuration asking to publish a name that namespace already
//! holds a Cloud Map service under names a service Amazon ECS cannot create, and the call that
//! writes that configuration is refused with `ClientException` before anything is stored for
//! it.
//!
//! The rows differ along how the colliding name is STATED (an entry's own `discoveryName`, and
//! one defaulted from its `portName`), along how each configuration spells its namespace (by
//! name and by ARN, the two forms the member documents), along WHOSE Cloud Map service holds
//! the name (another ECS service's, and one a client created through Cloud Map's own API), and
//! along the cases where the name is free — a name no service of that namespace holds, and the
//! SAME name in another namespace, since the uniqueness is within one namespace and not across
//! the account.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cloud_map, create_cluster, list, ok, refusal, string,
};

/// The cluster every service below runs in.
const CLUSTER: &str = "scdiscoveryunique";

/// The Fargate `awsvpc` family every service runs, and the two NAMED port mappings its one
/// container publishes — the names a `services[]` entry's `portName` refers to.
const FAMILY: &str = "scdiscoveryfamily";
const CONTAINER: &str = "app";
const FIRST_PORT_NAME: &str = "catalog";
const FIRST_PORT: i64 = 8080;
const SECOND_PORT_NAME: &str = "metrics";
const SECOND_PORT: i64 = 9090;

/// The discovery name the rows collide on, and one nothing holds.
const TAKEN_NAME: &str = "catalog-x";
const FREE_NAME: &str = "catalog-y";

/// The fixed text of the refusal, which the namespace's ARN follows.
const TAKEN_PREFIX: &str = "SC service is already used by ";

/// A router with Cloud Map mounted beside Amazon ECS, a cluster and one Fargate `awsvpc`
/// revision declaring both named port mappings.
async fn fixture(case: &str) -> MultiServiceRouter {
    let router = crate::ecs_wire::emulator_with_cloud_map();
    create_cluster(&router, CLUSTER, case).await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/nginx/nginx:latest",
                "portMappings": [
                    { "name": FIRST_PORT_NAME, "containerPort": FIRST_PORT, "protocol": "tcp" },
                    { "name": SECOND_PORT_NAME, "containerPort": SECOND_PORT, "protocol": "tcp" },
                ],
            }],
        }),
        case,
    )
    .await;
    router
}

/// An HTTP namespace created through CLOUD MAP's own API, and its `(Id, Arn)`.
async fn http_namespace(router: &MultiServiceRouter, name: &str, case: &str) -> (String, String) {
    cloud_map(router, "CreateHttpNamespace", json!({ "Name": name }), case).await;
    let listed = cloud_map(router, "ListNamespaces", json!({}), case).await;
    let held = list(&listed, "Namespaces", case)
        .into_iter()
        .find(|namespace| namespace["Name"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected Cloud Map to hold the namespace {name}")
        });
    (string(&held, "Id", case), string(&held, "Arn", case))
}

/// The `CreateService` request body one row sends.
fn create_request(name: &str, namespace: &str, entries: &[Value]) -> Value {
    json!({
        "cluster": CLUSTER,
        "serviceName": name,
        "taskDefinition": FAMILY,
        "desiredCount": 0,
        "launchType": "FARGATE",
        "networkConfiguration": awsvpc_network_configuration(),
        "serviceConnectConfiguration": {
            "enabled": true,
            "namespace": namespace,
            "services": entries,
        },
    })
}

/// One `services[]` entry naming `port_name`, with `discovery_name` stated only where the row
/// asks for it (an entry stating none defaults it to the port mapping name).
fn entry(port_name: &str, port: i64, discovery_name: Option<&str>) -> Value {
    let mut entry = json!({
        "portName": port_name,
        "clientAliases": [{ "port": port }],
    });
    if let Some(discovery_name) = discovery_name {
        entry["discoveryName"] = json!(discovery_name);
    }
    entry
}

/// The names of every Cloud Map service of `namespace_id`, through `ListServices` filtered to
/// it — "one namespace ID or ARN" is what a `NAMESPACE_ID` filter takes.
async fn services_in_namespace(
    router: &MultiServiceRouter,
    namespace_id: &str,
    case: &str,
) -> Vec<String> {
    let listed = cloud_map(
        router,
        "ListServices",
        json!({
            "Filters": [{
                "Name": "NAMESPACE_ID",
                "Values": [namespace_id],
                "Condition": "EQ",
            }],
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

/// What `DescribeServices` says about one service name: the services it reports and the
/// failure reasons it reports beside them.
async fn described(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
) -> (Vec<String>, Vec<String>) {
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    let services = list(&read, "services", case)
        .iter()
        .map(|service| string(service, "serviceName", case))
        .collect();
    let failures = list(&read, "failures", case)
        .iter()
        .map(|failure| string(failure, "reason", case))
        .collect();
    (services, failures)
}

#[tokio::test]
async fn a_discovery_name_taken_in_the_namespace_is_refused_and_a_free_one_is_created() {
    // Each row: the entry the FIRST service publishes, the entry the SECOND one asks for,
    // whether the second names the SAME namespace, whether it spells that namespace as an ARN,
    // and whether the second create must be refused.
    let rows: [(&str, Value, Value, bool, bool, bool); 6] = [
        (
            "the same stated discoveryName in the same namespace",
            entry(FIRST_PORT_NAME, FIRST_PORT, Some(TAKEN_NAME)),
            entry(SECOND_PORT_NAME, SECOND_PORT, Some(TAKEN_NAME)),
            true,
            false,
            true,
        ),
        (
            "the second entry defaults the taken name from its portName",
            entry(FIRST_PORT_NAME, FIRST_PORT, Some(SECOND_PORT_NAME)),
            entry(SECOND_PORT_NAME, SECOND_PORT, None),
            true,
            false,
            true,
        ),
        (
            "the first entry defaulted the name the second states",
            entry(FIRST_PORT_NAME, FIRST_PORT, None),
            entry(SECOND_PORT_NAME, SECOND_PORT, Some(FIRST_PORT_NAME)),
            true,
            false,
            true,
        ),
        (
            "the second names the same namespace by its ARN",
            entry(FIRST_PORT_NAME, FIRST_PORT, Some(TAKEN_NAME)),
            entry(SECOND_PORT_NAME, SECOND_PORT, Some(TAKEN_NAME)),
            true,
            true,
            true,
        ),
        (
            "a discovery name nothing in the namespace holds",
            entry(FIRST_PORT_NAME, FIRST_PORT, Some(TAKEN_NAME)),
            entry(SECOND_PORT_NAME, SECOND_PORT, Some(FREE_NAME)),
            true,
            false,
            false,
        ),
        (
            "the same discovery name in another namespace",
            entry(FIRST_PORT_NAME, FIRST_PORT, Some(TAKEN_NAME)),
            entry(SECOND_PORT_NAME, SECOND_PORT, Some(TAKEN_NAME)),
            false,
            false,
            false,
        ),
    ];

    for (index, (case, first, second, same_namespace, by_arn, refused)) in rows.iter().enumerate() {
        let router = fixture(case).await;
        let first_namespace = format!("scunique{index}.example.com");
        let (first_id, first_arn) = http_namespace(&router, &first_namespace, case).await;
        let (second_namespace, second_id) = if *same_namespace {
            (first_namespace.clone(), first_id.clone())
        } else {
            let other = format!("scuniqueother{index}.example.com");
            let (other_id, _) = http_namespace(&router, &other, case).await;
            (other, other_id)
        };
        let second_reference = if *by_arn {
            first_arn.clone()
        } else {
            second_namespace.clone()
        };

        let held_name = string(
            &ok(
                &router,
                "CreateService",
                create_request(
                    &format!("scuniquefirst{index}"),
                    &first_namespace,
                    std::slice::from_ref(first),
                ),
                case,
            )
            .await["service"],
            "serviceName",
            case,
        );
        assert_eq!(
            held_name,
            format!("scuniquefirst{index}"),
            "case {case:?}: expected the first service to be created"
        );
        let held_in_first = services_in_namespace(&router, &first_id, case).await;

        let second_name = format!("scuniquesecond{index}");
        let request = create_request(&second_name, &second_reference, std::slice::from_ref(second));
        if *refused {
            let (code, message) = refusal(&router, "CreateService", request, case).await;
            assert_eq!(
                code, "ClientException",
                "case {case:?}: expected a ClientException, got {code} with {message:?}"
            );
            assert_eq!(
                message,
                format!("{TAKEN_PREFIX}{first_arn}"),
                "case {case:?}: expected the refusal to name the namespace, got {message:?}"
            );
            // Nothing was created for the refused request: the service is MISSING, and the
            // namespace still holds exactly the Cloud Map services it held before.
            let (services, failures) = described(&router, &second_name, case).await;
            assert!(
                services.is_empty() && failures == vec!["MISSING".to_string()],
                "case {case:?}: expected the refused service to be absent, got services \
                 {services:?} and failures {failures:?}"
            );
            assert_eq!(
                services_in_namespace(&router, &first_id, case).await,
                held_in_first,
                "case {case:?}: a refused create registers no Cloud Map service"
            );
        } else {
            let created = ok(&router, "CreateService", request, case).await;
            assert_eq!(
                string(&created["service"], "serviceName", case),
                second_name,
                "case {case:?}: expected the second service to be created, got {created}"
            );
            // The name it asked for is a Cloud Map service of the namespace it named.
            let asked = second["discoveryName"]
                .as_str()
                .unwrap_or_else(|| second["portName"].as_str().unwrap_or_default())
                .to_string();
            let held = services_in_namespace(&router, &second_id, case).await;
            assert!(
                held.contains(&asked),
                "case {case:?}: expected {asked:?} among the namespace's services, got {held:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_cloud_map_service_a_client_created_holds_the_discovery_name_too() {
    // The namespace's membership is what decides, whoever wrote it: a Cloud Map service a
    // client created through Cloud Map's own API holds the name against Amazon ECS as surely
    // as one Amazon ECS created for another service.
    let case = "a client's own Cloud Map service holds the name";
    let router = fixture(case).await;
    let namespace_name = "scuniqueclient.example.com";
    let (namespace_id, namespace_arn) = http_namespace(&router, namespace_name, case).await;
    cloud_map(
        &router,
        "CreateService",
        json!({ "Name": TAKEN_NAME, "NamespaceId": namespace_id }),
        case,
    )
    .await;

    let (code, message) = refusal(
        &router,
        "CreateService",
        create_request(
            "scuniqueclientsvc",
            namespace_name,
            &[entry(FIRST_PORT_NAME, FIRST_PORT, Some(TAKEN_NAME))],
        ),
        case,
    )
    .await;
    assert_eq!(
        code, "ClientException",
        "case {case:?}: expected a ClientException, got {code} with {message:?}"
    );
    assert_eq!(
        message,
        format!("{TAKEN_PREFIX}{namespace_arn}"),
        "case {case:?}: expected the refusal to name the namespace, got {message:?}"
    );
    let (services, failures) = described(&router, "scuniqueclientsvc", case).await;
    assert!(
        services.is_empty() && failures == vec!["MISSING".to_string()],
        "case {case:?}: expected the refused service to be absent, got services {services:?} \
         and failures {failures:?}"
    );
}

#[tokio::test]
async fn an_update_may_restate_its_own_discovery_name_but_not_take_another_services() {
    // The same rule holds for the call that CHANGES a configuration: a service may publish the
    // name it already publishes again, and may not take one another service of the namespace
    // holds.
    let case = "update";
    let router = fixture(case).await;
    let namespace_name = "scuniqueupdate.example.com";
    let (_, namespace_arn) = http_namespace(&router, namespace_name, case).await;
    ok(
        &router,
        "CreateService",
        create_request(
            "scuniqueheld",
            namespace_name,
            &[entry(FIRST_PORT_NAME, FIRST_PORT, Some(TAKEN_NAME))],
        ),
        case,
    )
    .await;
    ok(
        &router,
        "CreateService",
        create_request(
            "scuniquemover",
            namespace_name,
            &[entry(SECOND_PORT_NAME, SECOND_PORT, Some(FREE_NAME))],
        ),
        case,
    )
    .await;

    // Restating its own configuration is no collision with itself.
    let restated = ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": "scuniquemover",
            "serviceConnectConfiguration": {
                "enabled": true,
                "namespace": namespace_name,
                "services": [entry(SECOND_PORT_NAME, SECOND_PORT, Some(FREE_NAME))],
            },
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&restated["service"], "serviceName", case),
        "scuniquemover",
        "case {case:?}: a service may publish the discovery name it already publishes"
    );

    // Taking the name the other service holds is refused, and the configuration is unchanged.
    let (code, message) = refusal(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": "scuniquemover",
            "serviceConnectConfiguration": {
                "enabled": true,
                "namespace": namespace_name,
                "services": [entry(SECOND_PORT_NAME, SECOND_PORT, Some(TAKEN_NAME))],
            },
        }),
        case,
    )
    .await;
    assert_eq!(
        code, "ClientException",
        "case {case:?}: expected a ClientException, got {code} with {message:?}"
    );
    assert_eq!(
        message,
        format!("{TAKEN_PREFIX}{namespace_arn}"),
        "case {case:?}: expected the refusal to name the namespace, got {message:?}"
    );
    let read = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": ["scuniquemover"] }),
        case,
    )
    .await;
    let services = list(&read, "services", case);
    let service = services
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {read}"));
    let published = list(
        list(service, "deployments", case)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {service}")),
        "serviceConnectResources",
        case,
    );
    let names: Vec<String> = published
        .iter()
        .map(|resource| string(resource, "discoveryName", case))
        .collect();
    assert_eq!(
        names,
        vec![FREE_NAME.to_string()],
        "case {case:?}: a refused update leaves the configuration publishing what it published"
    );
}
