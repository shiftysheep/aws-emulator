// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what a managed capability REPORTS about itself, driven
//! over the wire through the same `MultiServiceRouter` the production binary
//! mounts:
//!
//! * `Capability$version`, "the version of the capability software that is
//!   currently running" — absent while the capability is still being created,
//!   and the version Amazon EKS publishes for the capability's TYPE
//!   (`crate::state::capability_software_version`) from the instant that
//!   software is running, on every read of it and on the delete that echoes it;
//! * `Capability$configuration`, "the configuration settings for the capability.
//!   The structure varies depending on the capability type" — the structure is
//!   reported even when the type takes no configuration and the request carried
//!   none, with the per-type members of it unset;
//! * the ARN Amazon EKS publishes for a capability, which names the cluster, the
//!   capability's type and its name and ends in an identifier minted for that
//!   creation;
//! * which cluster states take a capability: the capability's own infrastructure
//!   runs OUTSIDE the cluster, so a cluster that is taking a change of its own is
//!   running throughout and takes one, while a control plane that is not serving
//!   does not;
//! * the per-cluster CEILING "you can only create one Capability of each type on
//!   a given Amazon EKS cluster", which is a service limit on the cluster rather
//!   than a conflict with the capability holding the slot.
//!
//! Every suite asserts its rule over a TABLE whose rows differ along what the
//! rule generalises over — the capability type, which optional members the
//! request carries, which operation reads the capability back, and which state
//! the cluster is in — and every assertion names its case and prints the actual
//! value.
//!
//! The wire harness (`Answer`, `emulator`, `call`, `encode_label`,
//! `read_until`, `hold_cluster_update`, `is_uuid_shaped`) is the shared one in
//! `tests/all/wire.rs`.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_eks_awswesleyfrontend::ops::types::CAPABILITY_TYPE_VALUES;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    capability_software_version, CAPABILITY_SOFTWARE_VERSIONS, CLUSTER_ACTIVATION_DELAY,
    OWED_MOVE_SETTLEMENT_WINDOW,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, emulator, emulator_with_engine, encode_label, error_code, hold_cluster_creating,
    hold_cluster_update, is_uuid_shaped, read_until, Answer,
};

const REGION: &str = "us-west-2";

/// The IAM role a capability "uses to interact with Amazon Web Services
/// services", in the one account this emulator serves.
const CAPABILITY_ROLE: &str = "arn:aws:iam::000000000000:role/eksCapabilityRole";

/// A little longer than a span the clock owes, so a call after it is certainly
/// past the due instant.
fn past(delay: Duration) -> Duration {
    delay + Duration::from_millis(250)
}

async fn create_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    let body = serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
    });
    call(router, REGION, "POST", "/clusters", &body.to_string()).await
}

/// Create `name` and wait out the one clock-owed `CREATING` -> `ACTIVE` move.
async fn active_cluster(router: &MultiServiceRouter, name: &str) {
    let created = create_cluster(router, name).await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCluster for {name:?}, got {created:?}"
    );
    tokio::time::sleep(past(CLUSTER_ACTIVATION_DELAY)).await;
}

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

async fn describe_capability(router: &MultiServiceRouter, cluster: &str, name: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(name)
        ),
        "",
    )
    .await
}

async fn list_capabilities(router: &MultiServiceRouter, cluster: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}/capabilities", encode_label(cluster)),
        "",
    )
    .await
}

async fn delete_capability(router: &MultiServiceRouter, cluster: &str, name: &str) -> Answer {
    call(
        router,
        REGION,
        "DELETE",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(name)
        ),
        "",
    )
    .await
}

async fn update_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(name)
        ),
        &body.to_string(),
    )
    .await
}

/// The smallest `CreateCapability` body: the four required members.
fn minimal_request(name: &str, capability_type: &str) -> serde_json::Value {
    serde_json::json!({
        "capabilityName": name,
        "type": capability_type,
        "roleArn": CAPABILITY_ROLE,
        "deletePropagationPolicy": "RETAIN",
    })
}

