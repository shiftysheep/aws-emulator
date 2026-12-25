// SPDX-License-Identifier: CC0-1.0

//! The Cloud Map services Amazon ECS creates for a service that enables Service Connect, and
//! the `serviceConnectResources` its deployment publishes them as — driven end to end over the
//! shared wire harness in [`crate::ecs_wire`] with the Cloud Map (service discovery) service
//! mounted beside this one on ONE engine, the way the production router mounts them.
//!
//! The rule under test: `ServiceConnectService$discoveryName` is "the name of the new Cloud Map
//! service that Amazon ECS creates for this Amazon ECS service" and "if the `discoveryName`
//! isn't specified, the port mapping name from the task definition is used", while
//! `Deployment$serviceConnectResources` is "the list of Service Connect resources that are
//! associated with this deployment. Each list entry maps a discovery name to a Cloud Map
//! service name" with `discoveryArn` "the Amazon Resource Name (ARN) for the service in Cloud
//! Map that matches the discovery name for this Service Connect resource". So enabling Service
//! Connect CREATES one Cloud Map service per `services[]` entry, in the namespace the
//! configuration names, under the entry's discovery name — and the deployment publishes each as
//! a (discovery name, that service's ARN) pair.
//!
//! The rows differ along how many entries the configuration carries, along whether each entry
//! states a `discoveryName` or leaves it to default to its `portName`, and along how the
//! configuration names its namespace (by name and by ARN, the two forms the member documents).
//! A service that enables Service Connect without publishing an entry is a CLIENT of the
//! namespace and is its own row, since it must create nothing.
//!
//! Every resource is read back through CLOUD MAP's own reads — `GetService` for the ARN each
//! entry publishes and `ListServices` filtered to the namespace — so a discovery name that is
//! not a Cloud Map service of that namespace cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cloud_map, create_cluster, list, ok, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every service below runs in.
const CLUSTER: &str = "serviceconnectresources";

/// The Fargate `awsvpc` family every service runs, and the two NAMED port mappings its one
/// container publishes — the names a `services[]` entry's `portName` refers to.
const FAMILY: &str = "serviceconnectfamily";
const CONTAINER: &str = "app";
const FIRST_PORT_NAME: &str = "orders";
const FIRST_PORT: i64 = 8080;
const SECOND_PORT_NAME: &str = "metrics";
const SECOND_PORT: i64 = 9090;

/// The `discoveryName` an entry states when it overrides the port mapping name.
const OVERRIDE_NAME: &str = "orders-override";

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
        .unwrap_or_else(|| panic!("case {case:?}: expected Cloud Map to hold the namespace {name}"));
    (string(&held, "Id", case), string(&held, "Arn", case))
}

/// Create one ECS service with `entries` as its Service Connect `services[]` list, in the
/// namespace `namespace` names, and report the `serviceConnectResources` its deployment
/// publishes.
async fn create_service_with_service_connect(
    router: &MultiServiceRouter,
    name: &str,
    namespace: &str,
    entries: &[Value],
    case: &str,
) -> Vec<Value> {
    let created = ok(
        router,
        "CreateService",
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
        }),
        case,
    )
    .await;
    primary_resources(&created["service"], case)
}

/// The `serviceConnectResources` of the PRIMARY deployment of one reported service.
fn primary_resources(service: &Value, case: &str) -> Vec<Value> {
    let deployments = list(service, "deployments", case);
    let primary = deployments
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {service}"));
    list(primary, "serviceConnectResources", case)
}

/// The `serviceConnectResources` `DescribeServices` reports on the service's current
/// deployment — the read a client that wants the discovery names makes.
async fn described_resources(router: &MultiServiceRouter, name: &str, case: &str) -> Vec<Value> {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    let services = list(&described, "services", case);
    let service = services
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {described}"));
    primary_resources(service, case)
}

/// The `(discoveryName, discoveryArn)` pairs of a `serviceConnectResources` list, sorted by
/// discovery name so a row asserts on the SET it published.
fn pairs(resources: &[Value], case: &str) -> Vec<(String, String)> {
    let mut published: Vec<(String, String)> = resources
        .iter()
        .map(|resource| {
            (
                string(resource, "discoveryName", case),
                string(resource, "discoveryArn", case),
            )
        })
        .collect();
    published.sort();
    published
}

/// Assert `arn` is a Cloud Map SERVICE ARN of the caller's Region and account, carrying a
/// generated `srv-` identifier — the form `ServiceConnectServiceResource$discoveryArn`
/// publishes.
fn assert_service_arn(arn: &str, case: &str) {
    let prefix = format!("arn:aws:servicediscovery:{SIGNED_REGION}:{ACCOUNT}:service/srv-");
    assert!(
        arn.starts_with(&prefix),
        "case {case:?}: expected a discoveryArn starting {prefix:?}, got {arn:?}"
    );
    let id = &arn[prefix.len()..];
    assert!(
        !id.is_empty()
            && id
                .chars()
                .all(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit()),
        "case {case:?}: expected the srv- identifier to be lowercase alphanumeric, got {arn:?}"
    );
}

