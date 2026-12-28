// SPDX-License-Identifier: CC0-1.0

//! WHICH clusters hold a configuration down, driven end to end over the same
//! `MultiServiceRouter` the emulator serves from, through the shared harness in
//! `tests/all/kafka_harness.rs`.
//!
//! RULE under test: a cluster whose removal the clock already owes is no cluster of this
//! endpoint any more — the one reading every resolver of this service takes — so from that
//! instant on it holds nothing of this service down, whether or not anything has read it
//! again or pruned its record. Until that instant it IS still a cluster of the endpoint,
//! `DELETING` included, so it goes on holding the configuration it uses. A caller that
//! deletes a cluster and then retries `DeleteConfiguration` therefore reaches a delete the
//! service accepts, instead of an in-use refusal that never clears.
//!
//! The rows differ along what the rule generalises over: WHERE in its lifecycle the cluster
//! that uses the configuration stands at the instant of the delete — still provisioning,
//! running, on its way out with the removal still ahead, and one whose removal the clock has
//! already reached — plus the control of a cluster that uses another configuration
//! altogether, so the outcome follows the reference each cluster still held rather than the
//! presence of clusters.
//!
//! Nothing here waits out a span: the instant each transition comes due is a STORED field, so
//! a row writes it ahead to hold the phase and writes it to `now` to make the transition due,
//! and the suite says nothing about how fast the host runs. Deliberately, no row READS the
//! cluster again after making its removal due: a reader resolves a cluster through the same
//! reading and takes the record out on the way, so a suite that described it first would
//! answer this question with the describe rather than with the rule.

use std::time::Duration;

use serde_json::json;

// The service's own configuration state values, so the suite and the handlers cannot drift
// apart on what a configuration's `State` is called. The refusal SENTENCE is written out
// below instead: that text is what a client branches on, so it is pinned here rather than
// read from the service.
use service_com_amazonaws_kafka_kafka::state::{
    CONFIGURATION_STATE_ACTIVE, CONFIGURATION_STATE_DELETING,
};

use crate::kafka_harness::{
    hold_until, pct, poll_until_active, ClusterRequest, ConfigurationRequest, Emulator, Owed,
    Reply, HELD_WINDOW, REGION,
};

/// The two sentences Amazon MSK refuses the delete of a configuration a cluster still uses
/// with: the condition and what to do about it, entirely fixed text — no configuration name,
/// ARN, revision or cluster id is part of it.
const CONFIGURATION_IN_USE: &str = "Configuration is in use by one or more clusters. \
                                    Dissociate the configuration from the clusters.";

/// `DeleteConfiguration`, which the model binds to `DELETE /v1/configurations/{Arn}`.
async fn delete_configuration(emulator: &Emulator, arn: &str) -> Reply {
    emulator
        .call("DELETE", &format!("/v1/configurations/{}", pct(arn)), None)
        .await
}

/// `DeleteCluster` (`DELETE /v1/clusters/{ClusterArn}`), asserted accepted: the call that
/// leaves the cluster's removal owed.
async fn delete_cluster(emulator: &Emulator, arn: &str, case: &str) {
    let accepted = emulator
        .call("DELETE", &format!("/v1/clusters/{}", pct(arn)), None)
        .await;
    assert_eq!(
        accepted.status, 200,
        "case {case:?}: expected DeleteCluster to be accepted, got {} {}",
        accepted.status, accepted.body
    );
}

/// Create a cluster that USES `configuration`, and hand back its ARN.
async fn cluster_using(emulator: &Emulator, name: &str, configuration: &str, case: &str) -> String {
    let mut body = ClusterRequest::named(name).to_json();
    body["configurationInfo"] = json!({ "arn": configuration, "revision": 1 });
    let created = emulator.call("POST", "/v1/clusters", Some(body)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected CreateCluster to succeed, got {} {}",
        created.status, created.body
    );
    created.body["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateCluster returned no clusterArn"))
        .to_string()
}