// ---------------------------------------------------------------------------
// RULE: `version` is "the version of the capability software that is currently
// running" — absent while the capability is still being created, and from the
// instant its software runs the version Amazon EKS publishes for the
// capability's type, reported identically by every read of it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_capability_reports_its_published_version_once_its_software_runs() {
    let router = emulator();
    // The rows are every member of the modelled value set, read through
    // `CAPABILITY_TYPE_VALUES` so the table cannot drift from the model
    // (`smithy_query query="shape" shape="CapabilityType"` is `ACK | ARGOCD |
    // KRO`). Each gets its own cluster, because a cluster holds at most one
    // capability per type.
    assert_eq!(
        CAPABILITY_SOFTWARE_VERSIONS.len(),
        CAPABILITY_TYPE_VALUES.len(),
        "every modelled capability type must have a published version, got {CAPABILITY_SOFTWARE_VERSIONS:?}"
    );

    for capability_type in CAPABILITY_TYPE_VALUES {
        let cluster = format!("version-{}", capability_type.to_ascii_lowercase());
        active_cluster(&router, &cluster).await;
        let name = "cap";

        let created = create_capability(&router, &cluster, &minimal_request(name, capability_type))
            .await;
        assert_eq!(
            created.status, 200,
            "case {capability_type:?}: expected 200 from CreateCapability, got {created:?}"
        );
        assert_eq!(
            created.body["capability"]["status"],
            serde_json::json!("CREATING"),
            "case {capability_type:?}: the accepting call reports CREATING, got {created:?}"
        );
        assert!(
            created.body["capability"]["version"].is_null(),
            "case {capability_type:?}: nothing is running yet, so no version is \
             reported, got {:?}",
            created.body["capability"]["version"]
        );

        // Once the clock owes the capability its `ACTIVE`, the software IS running
        // and the version is the one published for the type.
        let expected = capability_software_version(capability_type);
        let described = read_until(
            capability_type,
            "the capability to reach ACTIVE",
            || describe_capability(&router, &cluster, name),
            |answer| answer.body["capability"]["status"] == serde_json::json!("ACTIVE"),
        )
        .await;
        assert_eq!(
            described.body["capability"]["version"],
            serde_json::json!(expected),
            "case {capability_type:?}: expected version {expected:?}, got {:?}",
            described.body["capability"]["version"]
        );

        // The summary a listing carries reports the same value.
        let listed = list_capabilities(&router, &cluster).await;
        assert_eq!(
            listed.body["capabilities"][0]["version"],
            serde_json::json!(expected),
            "case {capability_type:?}: ListCapabilities must report the same version, \
             got {listed:?}"
        );

        // And so does the delete that echoes the record it removed: the software
        // that was running is what the caller tore down.
        let deleted = delete_capability(&router, &cluster, name).await;
        assert_eq!(
            deleted.status, 200,
            "case {capability_type:?}: expected 200 from DeleteCapability, got {deleted:?}"
        );
        assert_eq!(
            deleted.body["capability"]["version"],
            serde_json::json!(expected),
            "case {capability_type:?}: the delete echo must carry the version, got {:?}",
            deleted.body["capability"]["version"]
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: `configuration` is the capability's configuration STRUCTURE, whose
// members vary by capability type — so it is reported by every answer that
// carries a capability, with the members the capability has no value for unset.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_capability_always_reports_its_configuration_structure() {
    let router = emulator();
    // The rows differ along the capability type and along whether the request
    // carried a configuration at all: `KRO` takes none, `ACK` materialises its one
    // documented default, and `ARGOCD` carries what the request supplied.
    /// One row: the case name, its cluster, the capability type, the
    /// `configuration` the request carries (if any), and the members of the
    /// reported structure that must be set.
    type Case = (
        &'static str,
        &'static str,
        &'static str,
        Option<serde_json::Value>,
        Vec<&'static str>,
    );
    let cases: Vec<Case> = vec![
        ("a KRO capability, no configuration", "cfg-kro", "KRO", None, vec![]),
        (
            "an ACK capability, no configuration",
            "cfg-ack",
            "ACK",
            None,
            vec!["ack"],
        ),
        (
            "an ACK capability with its configuration supplied",
            "cfg-ack-given",
            "ACK",
            Some(serde_json::json!({ "ack": { "enableCrossNamespace": true } })),
            vec!["ack"],
        ),
        (
            "an ARGOCD capability with its configuration supplied",
            "cfg-argocd",
            "ARGOCD",
            Some(serde_json::json!({
                "argoCd": { "awsIdc": { "idcInstanceArn": "arn:aws:sso:::instance/ssoins-1" } },
            })),
            vec!["argoCd"],
        ),
    ];

    for (case, cluster, capability_type, configuration, present) in &cases {
        active_cluster(&router, cluster).await;
        let mut request = minimal_request("cap", capability_type);
        if let Some(configuration) = configuration {
            request["configuration"] = configuration.clone();
        }
        let created = create_capability(&router, cluster, &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCapability, got {created:?}"
        );

        // Every answer that carries the capability carries the structure: the
        // create, the read back, and the delete echo.
        let described = describe_capability(&router, cluster, "cap").await;
        let deleted = delete_capability(&router, cluster, "cap").await;
        for (operation, answer) in [
            ("CreateCapability", &created),
            ("DescribeCapability", &described),
            ("DeleteCapability", &deleted),
        ] {
            let reported = &answer.body["capability"]["configuration"];
            assert!(
                reported.is_object(),
                "case {case:?}: {operation} must report the configuration structure, \
                 got {reported:?}"
            );
            // The members the capability HAS a value for, and only those: a member
            // of another type is not invented.
            for member in ["argoCd", "ack"] {
                let expected_present = present.contains(&member);
                assert_eq!(
                    reported.get(member).is_some_and(|value| !value.is_null()),
                    expected_present,
                    "case {case:?}: {operation} must report configuration.{member} \
                     {}, got {reported:?}",
                    if expected_present { "set" } else { "unset" }
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: the ARN Amazon EKS publishes for a capability names the cluster, the
// capability's TYPE lowercased and its name, and ends in an identifier minted
// for that creation — so two capabilities created under the same name at
// different times carry different ARNs.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_capability_arn_names_its_cluster_its_type_and_its_minted_identifier() {
    let router = emulator();
    // The rows differ along the type (the segment it fills) and along the name's
    // shape, including a mixed-case and an underscored one — the ARN carries the
    // name exactly as it was given.
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        ("a KRO capability", "arn-kro", "KRO", "cap"),
        ("an ACK capability under a mixed-case name", "arn-ack", "ACK", "Ack_Cap-1"),
        ("an ARGOCD capability", "arn-argocd", "ARGOCD", "argo-cd-9"),
    ];

    for (case, cluster, capability_type, name) in &cases {
        active_cluster(&router, cluster).await;
        let created = create_capability(&router, cluster, &minimal_request(name, capability_type))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCapability, got {created:?}"
        );
        let arn = created.body["capability"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let prefix = format!(
            "arn:aws:eks:{REGION}:000000000000:capability/{cluster}/{}/{name}/",
            capability_type.to_ascii_lowercase()
        );
        assert!(
            arn.starts_with(&prefix),
            "case {case:?}: expected an arn under {prefix:?}, got {arn:?}"
        );
        let minted = arn.rsplit('/').next().unwrap_or_default().to_owned();
        assert!(
            is_uuid_shaped(&minted),
            "case {case:?}: the arn must end in a minted 8-4-4-4-12 identifier, got {minted:?}"
        );

        // The reads report the stored ARN rather than rebuilding one.
        let described = describe_capability(&router, cluster, name).await;
        assert_eq!(
            described.body["capability"]["arn"],
            serde_json::json!(arn),
            "case {case:?}: DescribeCapability must report the stored arn, got {described:?}"
        );
        assert_eq!(
            list_capabilities(&router, cluster).await.body["capabilities"][0]["arn"],
            serde_json::json!(arn),
            "case {case:?}: ListCapabilities must report the stored arn"
        );

        // A capability created again under the same name is a different resource,
        // so it carries a different identifier.
        let deleted = delete_capability(&router, cluster, name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: setup DeleteCapability, got {deleted:?}"
        );
        let recreated = create_capability(&router, cluster, &minimal_request(name, capability_type))
            .await;
        assert_eq!(
            recreated.status, 200,
            "case {case:?}: expected 200 from the second CreateCapability, got {recreated:?}"
        );
        assert_ne!(
            recreated.body["capability"]["arn"],
            serde_json::json!(arn),
            "case {case:?}: a capability created again carries its own identifier, got {:?}",
            recreated.body["capability"]["arn"]
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: a capability's infrastructure runs OUTSIDE the cluster, so a cluster
// that is taking a change of its own is serving throughout and takes a
// capability create and a capability update; a cluster whose control plane is
// not serving takes neither.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_cluster_taking_a_change_of_its_own_still_takes_a_capability() {
    let (router, engine) = emulator_with_engine();
    let cluster = "updating-cluster";
    active_cluster(&router, cluster).await;

    // Put the cluster under an update of its own and HOLD that update past the
    // window every owed move falls due inside, so the cluster is observed
    // `UPDATING` however fast the test runs.
    let started = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{cluster}/update-config"),
        &serde_json::json!({
            "logging": { "clusterLogging": [{ "types": ["api"], "enabled": true }] },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "setup: expected 200 from UpdateClusterConfig, got {started:?}"
    );
    let update_id = started.body["update"]["id"]
        .as_str()
        .expect("setup: the update must carry an id")
        .to_owned();
    hold_cluster_update(
        &engine,
        REGION,
        cluster,
        &update_id,
        SystemTime::now() + 2 * OWED_MOVE_SETTLEMENT_WINDOW,
    );
    let described_cluster = call(
        &router,
        REGION,
        "GET",
        &format!("/clusters/{cluster}"),
        "",
    )
    .await;
    assert_eq!(
        described_cluster.body["cluster"]["status"],
        serde_json::json!("UPDATING"),
        "setup: the cluster must be UPDATING, got {described_cluster:?}"
    );

    // The rows are the capability types: whichever one is asked for, the create is
    // accepted while the cluster's own change runs.
    for capability_type in CAPABILITY_TYPE_VALUES {
        let name = capability_type.to_ascii_lowercase();
        let created = create_capability(&router, cluster, &minimal_request(&name, capability_type))
            .await;
        assert_eq!(
            created.status, 200,
            "case {capability_type:?}: a cluster taking its own change still takes a \
             capability, got {created:?}"
        );
        let described = describe_capability(&router, cluster, &name).await;
        assert_eq!(
            described.status, 200,
            "case {capability_type:?}: the created capability must read back, got {described:?}"
        );
    }

    // And a capability of that cluster takes a change of its own, once it has
    // settled: the cluster's in-flight update does not gate it either.
    let settled = read_until(
        "kro",
        "the capability to reach ACTIVE",
        || describe_capability(&router, cluster, "kro"),
        |answer| answer.body["capability"]["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
    assert_eq!(
        settled.body["capability"]["status"],
        serde_json::json!("ACTIVE"),
        "setup: the capability must settle before it is updated, got {settled:?}"
    );
    let updated = update_capability(
        &router,
        cluster,
        "kro",
        &serde_json::json!({ "roleArn": "arn:aws:iam::000000000000:role/otherCapabilityRole" }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "a capability of a cluster taking its own change still takes an update, got {updated:?}"
    );
    assert_eq!(
        updated.body["update"]["type"],
        serde_json::json!("CapabilityUpdate"),
        "expected update type CapabilityUpdate, got {updated:?}"
    );
}

/// The other side of the same rule: a control plane that is NOT serving — one
/// still being provisioned, one being deleted — takes no capability, which is
/// what `InvalidRequestException` ("the request is invalid given the state of the
/// cluster") reports.
#[tokio::test]
async fn a_cluster_whose_control_plane_is_not_serving_takes_no_capability() {
    let (router, engine) = emulator_with_engine();

    // A cluster inside the span the clock owes it before it is `ACTIVE`, held there
    // rather than raced ([`hold_cluster_creating`]).
    let creating = "not-serving-creating";
    let created = create_cluster(&router, creating).await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCluster, got {created:?}"
    );
    hold_cluster_creating(&engine, REGION, creating);
    let refused = create_capability(&router, creating, &minimal_request("cap", "KRO")).await;
    assert_eq!(
        (refused.status, error_code(&refused)),
        (400, "InvalidRequestException".to_string()),
        "case \"a cluster still being created\": got {refused:?}"
    );

    // A cluster whose deletion has been accepted and is running.
    let deleting = "not-serving-deleting";
    active_cluster(&router, deleting).await;
    let accepted = call(
        &router,
        REGION,
        "DELETE",
        &format!("/clusters/{deleting}"),
        "",
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "setup: expected 200 from DeleteCluster, got {accepted:?}"
    );
    // The deletion is HELD where the delete left it, so the refusal the DELETING cluster
    // answers with is read rather than raced ([`crate::wire::hold_cluster_deletion`]).
    crate::wire::hold_cluster_deletion(&engine, REGION, deleting, crate::wire::not_yet_due());
    let refused = create_capability(&router, deleting, &minimal_request("cap", "KRO")).await;
    assert_eq!(
        (refused.status, error_code(&refused)),
        (400, "InvalidRequestException".to_string()),
        "case \"a cluster being deleted\": got {refused:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: "You can only create one Capability of each type on a given Amazon EKS
// cluster" is a CEILING on the cluster, so a second capability of an installed
// type is refused as a service limit on that resource — 400
// `ResourceLimitExceededException` — naming the type the request asked for and
// nothing else.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_second_capability_of_an_installed_type_is_refused_as_a_service_limit() {
    let router = emulator();
    // The rows are the capability types: the ceiling is per type, so each one is
    // installed on its own cluster and then asked for again.
    for capability_type in CAPABILITY_TYPE_VALUES {
        let cluster = format!("ceiling-{}", capability_type.to_ascii_lowercase());
        active_cluster(&router, &cluster).await;
        let installed = create_capability(&router, &cluster, &minimal_request("first", capability_type))
            .await;
        assert_eq!(
            installed.status, 200,
            "case {capability_type:?}: setup CreateCapability, got {installed:?}"
        );

        let refused = create_capability(&router, &cluster, &minimal_request("second", capability_type))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {capability_type:?}: a second capability of the type is a service \
             limit, got {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceLimitExceededException",
            "case {capability_type:?}: expected ResourceLimitExceededException, got {refused:?}"
        );
        // The sentence Amazon EKS words this limit with: the fixed halves around
        // the capability type the request asked for.
        let expected = format!("Capability of type {capability_type} exceeded limit for cluster");
        assert_eq!(
            refused.message(),
            expected,
            "case {capability_type:?}: expected message {expected:?}, got {:?}",
            refused.message()
        );
        // The limit is not reported as a fact about one cluster, so the error's
        // `clusterName` member is not set.
        assert!(
            refused.body["clusterName"].is_null(),
            "case {capability_type:?}: the refusal must not name the cluster, got {refused:?}"
        );

        // Nothing was written, and the cluster still takes a capability of ANOTHER
        // type: the ceiling is per type, not per cluster.
        let listed = list_capabilities(&router, &cluster).await;
        assert_eq!(
            listed.body["capabilities"]
                .as_array()
                .map_or(0, Vec::len),
            1,
            "case {capability_type:?}: a refused create writes nothing, got {listed:?}"
        );
        let other_type = CAPABILITY_TYPE_VALUES
            .iter()
            .find(|candidate| *candidate != capability_type)
            .expect("the model declares more than one capability type");
        let accepted = create_capability(&router, &cluster, &minimal_request("other", other_type))
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {capability_type:?}: another type is still free on the cluster, got \
             {accepted:?}"
        );
    }
}