/// Read one Cloud Map service back by the id its ARN ends with, through Cloud Map's own
/// `GetService`.
async fn get_service(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let id = arn.rsplit('/').next().unwrap_or(arn);
    let read = cloud_map(router, "GetService", json!({ "Id": id }), case).await;
    read["Service"].clone()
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

#[tokio::test]
async fn enabling_service_connect_creates_one_cloud_map_service_per_published_entry() {
    // The rows differ along how many entries the configuration publishes, whether each names
    // a `discoveryName` or defaults it to its `portName`, and how the namespace is referred to.
    let rows: [(&str, bool, Vec<Value>, Vec<&str>); 5] = [
        (
            "one entry defaults its discovery name to the port mapping name",
            false,
            vec![json!({
                "portName": FIRST_PORT_NAME,
                "clientAliases": [{ "port": FIRST_PORT }],
            })],
            vec![FIRST_PORT_NAME],
        ),
        (
            "one entry names a discoveryName of its own",
            false,
            vec![json!({
                "portName": FIRST_PORT_NAME,
                "discoveryName": OVERRIDE_NAME,
                "clientAliases": [{ "port": FIRST_PORT }],
            })],
            vec![OVERRIDE_NAME],
        ),
        (
            "two entries, one defaulted and one overridden, namespace named by ARN",
            true,
            vec![
                json!({
                    "portName": FIRST_PORT_NAME,
                    "clientAliases": [{ "port": FIRST_PORT }],
                }),
                json!({
                    "portName": SECOND_PORT_NAME,
                    "discoveryName": OVERRIDE_NAME,
                    "clientAliases": [{ "port": SECOND_PORT }],
                }),
            ],
            vec![FIRST_PORT_NAME, OVERRIDE_NAME],
        ),
        (
            "two entries, both defaulted to their port mapping names",
            false,
            vec![
                json!({
                    "portName": FIRST_PORT_NAME,
                    "clientAliases": [{ "port": FIRST_PORT }],
                }),
                json!({
                    "portName": SECOND_PORT_NAME,
                    "clientAliases": [{ "port": SECOND_PORT }],
                }),
            ],
            vec![FIRST_PORT_NAME, SECOND_PORT_NAME],
        ),
        (
            "a client of the namespace publishes nothing",
            false,
            Vec::new(),
            Vec::new(),
        ),
    ];

    for (index, (case, by_arn, entries, expected_names)) in rows.iter().enumerate() {
        let router = fixture(case).await;
        let namespace_name = format!("scresources{index}.example.com");
        let (namespace_id, namespace_arn) = http_namespace(&router, &namespace_name, case).await;
        let reference = if *by_arn {
            namespace_arn.clone()
        } else {
            namespace_name.clone()
        };
        let service_name = format!("scsvc{index}");
        let created =
            create_service_with_service_connect(&router, &service_name, &reference, entries, case)
                .await;
        let described = described_resources(&router, &service_name, case).await;
        assert_eq!(
            pairs(&created, case),
            pairs(&described, case),
            "case {case:?}: the create and the describe must report the same Service Connect \
             resources"
        );

        let published = pairs(&described, case);
        let mut expected: Vec<String> = expected_names.iter().map(|name| name.to_string()).collect();
        expected.sort();
        let names: Vec<String> = published
            .iter()
            .map(|(discovery_name, _)| discovery_name.clone())
            .collect();
        assert_eq!(
            names, expected,
            "case {case:?}: expected the deployment to publish {expected:?}, got {published:?}"
        );

        // Each published ARN is a Cloud Map service of that namespace, under that discovery
        // name — read back through Cloud Map's own `GetService`.
        for (discovery_name, discovery_arn) in &published {
            assert_service_arn(discovery_arn, case);
            let held = get_service(&router, discovery_arn, case).await;
            assert_eq!(
                string(&held, "Name", case),
                *discovery_name,
                "case {case:?}: the Cloud Map service is named after the discovery name, got \
                 {held}"
            );
            assert_eq!(
                string(&held, "NamespaceId", case),
                namespace_id,
                "case {case:?}: the Cloud Map service belongs to the configured namespace, got \
                 {held}"
            );
            assert_eq!(
                string(&held, "Arn", case),
                *discovery_arn,
                "case {case:?}: Cloud Map reports the ARN the deployment published, got {held}"
            );
        }

        // And the namespace holds exactly those services: nothing else was created in it.
        assert_eq!(
            services_in_namespace(&router, &namespace_id, case).await,
            expected,
            "case {case:?}: the namespace must hold exactly the services the entries asked for"
        );
    }
}

#[tokio::test]
async fn a_service_that_is_no_longer_active_keeps_what_its_deployment_published() {
    // The settle another service's create runs walks the ACTIVE services, so what it derives
    // must never withdraw the resources of a service it does not speak for.
    let case = "a deleted service beside a new one";
    let router = fixture(case).await;
    let namespace_name = "sckeeps.example.com";
    let (_, _) = http_namespace(&router, namespace_name, case).await;
    let held = create_service_with_service_connect(
        &router,
        "sckeepssvc",
        namespace_name,
        &[json!({
            "portName": FIRST_PORT_NAME,
            "clientAliases": [{ "port": FIRST_PORT }],
        })],
        case,
    )
    .await;
    let published = pairs(&held, case);
    assert_eq!(
        published.len(),
        1,
        "case {case:?}: expected the service to publish its one entry, got {published:?}"
    );

    ok(
        &router,
        "DeleteService",
        json!({ "cluster": CLUSTER, "service": "sckeepssvc", "force": true }),
        case,
    )
    .await;

    // Another service's create runs the same settle.
    create_service_with_service_connect(
        &router,
        "scothersvc",
        namespace_name,
        &[json!({
            "portName": SECOND_PORT_NAME,
            "clientAliases": [{ "port": SECOND_PORT }],
        })],
        case,
    )
    .await;

    let after = pairs(&described_resources(&router, "sckeepssvc", case).await, case);
    assert_eq!(
        after, published,
        "case {case:?}: the deleted service must still report what its deployment published, \
         got {after:?}"
    );
}

#[tokio::test]
async fn updating_the_service_connect_configuration_moves_what_the_deployment_publishes() {
    let case = "update";
    let router = fixture(case).await;
    let namespace_name = "scupdate.example.com";
    let (namespace_id, _) = http_namespace(&router, namespace_name, case).await;
    let service_name = "scupdatesvc";
    create_service_with_service_connect(
        &router,
        service_name,
        namespace_name,
        &[json!({
            "portName": FIRST_PORT_NAME,
            "clientAliases": [{ "port": FIRST_PORT }],
        })],
        case,
    )
    .await;

    // The steps walk the configuration: a second entry is added, then the whole thing is
    // disabled. Each step states what the deployment publishes afterwards.
    let steps: [(&str, Value, Vec<&str>); 3] = [
        (
            "a second entry is added",
            json!({
                "enabled": true,
                "namespace": namespace_name,
                "services": [
                    { "portName": FIRST_PORT_NAME, "clientAliases": [{ "port": FIRST_PORT }] },
                    {
                        "portName": SECOND_PORT_NAME,
                        "discoveryName": OVERRIDE_NAME,
                        "clientAliases": [{ "port": SECOND_PORT }],
                    },
                ],
            }),
            vec![FIRST_PORT_NAME, OVERRIDE_NAME],
        ),
        (
            "an entry is taken off again",
            json!({
                "enabled": true,
                "namespace": namespace_name,
                "services": [
                    { "portName": SECOND_PORT_NAME, "discoveryName": OVERRIDE_NAME,
                      "clientAliases": [{ "port": SECOND_PORT }] },
                ],
            }),
            vec![OVERRIDE_NAME],
        ),
        (
            "Service Connect is disabled",
            json!({ "enabled": false }),
            Vec::new(),
        ),
    ];

    for (step, configuration, expected_names) in steps {
        let updated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": service_name,
                "serviceConnectConfiguration": configuration,
            }),
            step,
        )
        .await;
        let mut expected: Vec<String> = expected_names.iter().map(|name| name.to_string()).collect();
        expected.sort();
        for reported in [
            primary_resources(&updated["service"], step),
            described_resources(&router, service_name, step).await,
        ] {
            let published = pairs(&reported, step);
            let names: Vec<String> = published
                .iter()
                .map(|(discovery_name, _)| discovery_name.clone())
                .collect();
            assert_eq!(
                names, expected,
                "case {step:?}: expected the deployment to publish {expected:?}, got {published:?}"
            );
        }
    }

    // A Cloud Map service Amazon ECS created for an entry is not unmade by a configuration
    // that stops publishing it: both discovery names are still services of the namespace.
    let mut ever_published = vec![FIRST_PORT_NAME.to_string(), OVERRIDE_NAME.to_string()];
    ever_published.sort();
    assert_eq!(
        services_in_namespace(&router, &namespace_id, case).await,
        ever_published,
        "case {case:?}: the namespace holds the Cloud Map service of every entry that was \
         published"
    );
}
