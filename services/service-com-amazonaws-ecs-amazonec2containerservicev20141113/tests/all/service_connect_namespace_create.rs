// SPDX-License-Identifier: CC0-1.0

//! The Cloud Map namespace a cluster's Service Connect DEFAULT asks for when it names a name
//! nothing holds, and the refusal a reference Cloud Map answers for no namespace earns — driven
//! end to end over the shared wire harness in [`crate::ecs_wire`] with Cloud Map (service
//! discovery) mounted beside this service on ONE engine, the way the production router mounts
//! them.
//!
//! The rules under test, each asserted over a table that spans its class rather than over one
//! request:
//!
//! * `ClusterServiceConnectDefaultsRequest$namespace` says of a name nothing holds that "a Cloud
//!   Map namespace will be created" — a namespace Amazon ECS asks CLOUD MAP for, which that
//!   service creates ASYNCHRONOUSLY. So the cluster write answers with the ARN of the namespace
//!   being created, and Cloud Map answers for that namespace only once the create has settled: a
//!   client that takes the identifier out of the reference it just read back and asks Cloud Map
//!   for it straight away is told no namespace of that id exists, and the same read once the
//!   create has settled answers with the namespace, named as the request named it. The ARN the
//!   cluster holds does not move across either reading: it names the one namespace throughout.
//! * A reference that is a full ARN names ONE namespace, so an ARN Cloud Map answers for nothing
//!   is refused with the `NamespaceNotFoundException` both cluster writes model — and the message
//!   is the refusal the namespace lookup itself was given, relayed: the code that lookup answered
//!   under, then the envelope naming the called service, the status, that call's own request id
//!   and how many attempts it took. The request id belongs to the relayed call, so two refusals
//!   never report one id, and nothing of the caller's own reference is echoed.
//!
//! Every namespace asserted on is read back through CLOUD MAP's own `GetNamespace`, so a resource
//! that is not in Cloud Map's own store cannot pass, and the clock-owed create is POLLED for
//! until it holds, never slept for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cloud_map_answered, create_cluster, emulator_with_cloud_map, list, ok, poll_until, refusal,
    string, ACCOUNT, SIGNED_REGION,
};

/// What every Cloud Map namespace ARN of this account and Region starts with.
fn namespace_arn_prefix() -> String {
    format!("arn:aws:servicediscovery:{SIGNED_REGION}:{ACCOUNT}:namespace/")
}

/// The `NamespaceType` of the namespace Amazon ECS asks for: the API-only kind, which is what
/// Service Connect discovers through `DiscoverInstances`.
const PROVISIONED_NAMESPACE_TYPE: &str = "HTTP";

/// The two operations that set a cluster's Service Connect default: the rules below are theirs
/// together, so every row is asserted of both.
const CLUSTER_WRITES: [&str; 2] = ["CreateCluster", "UpdateCluster"];

/// The fixed text the refusal of a namespace lookup Cloud Map answered for nothing OPENS with:
/// the code that lookup was refused under — the whole of a sentence for an answer that carried
/// none — and the envelope's own fields up to the request id.
pub(crate) const RELAYED_NAMESPACE_NOT_FOUND_HEAD: &str =
    "Service returned error code NamespaceNotFound (Service: ServiceDiscovery, Status Code: 400, \
     Request ID: ";

/// And the text it CLOSES with: the lookup was made once, so one attempt is what the envelope
/// counts.
pub(crate) const RELAYED_NAMESPACE_NOT_FOUND_TAIL: &str = ") (SDK Attempt Count: 1)";

/// The request id `message` states, asserting every FIXED part of the relayed refusal around it.
///
/// Shared with [`crate::service_connect_cloud_map_provisioning`], which asserts the same relayed
/// refusal of the references its own table spans: there is one wording for this condition, so
/// there is one reading of it.
pub(crate) fn relayed_namespace_not_found_request_id(message: &str, case: &str) -> String {
    let id = message
        .strip_prefix(RELAYED_NAMESPACE_NOT_FOUND_HEAD)
        .and_then(|rest| rest.strip_suffix(RELAYED_NAMESPACE_NOT_FOUND_TAIL))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the relayed Service Discovery refusal \
                 {RELAYED_NAMESPACE_NOT_FOUND_HEAD}<id>{RELAYED_NAMESPACE_NOT_FOUND_TAIL}, got \
                 {message:?}"
            )
        });
    assert!(
        ::service_common::query_error_envelope::is_request_id(id),
        "case {case:?}: expected the relayed call's own request id, got {id:?}"
    );
    id.to_string()
}

