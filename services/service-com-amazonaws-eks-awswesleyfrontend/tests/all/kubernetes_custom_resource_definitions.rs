// SPDX-License-Identifier: CC0-1.0

//! The `apiextensions.k8s.io/v1` CUSTOM RESOURCE DEFINITIONS a cluster serves, read
//! through the address the cluster itself publishes for its Kubernetes API server.
//!
//! The RULE under test: **every cluster's Kubernetes API server serves the
//! `apiextensions.k8s.io/v1` group and its `customresourcedefinitions` resource — in
//! discovery and on the collection — so a client resolves the type and reads an EMPTY
//! list on a cluster that holds no definition, never "no such resource type"; and the
//! controllers a managed capability runs register the definitions of their own resources
//! there, so a capability of type `ACK` whose software is running has registered one
//! definition per custom resource of every service it has ENABLED, named
//! `<plural>.<service>.services.k8s.aws`, and none of a service its
//! `configuration.ack.disabledServices` turns off. Turning a service back on registers
//! what its controller had not registered yet; turning one off stops its controller and
//! leaves the definitions it already registered installed
//! (`AckConfigResponse$disabledServices`: "existing custom resource definitions remain
//! installed, and resources of a disabled service aren't reconciled until the service is
//! re-enabled").**
//!
//! That is the path every client that enables the ACK capability walks: it polls the
//! control plane until the capability is `ACTIVE` — "the capability is running and
//! available" — and then enumerates the extension types the cluster serves. A server
//! that answers nothing there fails the client on DISCOVERY, before it has addressed any
//! object at all.
//!
//! The rows differ along what the rule generalises over: whether the cluster holds any
//! definition, which services the capability disables (none at all, an empty list, one,
//! several, a name no controller is published for), how many resources the service's
//! controller registers (one, a handful), whether the definition was registered by a
//! controller or created by the client, and the member of a manifest that makes it
//! invalid.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, so
//! nothing but what the emulator published is used to reach the cluster.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_custom_resource_definitions::{
    ack_api_group, ACK_RESOURCE_VERSION, ACK_SERVICE_RESOURCES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, dial_until, kubeconfig_of, poll_until_active, ApiAnswer, Kubeconfig};
use crate::wire::{call, emulator_with_engine, encode_label, Answer};

/// The IAM role a capability "uses to interact with Amazon Web Services services", in the
/// one account this emulator serves.
const CAPABILITY_ROLE: &str = "arn:aws:iam::000000000000:role/eksCapabilityRole";

/// The capability every case here creates, and the type whose controllers register custom
/// resources.
const CAPABILITY: &str = "ack";
const ACK: &str = "ACK";

/// The paths the group is read under.
const GROUP_PATH: &str = "/apis/apiextensions.k8s.io";
const GROUP_VERSION_PATH: &str = "/apis/apiextensions.k8s.io/v1";
const COLLECTION_PATH: &str = "/apis/apiextensions.k8s.io/v1/customresourcedefinitions";

/// How long a polled condition is given before the case fails, and how often it is looked
/// at again. Generous: the spans these cases wait out are the service's own cluster and
/// capability provisioning spans, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

async fn create_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/capabilities", encode_label(cluster)),
        &body.to_string(),
    )
    .await
}

async fn update_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(CAPABILITY)
        ),
        &body.to_string(),
    )
    .await
}

async fn describe_capability(router: &MultiServiceRouter, cluster: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(CAPABILITY)
        ),
        "",
    )
    .await
}

/// The create body of an ACK capability whose configuration names `disabled`, and none at
/// all for a row that supplies no configuration.
fn capability_body(disabled: Option<&[&str]>) -> serde_json::Value {
    let mut body = json!({
        "capabilityName": CAPABILITY,
        "type": ACK,
        "roleArn": CAPABILITY_ROLE,
        "deletePropagationPolicy": "RETAIN",
    });
    if let Some(disabled) = disabled {
        body["configuration"] = json!({ "ack": { "disabledServices": disabled } });
    }
    body
}