/// Assert the delete of `configuration` is refused for being in use, and that the refusal
/// changed nothing about it.
async fn assert_held(emulator: &Emulator, configuration: &str, case: &str) {
    let refused = delete_configuration(emulator, configuration).await;
    assert_eq!(
        (
            refused.status,
            refused.error_code(),
            refused.error_message()
        ),
        (400, "BadRequestException", CONFIGURATION_IN_USE),
        "case {case:?}: expected MSK's in-use refusal, got {} {}",
        refused.status,
        refused.body
    );
    let described = emulator.describe_configuration(configuration).await;
    assert_eq!(
        (described.status, described.body["state"].as_str()),
        (200, Some(CONFIGURATION_STATE_ACTIVE)),
        "case {case:?}: a refused delete must leave the configuration ACTIVE, got {} {}",
        described.status,
        described.body
    );
}

/// Assert the delete of `configuration` is accepted, which is what a caller polling the
/// delete of a configuration its cluster has released reaches.
async fn assert_free(emulator: &Emulator, configuration: &str, case: &str) {
    let accepted = delete_configuration(emulator, configuration).await;
    assert_eq!(
        (accepted.status, accepted.body["state"].as_str()),
        (200, Some(CONFIGURATION_STATE_DELETING)),
        "case {case:?}: expected the delete to be accepted, got {} {}",
        accepted.status,
        accepted.body
    );
}

/// RULE (above): the clusters that hold a configuration down are the ones this endpoint
/// still holds — every lifecycle phase of such a cluster holds it, and the instant the clock
/// owes the cluster's removal frees it.
#[tokio::test]
async fn a_configuration_is_held_only_by_clusters_this_endpoint_still_holds() {
    let emulator = Emulator::new();

    // ROW 1 — a cluster still PROVISIONING uses it: held. The activation is pinned ahead, so
    // the phase is the row's rather than the host's.
    let case = "a cluster that is still CREATING";
    let creating_configuration = emulator
        .create_configuration_row_ok_in(REGION, &ConfigurationRequest::named("held-by-creating"))
        .await;
    let creating = cluster_using(&emulator, "holder-creating", &creating_configuration, case).await;
    hold_until(&emulator, Owed::ClusterActivation(&creating), HELD_WINDOW);
    assert_held(&emulator, &creating_configuration, case).await;

    // ROW 2 — a RUNNING cluster uses it: held.
    let case = "a cluster that is ACTIVE";
    let active_configuration = emulator
        .create_configuration_row_ok_in(REGION, &ConfigurationRequest::named("held-by-active"))
        .await;
    let active = cluster_using(&emulator, "holder-active", &active_configuration, case).await;
    poll_until_active(&emulator, &active, case).await;
    assert_held(&emulator, &active_configuration, case).await;

    // ROW 3 — the same cluster on its way out, with its removal still AHEAD: still a cluster
    // of this endpoint, so it still holds the configuration.
    let case = "a cluster that is DELETING with its removal still ahead";
    delete_cluster(&emulator, &active, case).await;
    hold_until(&emulator, Owed::ClusterRemoval(&active), HELD_WINDOW);
    assert_held(&emulator, &active_configuration, case).await;

    // ROW 4 — and the instant the clock owes that removal frees it, with nothing having read
    // the cluster in between: the same configuration, the same cluster, one stored instant
    // apart.
    let case = "a cluster whose removal the clock already owes";
    hold_until(&emulator, Owed::ClusterRemoval(&active), Duration::ZERO);
    assert_free(&emulator, &active_configuration, case).await;

    // ROW 5 — the control: a configuration whose only neighbour cluster uses ANOTHER
    // configuration is free throughout, so what refuses a delete is the reference a cluster
    // holds and not the presence of clusters. The `CREATING` holder of row 1 is still in the
    // registry, holding its own configuration.
    let case = "a configuration no cluster refers to";
    let unused = emulator
        .create_configuration_row_ok_in(REGION, &ConfigurationRequest::named("held-by-nothing"))
        .await;
    assert_free(&emulator, &unused, case).await;
    assert_held(&emulator, &creating_configuration, "a cluster that is still CREATING").await;
}