/// Set the cluster `cluster`'s Service Connect default to `namespace` through `operation`,
/// creating the cluster the way that operation needs it, and answer the reference the write's OWN
/// answer reports — the value a client holds before it makes any further call.
async fn set_default_namespace(
    router: &MultiServiceRouter,
    operation: &str,
    cluster: &str,
    namespace: &str,
    case: &str,
) -> String {
    let defaults = json!({ "namespace": namespace });
    let answered = if operation == "CreateCluster" {
        ok(
            router,
            "CreateCluster",
            json!({ "clusterName": cluster, "serviceConnectDefaults": defaults }),
            case,
        )
        .await
    } else {
        create_cluster(router, cluster, case).await;
        ok(
            router,
            "UpdateCluster",
            json!({ "cluster": cluster, "serviceConnectDefaults": defaults }),
            case,
        )
        .await
    };
    answered
        .pointer("/cluster/serviceConnectDefaults/namespace")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case:?}: expected a default namespace, got {answered}"))
}

/// The namespace the cluster `cluster` reports as its Service Connect default, read back through
/// `DescribeClusters`.
async fn described_default_namespace(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Option<String> {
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

/// Cloud Map's own `GetNamespace` for one id, answered as it came back.
async fn get_namespace(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    cloud_map_answered(router, "GetNamespace", json!({ "Id": id })).await
}

#[tokio::test]
async fn a_default_naming_a_new_namespace_is_created_on_the_clock() {
    let router = emulator_with_cloud_map();

    // Every row: a name NOTHING holds, spanning the forms a namespace name takes — a short
    // label, a dotted DNS-style name, and one carrying digits and hyphens.
    let rows: [(&str, &str); 3] = [
        ("a short label", "scasync"),
        ("a dotted name", "scasync.example.internal"),
        ("a name with digits and hyphens", "sc-async-2-prod"),
    ];

    for (index, (case, name)) in rows.iter().enumerate() {
        for operation in CLUSTER_WRITES {
            let case = format!("{case} through {operation}");
            let cluster = format!("scasync-{index}-{}", operation.to_lowercase());
            // A name is created ONCE, so each row's two writes ask for a name of their own.
            let name = format!("{name}-{}", operation.to_lowercase());

            let reference = set_default_namespace(&router, operation, &cluster, &name, &case).await;
            assert!(
                reference.starts_with(&namespace_arn_prefix()),
                "case {case:?}: expected the ARN of the namespace being created, got \
                 {reference:?}"
            );
            let id = reference
                .strip_prefix(&namespace_arn_prefix())
                .unwrap_or_default()
                .to_string();

            // The create is CLOUD MAP's to carry out and it has not yet: the identifier the
            // cluster hands the client resolves to no namespace of that service.
            let (status, refused) = get_namespace(&router, &id).await;
            let refused_type = refused["__type"].as_str().unwrap_or_default();
            assert!(
                status != 200 && refused_type.contains("NamespaceNotFound"),
                "case {case:?}: expected GetNamespace to refuse the namespace being created, got \
                 {status} with {refused}"
            );
            assert!(
                refused["Message"].as_str().unwrap_or_default().is_empty()
                    && refused["message"].as_str().unwrap_or_default().is_empty(),
                "case {case:?}: expected that refusal to carry no message, got {refused}"
            );

            // And once the create has settled, that same read answers with the namespace Amazon
            // ECS asked for — named as the request named it, of the type Service Connect
            // discovers, and under the very ARN the cluster handed back.
            let settled = poll_until(
                &case,
                "the namespace create to settle in Cloud Map",
                || async { get_namespace(&router, &id).await.1 },
                |answered| answered.pointer("/Namespace/Id") == Some(&json!(id)),
            )
            .await;
            assert_eq!(
                (
                    string(&settled["Namespace"], "Name", &case).as_str(),
                    string(&settled["Namespace"], "Type", &case).as_str(),
                    string(&settled["Namespace"], "Arn", &case).as_str(),
                ),
                (name.as_str(), PROVISIONED_NAMESPACE_TYPE, reference.as_str()),
                "case {case:?}: expected Cloud Map to hold the namespace the cluster names, got \
                 {settled}"
            );

            // The cluster's own reference did not move while the create settled: one identifier
            // names the namespace before and after.
            let described = described_default_namespace(&router, &cluster, &case).await;
            assert_eq!(
                described.as_deref(),
                Some(reference.as_str()),
                "case {case:?}: expected the cluster to keep naming the one namespace, got \
                 {described:?}"
            );
        }
    }
}

#[tokio::test]
async fn one_new_name_is_created_once_however_many_clusters_default_to_it() {
    let router = emulator_with_cloud_map();
    let case = "two clusters defaulting to one new name";
    let name = "sconenamespace";

    // Both writes name the SAME name nothing holds, the second while the first one's create is
    // still in flight: the name is created once, so the second cluster joins the namespace the
    // first asked for rather than asking for another of that name.
    let first = set_default_namespace(&router, "CreateCluster", "sconename-a", name, case).await;
    let second = set_default_namespace(&router, "UpdateCluster", "sconename-b", name, case).await;
    assert_eq!(
        first, second,
        "case {case:?}: expected both clusters to name one namespace, got {first:?} and {second:?}"
    );

    let id = first
        .strip_prefix(&namespace_arn_prefix())
        .unwrap_or_default()
        .to_string();
    poll_until(
        case,
        "the namespace create to settle in Cloud Map",
        || async { get_namespace(&router, &id).await.1 },
        |answered| answered.pointer("/Namespace/Id") == Some(&json!(id)),
    )
    .await;

    let listed = cloud_map_answered(&router, "ListNamespaces", json!({})).await.1;
    let of_that_name = list(&listed, "Namespaces", case)
        .into_iter()
        .filter(|namespace| namespace["Name"] == json!(name))
        .count();
    assert_eq!(
        of_that_name, 1,
        "case {case:?}: expected exactly one namespace of that name, got {listed}"
    );
}

#[tokio::test]
async fn a_default_cloud_map_answers_for_nothing_relays_its_refusal() {
    let router = emulator_with_cloud_map();

    // Every row: a well-formed namespace ARN Cloud Map answers for no namespace — one of this
    // account and Region whose id was never minted, one of another Region, and one of another
    // account — so each of them names one particular namespace that is not there.
    let rows: [(&str, String); 3] = [
        (
            "an id this Region never minted",
            format!("{}ns-0000000000abcdef", namespace_arn_prefix()),
        ),
        (
            "a namespace of another Region",
            format!("arn:aws:servicediscovery:eu-west-1:{ACCOUNT}:namespace/ns-abcdef0123456789"),
        ),
        (
            "a namespace of another account",
            "arn:aws:servicediscovery:us-west-2:123456789012:namespace/ns-fedcba9876543210"
                .to_string(),
        ),
    ];

    let mut request_ids = Vec::new();
    for (index, (case, reference)) in rows.iter().enumerate() {
        for operation in CLUSTER_WRITES {
            let case = format!("{case} through {operation}");
            let cluster = format!("screlayed-{index}-{}", operation.to_lowercase());
            let mut request = json!({ "serviceConnectDefaults": { "namespace": reference } });
            if operation == "CreateCluster" {
                request["clusterName"] = json!(cluster);
            } else {
                create_cluster(&router, &cluster, &case).await;
                request["cluster"] = json!(cluster);
            }
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                code, "NamespaceNotFoundException",
                "case {case:?}: expected the modelled namespace refusal, got {code} with \
                 {message:?}"
            );
            // The message is the lookup's own refusal, relayed — and it echoes nothing of the
            // reference the request carried.
            assert!(
                !message.contains(reference.as_str()),
                "case {case:?}: expected no part of the request in the message, got {message:?}"
            );
            request_ids.push(relayed_namespace_not_found_request_id(&message, &case));
        }
    }

    // The request id belongs to the relayed CALL, so no two of those refusals report one id.
    let case = "the relayed request ids";
    let mut unique = request_ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        request_ids.len(),
        "case {case:?}: expected each relayed call its own request id, got {request_ids:?}"
    );
}
