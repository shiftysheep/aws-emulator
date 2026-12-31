// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH members of a workload's discovery configuration the
//! service reports.
//!
//! The rule pinned here: an optional member of a nested configuration that the model neither
//! requires nor gives a default is reported only once a request has SET it. `DiscoveryConfig`
//! declares `TrustedAdvisorIntegrationStatus` and `WorkloadResourceDefinition`, neither
//! required and neither defaulted (`smithy_query(query="shape",
//! shape="WorkloadDiscoveryConfig")`); the status is the one the service itself maintains for
//! every workload (it is `DISABLED` until a caller enables the integration), while the
//! resource-definition mode is a choice only a caller makes — "the mode to use for identifying
//! resources associated with the workload. You can specify `WORKLOAD_METADATA`,
//! `APP_REGISTRY`, or both" — so a workload for which nobody named a mode reports no
//! `WorkloadResourceDefinition` member at all, rather than a mode the service picked.
//!
//! That distinction is what keeps "no mode was ever chosen" readable: a client that reads a
//! workload back and writes it again must not persist a choice it never made.
//!
//! The rows span what the rule generalises over — which members the create names, which the
//! update names, how many modes are named, and the order the two requests name them in — and
//! each case is checked on both readers of a workload (`UpdateWorkload`'s own answer and
//! `GetWorkload`), because the projection is shared.

use serde_json::{json, Value};

use super::workload_harness::{created_id, minimal_create, Client};

/// The `DefinitionType` modes a `WorkloadResourceDefinition` entry names, from
/// `smithy_query(query="shape", shape="DefinitionType")`.
const DEFINITION_TYPES: [&str; 2] = ["WORKLOAD_METADATA", "APP_REGISTRY"];

/// What a workload's discovery configuration reports when nobody has enabled the Trusted
/// Advisor integration for it, from `smithy_query(query="shape",
/// shape="TrustedAdvisorIntegrationStatus")` — the enum publishes `ENABLED` and `DISABLED`.
const UNCONFIGURED_STATUS: &str = "DISABLED";

/// One row: the `DiscoveryConfig` a create names (`None` for a create that names none), the
/// one an update names (`None` for an update that names none) and the configuration both
/// readers of the workload must then report.
struct Row {
    case: &'static str,
    created_with: Option<Value>,
    updated_with: Option<Value>,
    reported: Value,
}

/// `$.Workload.DiscoveryConfig` of one answer.
fn discovery_config(body: &Value, case: &str, reader: &str) -> Value {
    body.get("Workload")
        .and_then(|workload| workload.get("DiscoveryConfig"))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} must report a DiscoveryConfig, got {body:?}")
        })
}

fn rows() -> Vec<Row> {
    vec![
        // Nobody configured discovery at all: the status the service maintains is reported,
        // and no mode is.
        Row {
            case: "never-configured",
            created_with: None,
            updated_with: None,
            reported: json!({ "TrustedAdvisorIntegrationStatus": UNCONFIGURED_STATUS }),
        },
        // A create that configures the integration and names no mode: still no mode.
        Row {
            case: "status-only-at-create",
            created_with: Some(json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" })),
            updated_with: None,
            reported: json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" }),
        },
        // An update that configures the integration over a workload that named nothing: the
        // member the request does not carry is still unset afterwards.
        Row {
            case: "status-only-at-update",
            created_with: None,
            updated_with: Some(json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" })),
            reported: json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" }),
        },
        // A mode named at create is reported, exactly as named.
        Row {
            case: "one-mode-at-create",
            created_with: Some(json!({
                "WorkloadResourceDefinition": [DEFINITION_TYPES[1]],
            })),
            updated_with: None,
            reported: json!({
                "TrustedAdvisorIntegrationStatus": UNCONFIGURED_STATUS,
                "WorkloadResourceDefinition": [DEFINITION_TYPES[1]],
            }),
        },
        // …and a mode named only by the update, over a workload created without one: the
        // member appears from that write on, so its absence before it was a real absence.
        Row {
            case: "one-mode-at-update",
            created_with: Some(json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" })),
            updated_with: Some(json!({
                "WorkloadResourceDefinition": [DEFINITION_TYPES[0]],
            })),
            reported: json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": [DEFINITION_TYPES[0]],
            }),
        },
        // Both modes, in the order the request named them.
        Row {
            case: "both-modes",
            created_with: Some(json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": [DEFINITION_TYPES[1], DEFINITION_TYPES[0]],
            })),
            updated_with: None,
            reported: json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": [DEFINITION_TYPES[1], DEFINITION_TYPES[0]],
            }),
        },
        // An update that names the other member leaves a mode that WAS set alone, so the
        // member is reported because the create set it and not because anything defaults it.
        Row {
            case: "mode-kept-across-a-status-update",
            created_with: Some(json!({
                "WorkloadResourceDefinition": [DEFINITION_TYPES[0], DEFINITION_TYPES[1]],
            })),
            updated_with: Some(json!({ "TrustedAdvisorIntegrationStatus": "DISABLED" })),
            reported: json!({
                "TrustedAdvisorIntegrationStatus": "DISABLED",
                "WorkloadResourceDefinition": [DEFINITION_TYPES[0], DEFINITION_TYPES[1]],
            }),
        },
    ]
}

