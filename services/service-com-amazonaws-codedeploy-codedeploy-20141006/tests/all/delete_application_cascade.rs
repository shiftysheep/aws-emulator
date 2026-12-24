// SPDX-License-Identifier: CC0-1.0

//! `DeleteApplication` cascades: the application, the deployment groups it owns and the
//! deployment records that ran under it all leave the store together.
//!
//! RULE: deleting a CodeDeploy application deletes the deployment groups that belong to it and
//! the deployment records of that application
//! (<https://docs.aws.amazon.com/codedeploy/latest/userguide/applications-delete.html>), so
//! afterwards `GetApplication`, `GetDeploymentGroup` and `ListDeployments` refuse the name with
//! `ApplicationDoesNotExistException` and `GetDeployment` refuses each deployment that ran under
//! it with `DeploymentDoesNotExistException` — while every application the delete did not name
//! keeps its groups and its own deployment history.
//!
//! The rows differ along what the rule generalises over: how many groups the application owned,
//! which of them deployed, how many deployment records had accumulated, and whether a deployment
//! was still IN FLIGHT when the delete arrived.
//!
//! Every case goes through the same front door a client uses — the router, the boundary
//! validator and the awsJson1_1 envelope — by reusing the harness the lifecycle suite owns.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, error_sentence, s3_revision, terminal_deployment, Emulator,
};

/// The service role every seeded group is created with; CodeDeploy requires one but nothing
/// here depends on its value.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// Create `application` with one deployment group per name in `groups`.
async fn seed(emulator: &Emulator, application: &str, groups: &[String]) {
    emulator
        .ok("CreateApplication", json!({"applicationName": application}))
        .await;
    for group in groups {
        emulator
            .ok(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "serviceRoleArn": SERVICE_ROLE,
                }),
            )
            .await;
    }
}

