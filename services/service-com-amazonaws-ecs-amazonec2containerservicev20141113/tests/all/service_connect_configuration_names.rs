// SPDX-License-Identifier: CC0-1.0

//! The NAMES a Service Connect configuration asks Amazon ECS to use, driven end to end over the
//! shared wire harness in [`crate::ecs_wire`], with the Cloud Map (service discovery) service
//! mounted beside this one on ONE engine the way the production router mounts them.
//!
//! The rules under test, both stated by the members themselves:
//!
//! 1. `ServiceConnectService$discoveryName` is "the name of the new Cloud Map service that Amazon
//!    ECS creates for this Amazon ECS service. This must be unique within the Cloud Map namespace.
//!    The name can contain up to 64 characters. The name can include lowercase letters, numbers,
//!    underscores (_), and hyphens (-). The name can't start with a hyphen." A stated name outside
//!    that shape names no Cloud Map service Amazon ECS could create, so the call that writes the
//!    configuration is refused `ClientException` and nothing is stored for it.
//! 2. `ServiceConnectService$portName` "must match the name of one of the `portMappings` from all
//!    the containers in the task definition of this Amazon ECS service" — so an entry naming a
//!    port no mapping of the revision carries addresses no port of the service at all, and is
//!    refused in the sentence this surface states that rule in.
//!
//! Both are the MEMBERS' own rules, so they hold wherever the member is submitted: the create of
//! a service and its update alike.
//!
//! The rows span what rule 1 generalises over — the LENGTH (the longest name the member admits,
//! and one character past it), the CHARACTER SET (an upper-case letter, a period, a space) and the
//! POSITION of a hyphen (first, which the rule forbids, against inside and last, which it admits)
//! — and what rule 2 does: a port nothing declares, a declared name differing by case, and each
//! name the revision does declare, across two containers. Every assertion names its case and the
//! value the emulator answered.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{awsvpc_network_configuration, cloud_map, create_cluster, list, ok, refusal, string};

/// The cluster, namespace and revision every case below runs against.
const CLUSTER: &str = "scnames";
const NAMESPACE: &str = "scnames.example.com";
const FAMILY: &str = "scnamesfamily";

/// The two NAMED port mappings the revision declares, across two containers — the names a
/// `services[]` entry's `portName` refers to, and the names a defaulted `discoveryName` takes.
const PORT_NAMES: [&str; 2] = ["catalog", "metrics"];
const PORTS: [i64; 2] = [8080, 9090];

/// The modelled error a Service Connect configuration Amazon ECS cannot serve is refused with.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The whole sentence a `discoveryName` outside the shape the member documents earns: fixed text
/// stating the rule the name has to satisfy, with NO variable part — the same sentence for every
/// way a name can be outside the shape, closing on the refusal's own wording of where a hyphen
/// may not stand (with the right single quotation mark Amazon ECS words it with).
const INVALID_DISCOVERY_NAME: &str =
    "The discovery name that you provided is invalid. This must be unique within the AWS Cloud \
     Map namespace. Up to 64 characters are allowed. The characters can include lowercase \
     letters, numbers, underscores (_), and hyphens (-). A hyphen can\u{2019}t be the first \
     character.";

/// The whole sentence a `portName` naming no declared port mapping earns, with the value the
/// request sent — the only thing about it a caller can correct.
fn unknown_port_name(port_name: &str) -> String {
    format!(
        "portName({port_name}) does not refer to any named PortMapping in the container \
         definitions."
    )
}

/// A router with Cloud Map mounted beside Amazon ECS, the namespace the configurations name, a
/// cluster, and one Fargate `awsvpc` revision declaring both named port mappings.
async fn fixture(case: &str) -> MultiServiceRouter {
    let router = crate::ecs_wire::emulator_with_cloud_map();
    cloud_map(&router, "CreateHttpNamespace", json!({ "Name": NAMESPACE }), case).await;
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
            "containerDefinitions": [
                {
                    "name": "app",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "portMappings": [
                        { "name": PORT_NAMES[0], "containerPort": PORTS[0], "protocol": "tcp" },
                    ],
                },
                {
                    "name": "sidecar",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "portMappings": [
                        { "name": PORT_NAMES[1], "containerPort": PORTS[1], "protocol": "tcp" },
                    ],
                },
            ],
        }),
        case,
    )
    .await;
    router
}

/// One `services[]` entry naming `port_name`, with `discovery_name` stated only where the row
/// asks for it.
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

/// The `CreateService` request body one row sends.
fn create_request(name: &str, entries: &[Value]) -> Value {
    json!({
        "cluster": CLUSTER,
        "serviceName": name,
        "taskDefinition": FAMILY,
        "desiredCount": 0,
        "launchType": "FARGATE",
        "networkConfiguration": awsvpc_network_configuration(),
        "serviceConnectConfiguration": {
            "enabled": true,
            "namespace": NAMESPACE,
            "services": entries,
        },
    })
}

/// Whether the account holds a service named `name` in the cluster: a refused create stores
/// nothing, which `DescribeServices` reports as the resource being MISSING.
async fn holds_service(router: &MultiServiceRouter, name: &str, case: &str) -> bool {
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    !list(&read, "services", case).is_empty()
}

