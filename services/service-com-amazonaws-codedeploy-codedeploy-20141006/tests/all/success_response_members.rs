// SPDX-License-Identifier: CC0-1.0

//! What a successful CodeDeploy answer carries for an output member whose value
//! the call already knows, driven over the wire.
//!
//! RULE under test: a success SERIALIZES every output member whose value the
//! call knows, the known-empty value included, rather than leaving the member
//! out — so a client reads one member instead of telling absent from empty:
//!
//! * a batch reader's batch-level `errorMessage`
//!   (`smithy_query(query="shape",shape="BatchGetApplicationRevisionsOutput")`
//!   and `...shape="BatchGetDeploymentInstancesOutput"`: "Information about
//!   errors that might have occurred during the API call") is the EMPTY string
//!   on a batch no part of which failed;
//! * the `hooksNotCleanedUp` list of `DeleteDeploymentGroup`
//!   (`smithy_query(query="shape",shape="DeleteDeploymentGroupOutput")`) is the
//!   EMPTY list when no Auto Scaling lifecycle hook was left behind;
//! * a deployment group a read answers reports only the members its modelled
//!   shape declares.
//!
//! One member is the other way round, and says so on its own shape: the
//! `hooksNotCleanedUp` of `UpdateDeploymentGroup` reports on the hook removal
//! the update PERFORMED ("if the output contains no data, … CodeDeploy
//! successfully removed all corresponding Auto Scaling lifecycle event hooks",
//! `smithy_query(query="doc",shape="UpdateDeploymentGroupOutput",member="hooksNotCleanedUp")`),
//! so an update that had no managed hook to remove — every update below, each of
//! which leaves the group's Auto Scaling groups exactly as they were — carries no
//! such member at all. The update that DOES detach one answers the empty list, in
//! `tests/all/deployment_group_update.rs`.
//!
//! The rows of each table differ along what the rule generalises over — the
//! SHAPE and SIZE of the batch, which members the group was created with, and
//! the compute platform of the application — and every case goes through the
//! same front door a client uses, the shared [`Emulator`] harness of
//! [`super::codedeploy_lifecycle`].

use serde_json::{json, Value};

use service_com_amazonaws_codedeploy_codedeploy_20141006 as codedeploy;

use crate::codedeploy_lifecycle::{s3_revision, Emulator};
use crate::deployment_targets::deployable;
use crate::list_deployment_targets::{deploy, group_with, register};

/// The service role every deployment group here is created with.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The batch-level no-error text: the member is present and empty whenever the
/// batch itself was answered.
const NO_BATCH_ERROR: &str = "";

/// Assert that `body` reports the no-error `errorMessage`, as a string rather
/// than an absent member.
fn assert_no_batch_error(body: &Value, case: &str) {
    assert_eq!(
        body["errorMessage"], NO_BATCH_ERROR,
        "case {case:?}: expected errorMessage {NO_BATCH_ERROR:?}, got {:?} in {body:?}",
        body["errorMessage"]
    );
    assert!(
        body["errorMessage"].is_string(),
        "case {case:?}: expected errorMessage to be reported as a string, got {:?} in {body:?}",
        body["errorMessage"]
    );
}

/// Assert that `body` reports `hooksNotCleanedUp` as the empty list.
fn assert_no_hooks_left(body: &Value, case: &str) {
    assert_eq!(
        body["hooksNotCleanedUp"],
        json!([]),
        "case {case:?}: expected hooksNotCleanedUp [], got {:?} in {body:?}",
        body["hooksNotCleanedUp"]
    );
}