/// The rule, over the rows above, on both readers of a workload.
#[tokio::test]
async fn a_workload_reports_only_the_discovery_modes_a_request_set() {
    for row in rows() {
        let case = row.case;
        let client = Client::new();
        let mut request = minimal_create(&format!("discovery-{case}"), &format!("tok-{case}"));
        if let Some(created_with) = row.created_with.clone() {
            request["DiscoveryConfig"] = created_with;
        }
        let created = client.create(request).await;
        let workload_id = created_id(&created, case);

        // A read of the created workload already reports what the create set, and nothing
        // else: the member is absent until a request carries it.
        if row.updated_with.is_none() {
            let fetched = client.get(&workload_id).await;
            assert_eq!(
                discovery_config(&fetched.body, case, "GetWorkload"),
                row.reported,
                "case {case:?}: expected the configuration the create set, got {fetched:?}"
            );
            continue;
        }

        let mut patch = json!({ "Notes": format!("configuring {case}") });
        if let Some(updated_with) = row.updated_with.clone() {
            patch["DiscoveryConfig"] = updated_with;
        }
        let updated = client.update(&workload_id, patch).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be served, got {updated:?}"
        );
        for (reader, body) in [
            ("UpdateWorkload", updated.body.clone()),
            ("GetWorkload", client.get(&workload_id).await.body),
        ] {
            assert_eq!(
                discovery_config(&body, case, reader),
                row.reported,
                "case {case:?}: expected {reader} to report the configuration the requests \
                 set, got {body:?}"
            );
        }
    }
}

/// The member a create never named stays absent through a read that follows a write to the
/// OTHER member, and appears exactly when a request sets it — so nothing the service does on
/// a read fills it in.
#[tokio::test]
async fn an_unset_discovery_mode_appears_only_when_a_request_sets_it() {
    let client = Client::new();
    let created = client
        .create(minimal_create("discovery-unset", "tok-discovery-unset"))
        .await;
    let workload_id = created_id(&created, "unset");

    for (case, patch) in [
        ("after-create", json!({ "Notes": "nothing about discovery" })),
        (
            "after-a-status-write",
            json!({ "DiscoveryConfig": { "TrustedAdvisorIntegrationStatus": "ENABLED" } }),
        ),
    ] {
        let updated = client.update(&workload_id, patch).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be served, got {updated:?}"
        );
        for (reader, body) in [
            ("UpdateWorkload", updated.body.clone()),
            ("GetWorkload", client.get(&workload_id).await.body),
        ] {
            let config = discovery_config(&body, case, reader);
            assert_eq!(
                config.get("WorkloadResourceDefinition"),
                None,
                "case {case:?}: {reader} must report no mode until a request names one, got \
                 {config:?}"
            );
        }
    }

    let named = client
        .update(
            &workload_id,
            json!({ "DiscoveryConfig": { "WorkloadResourceDefinition": [DEFINITION_TYPES[0]] } }),
        )
        .await;
    assert_eq!(
        named.status, 200,
        "case \"names-a-mode\": the update must be served, got {named:?}"
    );
    let config = discovery_config(&named.body, "names-a-mode", "UpdateWorkload");
    assert_eq!(
        config.get("WorkloadResourceDefinition"),
        Some(&json!([DEFINITION_TYPES[0]])),
        "case \"names-a-mode\": expected the mode the request named, got {config:?}"
    );
}