#[tokio::test]
async fn a_discovery_name_outside_the_shape_the_member_documents_is_refused() {
    let case = "discovery names";
    let router = fixture(case).await;

    // The rows differ along the LENGTH, the CHARACTER SET and the POSITION of a hyphen. The
    // accepted rows are the boundary of each: the longest name the member admits, a name of every
    // admitted character class, and a hyphen anywhere but first.
    let longest = "c".repeat(64);
    let over_long = "c".repeat(65);
    let rows: [(&str, String, bool); 10] = [
        ("the longest name the member admits", longest.clone(), true),
        ("one character past that bound", over_long.clone(), false),
        ("a name starting with a hyphen", "-catalog".to_string(), false),
        ("a hyphen inside the name", "cat-alog".to_string(), true),
        ("a hyphen at the end of the name", "catalog-".to_string(), true),
        ("underscores and digits", "catalog_2026".to_string(), true),
        ("an upper-case letter", "Catalog".to_string(), false),
        ("a period", "catalog.one".to_string(), false),
        ("a space inside the name", "cat alog".to_string(), false),
        ("a name of digits alone", "20261217".to_string(), true),
    ];

    for (index, (row, discovery_name, accepted)) in rows.iter().enumerate() {
        let name = format!("scname{index}");
        let request = create_request(
            &name,
            &[entry(PORT_NAMES[0], PORTS[0], Some(discovery_name))],
        );
        if *accepted {
            let created = ok(&router, "CreateService", request, row).await;
            assert_eq!(
                string(&created["service"], "serviceName", row),
                name,
                "case {row:?}: expected the name {discovery_name:?} to be accepted, got {created}"
            );
            continue;
        }
        let (code, message) = refusal(&router, "CreateService", request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, INVALID_DISCOVERY_NAME),
            "case {row:?}: expected the name {discovery_name:?} to be refused, got {code} with \
             {message:?}"
        );
        assert!(
            !holds_service(&router, &name, row).await,
            "case {row:?}: expected the refused create to store no service"
        );
    }
}

#[tokio::test]
async fn a_port_name_no_mapping_of_the_revision_carries_is_refused() {
    let case = "port names";
    let router = fixture(case).await;

    // Every name the revision DOES declare is accepted, whichever container declares it: a
    // mapping is addressed by its name.
    for (index, port_name) in PORT_NAMES.iter().enumerate() {
        let row = format!("the declared name {port_name:?}");
        let name = format!("scport{index}");
        let created = ok(
            &router,
            "CreateService",
            create_request(&name, &[entry(port_name, PORTS[index], None)]),
            &row,
        )
        .await;
        assert_eq!(
            string(&created["service"], "serviceName", &row),
            name,
            "case {row:?}: expected the declared port name to be accepted, got {created}"
        );
    }

    // And a name no mapping carries is refused, however it misses.
    let missing = [
        ("a name nothing declares", "ingress"),
        ("a declared name in upper case", "CATALOG"),
        ("a leading fragment of a declared name", "cat"),
        ("the empty name", ""),
    ];
    for (index, (row, port_name)) in missing.iter().enumerate() {
        let name = format!("scmissing{index}");
        let (code, message) = refusal(
            &router,
            "CreateService",
            create_request(&name, &[entry(port_name, PORTS[0], None)]),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, unknown_port_name(port_name).as_str()),
            "case {row:?}: expected the create to refuse the port name, got {code} with \
             {message:?}"
        );
        assert!(
            !holds_service(&router, &name, row).await,
            "case {row:?}: expected the refused create to store no service"
        );
    }
}

#[tokio::test]
async fn the_update_holds_the_same_configuration_to_the_same_rules() {
    // The rules are the MEMBERS', so the call that CHANGES a configuration is held to them too:
    // a service that holds a serveable configuration keeps it when an update names a name Amazon
    // ECS cannot serve.
    let case = "an update naming a name Amazon ECS cannot serve";
    let router = fixture(case).await;
    let held = "scupdate";
    ok(
        &router,
        "CreateService",
        create_request(
            held,
            &[entry(PORT_NAMES[0], PORTS[0], Some("catalog-held"))],
        ),
        case,
    )
    .await;

    for (row, entries, expected) in [
        (
            "a discoveryName starting with a hyphen",
            vec![entry(PORT_NAMES[0], PORTS[0], Some("-catalog"))],
            INVALID_DISCOVERY_NAME.to_string(),
        ),
        (
            "a discoveryName one character past the bound",
            vec![entry(PORT_NAMES[0], PORTS[0], Some(&"c".repeat(65)))],
            INVALID_DISCOVERY_NAME.to_string(),
        ),
        (
            "a portName no mapping of the revision carries",
            vec![entry("ingress", PORTS[0], Some("catalog-held"))],
            unknown_port_name("ingress"),
        ),
    ] {
        let (code, message) = refusal(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": held,
                "serviceConnectConfiguration": {
                    "enabled": true,
                    "namespace": NAMESPACE,
                    "services": entries,
                },
            }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, expected.as_str()),
            "case {row:?}: expected the update to be refused, got {code} with {message:?}"
        );
    }

    // The configuration the refused updates left: the one the create wrote, read back off the
    // service's own deployment.
    let read = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [held] }),
        case,
    )
    .await;
    let services = list(&read, "services", case);
    let service = services
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {read}"));
    let deployments = list(service, "deployments", case);
    let deployment = deployments
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {service}"));
    let published: Vec<String> = list(deployment, "serviceConnectResources", case)
        .iter()
        .map(|resource| string(resource, "discoveryName", case))
        .collect();
    assert_eq!(
        published,
        vec!["catalog-held".to_string()],
        "case {case:?}: expected the refused updates to leave the configuration the create wrote"
    );
}