/// RULE: a `BatchGetApplicationRevisions` every revision of which was
/// retrieved reports the batch-level `errorMessage` as the empty string.
///
/// Rows differ along the SHAPE and SIZE of the batch — one revision, several, a
/// repeated one, and a batch right at the request-size quota — which is what the
/// rule generalises over: a batch nothing of which failed carries the no-error
/// text whatever it asked for. A batch some of whose revisions the application
/// does not hold reports that partial failure in the same member instead, which
/// `tests/all/batch_get_application_revisions.rs` pins.
#[tokio::test]
async fn an_answered_revision_batch_reports_the_no_error_message() {
    let emulator = Emulator::new();
    let application = "batch-error-message";
    emulator
        .ok("CreateApplication", json!({"applicationName": application}))
        .await;

    let registered = s3_revision("artifacts", "app/one.zip");
    let also_registered = s3_revision("artifacts", "app/two.zip");
    for revision in [&registered, &also_registered] {
        emulator
            .ok(
                "RegisterApplicationRevision",
                json!({"applicationName": application, "revision": revision}),
            )
            .await;
    }
    // The largest batch this service answers, from the quota its
    // `BatchLimitExceededException` states (`codedeploy::state::MAX_BATCH_SIZE`),
    // every entry of which is registered so nothing in it fails.
    let at_the_quota: Vec<Value> = (0..codedeploy::state::MAX_BATCH_SIZE)
        .map(|index| s3_revision("artifacts", &format!("app/bulk-{index:02}.zip")))
        .collect();
    for revision in &at_the_quota {
        emulator
            .ok(
                "RegisterApplicationRevision",
                json!({"applicationName": application, "revision": revision}),
            )
            .await;
    }

    let cases: &[(&str, Vec<Value>)] = &[
        ("one registered revision", vec![registered.clone()]),
        (
            "two registered revisions",
            vec![registered.clone(), also_registered.clone()],
        ),
        (
            "the same revision twice",
            vec![registered.clone(), registered.clone()],
        ),
        ("a batch at the request-size quota", at_the_quota),
    ];

    for (case, revisions) in cases {
        let body = emulator
            .ok(
                "BatchGetApplicationRevisions",
                json!({"applicationName": application, "revisions": revisions}),
            )
            .await;
        assert_no_batch_error(&body, case);
        // The answer still carries one entry per LOCATION asked about, so the
        // no-error text is not standing in for a batch that answered nothing.
        let mut asked_about: Vec<&Value> = Vec::new();
        for revision in revisions {
            if !asked_about.contains(&revision) {
                asked_about.push(revision);
            }
        }
        let answered = body["revisions"].as_array().map(Vec::len).unwrap_or_default();
        assert_eq!(
            answered,
            asked_about.len(),
            "case {case:?}: expected {} revision entries, got {answered} in {body:?}",
            asked_about.len()
        );
    }
}

/// RULE: the other batch reader of the same member,
/// `BatchGetDeploymentInstances`, reports it the same way — the no-error text
/// whenever every id it named was retrieved, and the ids it could not retrieve
/// otherwise.
///
/// Rows differ along the SHAPE of the batch over one deployment's instances:
/// every instance, a subset, reordered, and repeated.
#[tokio::test]
async fn an_answered_instance_batch_reports_the_no_error_message() {
    let emulator = Emulator::new();
    let application = "batch-instance-error-message";
    for instance in ["host-one", "host-two"] {
        register(&emulator, instance, &[("Fleet", "deployable")]).await;
    }
    register(&emulator, "host-three", &[("Fleet", "retired")]).await;
    group_with(&emulator, application, "Server", &deployable()).await;
    let deployment_id = deploy(&emulator, application).await;

    let cases: &[(&str, &[&str])] = &[
        ("every resolved instance", &["host-one", "host-two"]),
        ("one of them", &["host-two"]),
        ("reordered", &["host-two", "host-one"]),
        ("the same instance twice", &["host-one", "host-one"]),
    ];

    for (case, instance_ids) in cases {
        let body = emulator
            .ok(
                "BatchGetDeploymentInstances",
                json!({"deploymentId": deployment_id, "instanceIds": instance_ids}),
            )
            .await;
        assert_no_batch_error(&body, case);
        assert!(
            body["instancesSummary"].is_array(),
            "case {case:?}: expected instancesSummary to be reported as a list, got {body:?}"
        );
    }

    // A batch the deployment holds nothing under one of the ids of reports that
    // partial failure in the same member: the heading naming the deployment and
    // the ids that were dropped. What exactly it enumerates is pinned by
    // `tests/all/batch_get_deployment_instances.rs`.
    let case = "mixed with an instance the deployment holds nothing under";
    let body = emulator
        .ok(
            "BatchGetDeploymentInstances",
            json!({
                "deploymentId": deployment_id,
                "instanceIds": ["host-one", "host-three"],
            }),
        )
        .await;
    let expected = format!(
        "The following instances cannot be retrieved for the deployment {deployment_id}\n\
         [host-three]"
    );
    assert_eq!(
        body["errorMessage"].as_str(),
        Some(expected.as_str()),
        "case {case:?}: expected errorMessage {expected:?}, got {body:?}"
    );
}