/// `DescribeCapability` until the capability of `cluster` reports `ACTIVE` with the
/// disabled-service list `disabled`, or the deadline passes.
///
/// The wait is for the CONDITION — looked at again until it holds — so a loaded host only
/// makes it slower rather than failing it.
async fn capability_active_with(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    disabled: Option<&[&str]>,
) {
    let expected = disabled.map(|disabled| json!(disabled));
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_capability(router, cluster).await;
        let capability = &described.body["capability"];
        let settled = capability["status"] == json!("ACTIVE")
            && expected.as_ref().is_none_or(|expected| {
                capability["configuration"]["ack"]["disabledServices"] == *expected
            });
        if settled {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the capability of {cluster:?} never settled ACTIVE with the \
             requested configuration, last answer {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The names of the definitions one read answered with.
fn definition_names(answer: &ApiAnswer) -> BTreeSet<String> {
    answer.body["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["metadata"]["name"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Every definition the controllers of the services NOT named in `disabled` register:
/// `<plural>.<service>.services.k8s.aws`, one per custom resource of each of them.
fn definitions_of_enabled_services(disabled: &[&str]) -> BTreeSet<String> {
    ACK_SERVICE_RESOURCES
        .iter()
        .filter(|(service, _)| !disabled.contains(service))
        .flat_map(|(service, resources)| {
            let group = ack_api_group(service);
            resources
                .iter()
                .map(move |(plural, _)| format!("{plural}.{group}"))
        })
        .collect()
}

/// The definition name of one resource of one ACK service.
fn definition_name(service: &str, plural: &str) -> String {
    format!("{plural}.{}", ack_api_group(service))
}

/// A cluster of this suite that has finished provisioning, with the kubeconfig members a
/// client builds its connection from.
async fn provisioned(router: &MultiServiceRouter, cluster: &str) -> Kubeconfig {
    let created = create_cluster(router, REGION, cluster).await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCluster for {cluster:?}, got {created:?}"
    );
    let described = poll_until_active(router, REGION, cluster).await;
    kubeconfig_of(cluster, &described)
}

// ---------------------------------------------------------------------------
// RULE: the resource type is part of the API server, so every cluster serves it —
// a cluster holding no definition answers the collection with an empty list.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_cluster_serves_the_custom_resource_definition_type() {
    let cluster = "k8s-crd-discovery";
    let (router, _engine) = emulator_with_engine();
    let config = provisioned(&router, cluster).await;

    // The group is in the list a client resolves a group against.
    let groups = dial(&config, "the group list", "GET", "/apis", None).await;
    let named: Vec<&str> = groups.body["groups"]
        .as_array()
        .map(|groups| {
            groups
                .iter()
                .filter_map(|group| group["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        named.contains(&"apiextensions.k8s.io"),
        "case \"the group list\": expected the apiextensions group to be discoverable, got \
         {named:?}"
    );

    let group = dial(&config, "the group document", "GET", GROUP_PATH, None).await;
    assert_eq!(
        (group.status, &group.body["kind"], &group.body["preferredVersion"]["groupVersion"]),
        (200, &json!("APIGroup"), &json!("apiextensions.k8s.io/v1")),
        "case \"the group document\": expected the APIGroup of apiextensions, got {group:?}"
    );

    // The resource list a client resolves the KIND against — a resource it does not name
    // is one the client reports the server as not having at all.
    let resources = dial(
        &config,
        "the resource list",
        "GET",
        GROUP_VERSION_PATH,
        None,
    )
    .await;
    assert_eq!(
        resources.status, 200,
        "case \"the resource list\": expected the APIResourceList, got {resources:?}"
    );
    let definition_resource = resources.body["resources"]
        .as_array()
        .and_then(|resources| {
            resources
                .iter()
                .find(|resource| resource["name"] == json!("customresourcedefinitions"))
                .cloned()
        })
        .unwrap_or(serde_json::Value::Null);
    assert_eq!(
        (
            &definition_resource["kind"],
            &definition_resource["namespaced"],
            &definition_resource["shortNames"],
        ),
        (
            &json!("CustomResourceDefinition"),
            &json!(false),
            &json!(["crd", "crds"]),
        ),
        "case \"the resource list\": expected the cluster-scoped definition resource with \
         the short names that resolve to it, got {resources:?}"
    );

    // A cluster that holds no definition answers the collection, with nothing in it.
    let listed = dial(&config, "an empty cluster", "GET", COLLECTION_PATH, None).await;
    assert_eq!(
        (listed.status, &listed.body["kind"], &listed.body["items"]),
        (200, &json!("CustomResourceDefinitionList"), &json!([])),
        "case \"an empty cluster\": expected an empty list rather than an unknown type, got \
         {listed:?}"
    );

    // One definition the cluster does not hold is NOT FOUND — which is a different answer
    // from the type not existing.
    let missing = dial(
        &config,
        "a definition the cluster does not hold",
        "GET",
        &format!("{COLLECTION_PATH}/widgets.example.com"),
        None,
    )
    .await;
    assert_eq!(
        missing.status, 404,
        "case \"a definition the cluster does not hold\": expected the not-found Status, got \
         {missing:?}"
    );

    // A method the resource does not serve is told apart from a path that is not served.
    let replaced = dial(
        &config,
        "a method the resource does not serve",
        "PUT",
        COLLECTION_PATH,
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        replaced.status, 405,
        "case \"a method the resource does not serve\": expected the method-not-allowed \
         Status, got {replaced:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: an ACK capability that is running has registered the definitions of every
// service it enables, and none of a service it disables.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_ack_capability_registers_the_definitions_of_its_enabled_services() {
    struct Case {
        name: &'static str,
        cluster: &'static str,
        /// The `disabledServices` the create supplies, and `None` for a create that
        /// supplies no `ack` configuration at all.
        disabled: Option<&'static [&'static str]>,
    }

    let cases = [
        Case {
            name: "no ack configuration at all",
            cluster: "k8s-crd-default",
            disabled: None,
        },
        Case {
            name: "an empty disabled list",
            cluster: "k8s-crd-none-disabled",
            disabled: Some(&[]),
        },
        Case {
            name: "one service disabled",
            cluster: "k8s-crd-one-disabled",
            disabled: Some(&["s3"]),
        },
        Case {
            name: "several services disabled",
            cluster: "k8s-crd-many-disabled",
            disabled: Some(&["s3", "sqs", "dynamodb"]),
        },
        Case {
            // "An unrecognized service name is accepted and stored but turns nothing off"
            // (`AckConfigRequest$disabledServices`).
            name: "a service name no controller is published for",
            cluster: "k8s-crd-unknown-disabled",
            disabled: Some(&["nosuchservice"]),
        },
    ];

    let (router, _engine) = emulator_with_engine();
    // Every cluster is created before any of them is waited on, so the provisioning spans
    // of the rows overlap rather than running one after another.
    for case in &cases {
        let created = create_cluster(&router, REGION, case.cluster).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateCluster, got {created:?}",
            case.name
        );
    }
    let mut configs = Vec::new();
    for case in &cases {
        let described = poll_until_active(&router, REGION, case.cluster).await;
        configs.push(kubeconfig_of(case.cluster, &described));
    }
    for case in &cases {
        let created =
            create_capability(&router, case.cluster, &capability_body(case.disabled)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateCapability, got {created:?}",
            case.name
        );
    }

    for (case, config) in cases.iter().zip(&configs) {
        capability_active_with(&router, case.name, case.cluster, case.disabled).await;
        let disabled = case.disabled.unwrap_or_default();
        let expected = definitions_of_enabled_services(disabled);
        let read = dial_until(
            config,
            case.name,
            "the enabled services' definitions to be registered",
            COLLECTION_PATH,
            |answer| answer.status == 200 && definition_names(answer) == expected,
        )
        .await;
        let registered = definition_names(&read);
        assert_eq!(
            registered, expected,
            "case {:?}: expected exactly the definitions of the enabled services, got \
             {registered:?}",
            case.name
        );
        // And the services the list names contribute none, by the name their controller
        // would have registered them under.
        for service in disabled {
            let of_service: Vec<&String> = registered
                .iter()
                .filter(|name| name.ends_with(&format!(".{}", ack_api_group(service))))
                .collect();
            assert!(
                of_service.is_empty()
                    || !ACK_SERVICE_RESOURCES
                        .iter()
                        .any(|(published, _)| published == service),
                "case {:?}: the disabled service {service:?} must register nothing, got \
                 {of_service:?}",
                case.name
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: re-enabling a service registers its definitions; disabling one leaves the
// definitions its controller already registered installed.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_update_registers_a_re_enabled_service_and_leaves_what_is_installed() {
    let cluster = "k8s-crd-update";
    let (router, _engine) = emulator_with_engine();
    let config = provisioned(&router, cluster).await;

    let created = create_capability(
        &router,
        cluster,
        &capability_body(Some(&["s3", "sqs"])),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCapability, got {created:?}"
    );
    capability_active_with(&router, "created disabled", cluster, Some(&["s3", "sqs"])).await;

    let bucket = definition_name("s3", "buckets");
    let queue = definition_name("sqs", "queues");
    let table = definition_name("dynamodb", "tables");

    let installed = dial_until(
        &config,
        "created with s3 and sqs disabled",
        "an enabled service's definitions to be registered",
        COLLECTION_PATH,
        |answer| answer.status == 200 && definition_names(answer).contains(&table),
    )
    .await;
    let registered = definition_names(&installed);
    for absent in [&bucket, &queue] {
        assert!(
            !registered.contains(absent),
            "case \"created with s3 and sqs disabled\": {absent:?} must not be registered by \
             a controller that is turned off, got {registered:?}"
        );
    }

    // The list REPLACES the previous one ("this list replaces the previous list instead
    // of merging with it", `UpdateAckConfig$disabledServices`): s3's controller runs
    // again, and registers what it had not registered yet.
    let updated = update_capability(
        &router,
        cluster,
        &json!({ "configuration": { "ack": { "disabledServices": ["sqs"] } } }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case \"s3 re-enabled\": expected 200 from UpdateCapability, got {updated:?}"
    );
    capability_active_with(&router, "s3 re-enabled", cluster, Some(&["sqs"])).await;
    let after = dial_until(
        &config,
        "s3 re-enabled",
        "the re-enabled service's definitions to be registered",
        COLLECTION_PATH,
        |answer| answer.status == 200 && definition_names(answer).contains(&bucket),
    )
    .await;
    let registered = definition_names(&after);
    assert!(
        registered.contains(&bucket) && !registered.contains(&queue),
        "case \"s3 re-enabled\": expected {bucket:?} registered and {queue:?} still not, got \
         {registered:?}"
    );

    // Turning it off again stops its controller and LEAVES what it registered:
    // "existing custom resource definitions remain installed, and resources of a disabled
    // service aren't reconciled until the service is re-enabled"
    // (`AckConfigResponse$disabledServices`).
    let disabled_again = update_capability(
        &router,
        cluster,
        &json!({ "configuration": { "ack": { "disabledServices": ["s3", "sqs"] } } }),
    )
    .await;
    assert_eq!(
        disabled_again.status, 200,
        "case \"s3 disabled again\": expected 200 from UpdateCapability, got \
         {disabled_again:?}"
    );
    capability_active_with(&router, "s3 disabled again", cluster, Some(&["s3", "sqs"])).await;
    let kept = dial(&config, "s3 disabled again", "GET", COLLECTION_PATH, None).await;
    let registered = definition_names(&kept);
    assert!(
        registered.contains(&bucket),
        "case \"s3 disabled again\": the definitions a controller already registered must \
         remain installed, got {registered:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: a registered definition reports the resource its controller defined.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_registered_definition_reports_the_resource_it_defines() {
    let cluster = "k8s-crd-contents";
    let (router, _engine) = emulator_with_engine();
    let config = provisioned(&router, cluster).await;
    let created = create_capability(&router, cluster, &capability_body(None)).await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCapability, got {created:?}"
    );
    capability_active_with(&router, "every service enabled", cluster, None).await;

    // The rows differ along the service, how many resources its controller registers and
    // the shape of the kind's own name — one the issue's flow names (s3's bucket) and
    // ones it does not (a Lambda function, a DynamoDB table, an IAM role).
    let cases: [(&str, &str, &str); 4] = [
        ("s3", "buckets", "Bucket"),
        ("lambda", "functions", "Function"),
        ("dynamodb", "tables", "Table"),
        ("iam", "openidconnectproviders", "OpenIDConnectProvider"),
    ];

    let first = definition_name(cases[0].0, cases[0].1);
    dial_until(
        &config,
        "every service enabled",
        "the definitions to be registered",
        COLLECTION_PATH,
        |answer| answer.status == 200 && definition_names(answer).contains(&first),
    )
    .await;

    for (service, plural, kind) in cases {
        let name = definition_name(service, plural);
        let read = dial(
            &config,
            &name,
            "GET",
            &format!("{COLLECTION_PATH}/{name}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: expected the definition to be readable, got {read:?}"
        );
        let group = ack_api_group(service);
        assert_eq!(
            (
                &read.body["spec"]["group"],
                &read.body["spec"]["names"]["plural"],
                &read.body["spec"]["names"]["kind"],
                &read.body["spec"]["names"]["singular"],
                &read.body["spec"]["names"]["listKind"],
                &read.body["spec"]["scope"],
            ),
            (
                &json!(group),
                &json!(plural),
                &json!(kind),
                &json!(kind.to_ascii_lowercase()),
                &json!(format!("{kind}List")),
                &json!("Namespaced"),
            ),
            "case {name:?}: expected the resource the controller defines, got {read:?}"
        );
        let version = &read.body["spec"]["versions"][0];
        assert_eq!(
            (&version["name"], &version["served"], &version["storage"]),
            (&json!(ACK_RESOURCE_VERSION), &json!(true), &json!(true)),
            "case {name:?}: expected the served, stored version, got {read:?}"
        );
        assert_eq!(
            (
                &read.body["status"]["storedVersions"],
                &read.body["status"]["acceptedNames"]["plural"],
            ),
            (&json!([ACK_RESOURCE_VERSION]), &json!(plural)),
            "case {name:?}: expected the accepted names and stored version, got {read:?}"
        );
        let established = read.body["status"]["conditions"]
            .as_array()
            .map(|conditions| {
                conditions.iter().any(|condition| {
                    condition["type"] == json!("Established")
                        && condition["status"] == json!("True")
                })
            })
            .unwrap_or_default();
        assert!(
            established,
            "case {name:?}: a client waits on the Established condition before it applies \
             an object of the type, got {read:?}"
        );
        assert!(
            read.body["metadata"]["uid"]
                .as_str()
                .is_some_and(|uid| !uid.is_empty()),
            "case {name:?}: expected the uid the server minted, got {read:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the resource is served, so a client creates, reads and deletes a definition
// of its own — and a manifest that defines no resource is refused.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_client_creates_and_deletes_a_definition_of_its_own() {
    let cluster = "k8s-crd-client";
    let (router, _engine) = emulator_with_engine();
    let config = provisioned(&router, cluster).await;

    let manifest = |name: &str, plural: &str, group: &str| {
        json!({
            "apiVersion": "apiextensions.k8s.io/v1",
            "kind": "CustomResourceDefinition",
            "metadata": { "name": name },
            "spec": {
                "group": group,
                "names": { "plural": plural, "kind": "Widget", "shortNames": ["wi"] },
                "scope": "Namespaced",
                "versions": [{ "name": "v1", "served": true, "storage": true }],
            },
        })
    };

    let created = dial(
        &config,
        "a definition of the client's own",
        "POST",
        COLLECTION_PATH,
        Some(&manifest("widgets.example.com", "widgets", "example.com")),
    )
    .await;
    assert_eq!(
        (created.status, &created.body["spec"]["names"]["shortNames"]),
        (201, &json!(["wi"])),
        "case \"a definition of the client's own\": expected the stored definition, got \
         {created:?}"
    );

    let read = dial(
        &config,
        "a definition of the client's own",
        "GET",
        &format!("{COLLECTION_PATH}/widgets.example.com"),
        None,
    )
    .await;
    assert_eq!(
        (read.status, &read.body["spec"]["group"]),
        (200, &json!("example.com")),
        "case \"a definition of the client's own\": expected it to be readable, got {read:?}"
    );
    let listed = dial(
        &config,
        "a definition of the client's own",
        "GET",
        COLLECTION_PATH,
        None,
    )
    .await;
    assert!(
        definition_names(&listed).contains("widgets.example.com"),
        "case \"a definition of the client's own\": expected it in the collection, got \
         {listed:?}"
    );

    // A manifest that defines no resource is refused rather than stored. The rows differ
    // along the member at fault.
    let refusals: [(&str, serde_json::Value); 4] = [
        (
            "a name that is not plural.group",
            manifest("gadgets.example.com", "widgets", "example.com"),
        ),
        (
            "no group at all",
            json!({
                "metadata": { "name": "widgets.example.com" },
                "spec": {
                    "names": { "plural": "widgets", "kind": "Widget" },
                    "scope": "Namespaced",
                    "versions": [{ "name": "v1", "served": true, "storage": true }],
                },
            }),
        ),
        (
            "a scope the API does not define",
            json!({
                "metadata": { "name": "widgets.example.com" },
                "spec": {
                    "group": "example.com",
                    "names": { "plural": "widgets", "kind": "Widget" },
                    "scope": "Regional",
                    "versions": [{ "name": "v1", "served": true, "storage": true }],
                },
            }),
        ),
        (
            "no version marked as the storage version",
            json!({
                "metadata": { "name": "widgets.example.com" },
                "spec": {
                    "group": "example.com",
                    "names": { "plural": "widgets", "kind": "Widget" },
                    "scope": "Namespaced",
                    "versions": [{ "name": "v1", "served": true, "storage": false }],
                },
            }),
        ),
    ];
    for (case, body) in refusals {
        let refused = dial(&config, case, "POST", COLLECTION_PATH, Some(&body)).await;
        assert_eq!(
            refused.status, 422,
            "case {case:?}: expected the invalid Status, got {refused:?}"
        );
    }

    let deleted = dial(
        &config,
        "a definition of the client's own",
        "DELETE",
        &format!("{COLLECTION_PATH}/widgets.example.com"),
        None,
    )
    .await;
    assert_eq!(
        (deleted.status, &deleted.body["status"]),
        (200, &json!("Success")),
        "case \"a definition of the client's own\": expected the delete Status, got \
         {deleted:?}"
    );
    let gone = dial(
        &config,
        "a definition of the client's own",
        "GET",
        &format!("{COLLECTION_PATH}/widgets.example.com"),
        None,
    )
    .await;
    assert_eq!(
        gone.status, 404,
        "case \"a definition of the client's own\": expected it to be gone, got {gone:?}"
    );
}