/// Create one deployment of `group` in `application`, answering the id CodeDeploy minted.
async fn deploy(emulator: &Emulator, application: &str, group: &str) -> String {
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": s3_revision("bundles", "app.zip"),
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The deployment ids `ListDeployments` reports for the whole account, newest first.
async fn listed_for_the_account(emulator: &Emulator) -> Vec<String> {
    emulator.ok("ListDeployments", json!({})).await["deployments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect()
}

/// One row: the estate one application holds when the delete arrives.
struct Row {
    case: &'static str,
    /// The names of the groups the application owns.
    groups: &'static [&'static str],
    /// How many deployments run, round-robin over those groups.
    deployments: usize,
    /// Whether the LAST deployment is awaited into a terminal status before the delete.
    settles_first: bool,
}

/// RULE: the delete takes the application, its groups and its deployment records with it, and
/// leaves every other application of the account exactly as it was.
#[tokio::test]
async fn deleting_an_application_erases_its_groups_and_its_deployment_records() {
    let rows = [
        Row {
            case: "one group with no deployment at all",
            groups: &["solo"],
            deployments: 0,
            settles_first: false,
        },
        Row {
            case: "one group with one settled deployment",
            groups: &["solo"],
            deployments: 1,
            settles_first: true,
        },
        Row {
            case: "one group with a deployment still in flight",
            groups: &["solo"],
            deployments: 1,
            settles_first: false,
        },
        Row {
            case: "three groups and three deployments spread over them",
            groups: &["first", "second", "third"],
            deployments: 3,
            settles_first: true,
        },
        Row {
            case: "two groups and four deployments, two of them on each",
            groups: &["left", "right"],
            deployments: 4,
            settles_first: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let application = format!("cascade-app-{index}");
        let groups: Vec<String> = row.groups.iter().map(|name| (*name).to_string()).collect();
        seed(&emulator, &application, &groups).await;

        // A second application of the same account, with a group and a deployment of its own:
        // the delete names one application, so this one is the control.
        let bystander = format!("cascade-other-{index}");
        let bystander_group = "kept".to_string();
        seed(&emulator, &bystander, std::slice::from_ref(&bystander_group)).await;
        let kept_deployment = deploy(&emulator, &bystander, &bystander_group).await;

        let mut deployments: Vec<String> = Vec::new();
        let mut in_flight: std::collections::HashMap<&str, String> =
            std::collections::HashMap::new();
        for ordinal in 0..row.deployments {
            let group = row.groups[ordinal % row.groups.len()];
            // One deployment group runs one deployment at a time ("already has an active
            // Deployment"), so a second deployment of the same group waits for the first to
            // settle — the CONDITION, not a span of time.
            if let Some(previous) = in_flight.remove(group) {
                terminal_deployment(&emulator, &previous, case).await;
            }
            let created = deploy(&emulator, &application, group).await;
            in_flight.insert(group, created.clone());
            deployments.push(created);
        }
        if row.settles_first {
            if let Some(last) = deployments.last() {
                terminal_deployment(&emulator, last, case).await;
            }
        }

        // Before the delete, every record is readable.
        for deployment in &deployments {
            emulator
                .ok("GetDeployment", json!({"deploymentId": deployment}))
                .await;
        }

        emulator
            .ok("DeleteApplication", json!({"applicationName": &application}))
            .await;

        // The application, and every group it owned, are gone for the reader: the refusal is
        // the one CodeDeploy answers for an application it does not hold, naming it.
        let not_found = format!("No application found for name: {application}");
        let mut addressed: Vec<(&str, Value)> = vec![(
            "GetApplication",
            json!({"applicationName": &application}),
        )];
        for group in &groups {
            addressed.push((
                "GetDeploymentGroup",
                json!({"applicationName": &application, "deploymentGroupName": group}),
            ));
            addressed.push((
                "ListDeployments",
                json!({"applicationName": &application, "deploymentGroupName": group}),
            ));
        }
        addressed.push((
            "ListDeploymentGroups",
            json!({"applicationName": &application}),
        ));
        for (operation, request) in addressed {
            let (status, body) = emulator.call(operation, request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ApplicationDoesNotExistException"),
                "case {case:?}: expected {operation} to refuse the deleted application, got \
                 {status} with {body:?}"
            );
            assert_eq!(
                error_sentence(&body, case),
                not_found,
                "case {case:?}: expected {operation} to carry CodeDeploy's own sentence for a \
                 name it does not hold, got {body:?}"
            );
        }

        // Every deployment record that ran under it is gone too — refused by its own id, and
        // absent from the account's unscoped listing, so no index still names it.
        for deployment in &deployments {
            let (status, body) = emulator
                .call("GetDeployment", json!({"deploymentId": deployment}))
                .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "DeploymentDoesNotExistException"),
                "case {case:?}: expected the erased deployment {deployment} to be gone, got \
                 {status} with {body:?}"
            );
            assert_eq!(
                error_sentence(&body, case),
                format!("The deployment {deployment} could not be found"),
                "case {case:?}: expected CodeDeploy's own sentence for a deployment it does not \
                 hold, got {body:?}"
            );
        }
        let account_wide = listed_for_the_account(&emulator).await;
        for deployment in &deployments {
            assert!(
                !account_wide.contains(deployment),
                "case {case:?}: expected {deployment} out of the account's listing, got \
                 {account_wide:?}"
            );
        }

        // The application the delete did not name keeps its group and its own history.
        emulator
            .ok("GetApplication", json!({"applicationName": &bystander}))
            .await;
        emulator
            .ok(
                "GetDeploymentGroup",
                json!({"applicationName": &bystander, "deploymentGroupName": &bystander_group}),
            )
            .await;
        emulator
            .ok("GetDeployment", json!({"deploymentId": &kept_deployment}))
            .await;
        assert!(
            account_wide.contains(&kept_deployment),
            "case {case:?}: expected the other application's deployment to stay listed, got \
             {account_wide:?}"
        );

        // The name is free again, and the application created under it holds nothing: the
        // records the delete erased are not inherited by its successor.
        seed(&emulator, &application, &groups).await;
        let listed = emulator
            .ok(
                "ListDeployments",
                json!({"applicationName": &application, "deploymentGroupName": &groups[0]}),
            )
            .await["deployments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the re-created application to hold no deployment, got \
             {listed:?}"
        );
    }
}