/// One deployment group to write and read: the case name, the application's
/// compute platform, and the members `CreateDeploymentGroup` is given beyond the
/// name and the service role.
type GroupCase<'a> = (&'a str, &'a str, Value);

/// The group rows every table below spans: the platform and the members a group
/// was created with are what the rules generalise over.
fn group_cases() -> Vec<GroupCase<'static>> {
    vec![
        ("nothing beyond the required members, Server", "Server", json!({})),
        ("nothing beyond the required members, Lambda", "Lambda", json!({})),
        ("nothing beyond the required members, ECS", "ECS", json!({})),
        (
            "on-premises tag filters",
            "Server",
            json!({"onPremisesInstanceTagFilters": [{"Key": "Fleet", "Value": "blue", "Type": "KEY_AND_VALUE"}]}),
        ),
        (
            "EC2 tag filters and a trigger",
            "Server",
            json!({
                "ec2TagFilters": [{"Key": "Stage", "Value": "prod", "Type": "KEY_AND_VALUE"}],
                "triggerConfigurations": [{
                    "triggerName": "all-events",
                    "triggerTargetArn": "arn:aws:sns:us-east-1:123456789012:codedeploy",
                    "triggerEvents": ["DeploymentSuccess"],
                }],
            }),
        ),
        (
            "Auto Scaling groups",
            "Server",
            json!({"autoScalingGroups": ["asg-one", "asg-two"]}),
        ),
        (
            "a blue/green style with traffic control",
            "Server",
            json!({
                "deploymentStyle": {
                    "deploymentType": "BLUE_GREEN",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
            }),
        ),
    ]
}

/// Create the application and the deployment group of one row, answering the
/// group's name.
async fn seed_group(emulator: &Emulator, application: &str, platform: &str, extras: &Value) -> String {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": platform}),
        )
        .await;
    let group = format!("{application}-dg");
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "serviceRoleArn": ROLE,
    });
    for (member, value) in extras.as_object().cloned().unwrap_or_default() {
        request[member] = value;
    }
    crate::codedeploy_lifecycle::require_platform_members(platform, &mut request);
    emulator.given_auto_scaling_groups_of(&request).await;
    emulator.ok("CreateDeploymentGroup", request).await;
    group
}

/// RULE: `DeleteDeploymentGroup` reports `hooksNotCleanedUp` as the empty list
/// when no Auto Scaling lifecycle hook was left behind, while an
/// `UpdateDeploymentGroup` that detached no managed hook reports no data for the
/// member at all — whatever the group they acted on carried.
#[tokio::test]
async fn a_group_write_reports_the_hooks_it_left_behind() {
    let emulator = Emulator::new();
    for (index, (case, platform, extras)) in group_cases().into_iter().enumerate() {
        let application = format!("hook-list-{index:02}");
        let group = seed_group(&emulator, &application, platform, &extras).await;

        let updated = emulator
            .ok(
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "serviceRoleArn": ROLE,
                }),
            )
            .await;
        // The update replaces only the service role, so the group keeps the Auto
        // Scaling groups it had and the update takes no managed hook off any of
        // them: it reports no `hooksNotCleanedUp` data at all.
        assert!(
            updated["hooksNotCleanedUp"].is_null(),
            "case {case:?}: expected an update that detached no hook to report none at all, got \
             {:?} in {updated:?}",
            updated["hooksNotCleanedUp"]
        );

        let deleted = emulator
            .ok(
                "DeleteDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": group}),
            )
            .await;
        assert_no_hooks_left(&deleted, case);

        // Deleting a group nothing holds is the same success with the same
        // member: the empty list is about hooks, not about what was removed.
        let again = emulator
            .ok(
                "DeleteDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": group}),
            )
            .await;
        assert_no_hooks_left(&again, case);
    }
}

/// Every member `DeploymentGroupInfo` declares, by the name it travels under.
///
/// The catalog is the shape's own member list, from
/// `smithy_query(query="shape",shape="DeploymentGroupInfo")`.
const MODELLED_GROUP_MEMBERS: &[&str] = &[
    "bakeTime",
    "managedHookConfig",
    "applicationName",
    "deploymentGroupId",
    "deploymentGroupName",
    "deploymentConfigName",
    "ec2TagFilters",
    "onPremisesInstanceTagFilters",
    "autoScalingGroups",
    "serviceRoleArn",
    "targetRevision",
    "triggerConfigurations",
    "alarmConfiguration",
    "autoRollbackConfiguration",
    "deploymentStyle",
    "outdatedInstancesStrategy",
    "blueGreenDeploymentConfiguration",
    "loadBalancerInfo",
    "lastSuccessfulDeployment",
    "lastAttemptedDeployment",
    "ec2TagSet",
    "onPremisesTagSet",
    "computePlatform",
    "ecsServices",
    "ec2DeploymentOptions",
    "deploymentQueue",
    "terminationHookEnabled",
];

/// The members a group read reports for EVERY group, whatever it was created
/// with: the ones the create required or defaulted, so the subset check below
/// cannot pass on an answer that reports nothing at all.
const ALWAYS_REPORTED_GROUP_MEMBERS: &[&str] = &[
    "applicationName",
    "deploymentGroupId",
    "deploymentGroupName",
    "deploymentConfigName",
    "serviceRoleArn",
    "computePlatform",
    // The two members the SERVICE supplies rather than the request, so no group
    // is described without them; what they report is
    // `deployment_group_bake_and_managed_hook`'s own subject.
    "bakeTime",
    "managedHookConfig",
];

/// RULE: a success reports only members the output shape DECLARES — a key no
/// member of that shape carries is reported by no read, so a client decodes the
/// answer against the shape it holds and meets nothing else.
///
/// The rows are the group table above, which spans the compute platform and the
/// members a group was created with, and each row is read both as created and
/// after an update, because an update rewrites the stored group.
#[tokio::test]
async fn a_deployment_group_reports_only_its_modelled_members() {
    let emulator = Emulator::new();

    /// The `deploymentGroupInfo` `GetDeploymentGroup` answers.
    async fn read(emulator: &Emulator, application: &str, group: &str) -> Value {
        emulator
            .ok(
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": group}),
            )
            .await["deploymentGroupInfo"]
            .clone()
    }

    fn assert_only_modelled(info: &Value, case: &str) {
        let reported = info
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a group document, got {info:?}"));
        for member in reported.keys() {
            assert!(
                MODELLED_GROUP_MEMBERS.contains(&member.as_str()),
                "case {case:?}: {member:?} is no member of DeploymentGroupInfo, got {info:?}"
            );
        }
        for member in ALWAYS_REPORTED_GROUP_MEMBERS {
            assert!(
                reported.contains_key(*member),
                "case {case:?}: expected {member:?} to be reported, got {info:?}"
            );
        }
    }

    for (index, (case, platform, extras)) in group_cases().into_iter().enumerate() {
        let application = format!("group-members-{index:02}");
        let group = seed_group(&emulator, &application, platform, &extras).await;

        let created = read(&emulator, &application, &group).await;
        assert_only_modelled(&created, case);

        let renamed = format!("{group}-renamed");
        emulator
            .ok(
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "newDeploymentGroupName": renamed,
                }),
            )
            .await;
        let after_update = read(&emulator, &application, &renamed).await;
        assert_only_modelled(&after_update, case);
    }
}
