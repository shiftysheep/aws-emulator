// SPDX-License-Identifier: CC0-1.0

//! What a repository trigger whose destination is in ANOTHER Region is answered with, and
//! what such a request leaves of the configuration the repository already holds.
//!
//! THE RULE UNDER TEST: a trigger's destination has to be in the repository's own Region —
//! "triggers must be created in the same Amazon Web Services Region as the target for the
//! trigger" (`InvalidRepositoryTriggerDestinationArnException`'s sibling
//! `InvalidRepositoryTriggerRegionException`,
//! `smithy_query(query="operation",operation="PutRepositoryTriggers")`) — so a
//! configuration naming one anywhere else is refused with that modelled error, at HTTP 400,
//! carrying the sentence the service answers that error class with: entirely FIXED text that
//! names neither the destination's Region, nor the repository's, nor the trigger, so a
//! client branching on it reads one sentence whichever Region, destination kind or trigger
//! tripped the rule. The refusal is a refusal of the WHOLE request: the configuration the
//! repository already holds is left exactly as it was, and its triggers keep firing.
//!
//! The rows differ along what the rule generalises over: the Region the destination names
//! (several, each a Region the repository is not in), the kind of destination (an Amazon SNS
//! topic and a Lambda function), where in the submitted list the offending trigger sits, and
//! which of the two operations taking a `RepositoryTriggersList` judges it — both model the
//! error, so neither may word it differently.

use serde_json::{json, Value};

use crate::harness::error_with_message;
use crate::repository_lifecycle::{ok, string_at, REGION};
use crate::repository_trigger_test_notifications::{
    awaited_records, emulator, given_topic, put_file, put_triggers,
};

/// The sentence `InvalidRepositoryTriggerRegionException` carries, spelled out here rather
/// than imported from the service crate, so a wrong constant in the implementation cannot
/// make this suite pass.
const REGION_MESSAGE: &str =
    "Repository trigger destination arn must be for the same region as your repository";

/// The modelled error a destination outside the repository's Region earns, and the status
/// its `client` error class is answered at.
const REGION_ERROR: &str = "InvalidRepositoryTriggerRegionException";
const CLIENT_STATUS: u16 = 400;

/// The two operations that take a `RepositoryTriggersList` and model this error.
const JUDGING_OPERATIONS: [&str; 2] = ["PutRepositoryTriggers", "TestRepositoryTriggers"];

/// The ARN of an Amazon SNS topic in `region`, as a `destinationArn` names one.
fn topic_in(region: &str, name: &str) -> String {
    format!(
        "arn:aws:sns:{region}:{}:{name}",
        engine::emulator_account_id()
    )
}

/// The ARN of a Lambda function in `region` — the other destination kind a trigger may name.
fn function_in(region: &str, name: &str) -> String {
    format!(
        "arn:aws:lambda:{region}:{}:function:{name}",
        engine::emulator_account_id()
    )
}

/// One trigger of a submitted configuration.
fn trigger(name: &str, destination: &str) -> Value {
    json!({
        "name": name,
        "destinationArn": destination,
        "events": ["all"],
    })
}

#[tokio::test]
async fn a_destination_outside_the_repositorys_region_is_refused_in_one_sentence() {
    let router = emulator();
    let repository = "trigger-destination-region";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let (destination, queue) = given_topic(&router, "trigger-destination-region").await;
    let seed = put_file(&router, repository, "main", None, b"# seed\n").await;

    // The configuration the repository holds before any refused request: one trigger on a
    // topic of its own Region, which every row below must leave exactly as it is.
    let stored = json!([trigger("in-region", &destination)]);
    let configuration_id = put_triggers(&router, repository, &stored).await;

    // (case, the configuration submitted)
    let rows: &[(&str, Value)] = &[
        (
            "a topic in another Region",
            json!([trigger("other-region", &topic_in("eu-central-1", "releases"))]),
        ),
        (
            "a topic in a Region on another continent",
            json!([trigger(
                "far-region",
                &topic_in("ap-southeast-2", "releases")
            )]),
        ),
        (
            "a Lambda function in another Region",
            json!([trigger(
                "other-region-function",
                &function_in("us-east-1", "build")
            )]),
        ),
        (
            "an offending trigger behind one the repository's Region admits",
            json!([
                trigger("first-in-region", &destination),
                trigger("second-elsewhere", &topic_in("eu-west-1", "releases")),
            ]),
        ),
    ];

    for (case, submitted) in rows {
        for operation in JUDGING_OPERATIONS {
            let (code, message) = error_with_message(
                &router,
                operation,
                &json!({ "repositoryName": repository, "triggers": submitted }),
                CLIENT_STATUS,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (REGION_ERROR, REGION_MESSAGE),
                "case {case:?} through {operation}: expected {REGION_ERROR} with \
                 {REGION_MESSAGE:?}, got {code} {message:?}"
            );
        }

        // The refused request stored nothing: the configuration, and the id that names it,
        // are the ones the accepted write left.
        let read = ok(
            &router,
            "GetRepositoryTriggers",
            &json!({ "repositoryName": repository }),
        )
        .await;
        assert_eq!(
            (
                string_at(&read, "/configurationId"),
                read["triggers"].clone()
            ),
            (configuration_id.clone(), stored.clone()),
            "case {case:?}: the refusal must leave the stored configuration as it was, got \
             {read}"
        );
    }

    // And that stored trigger keeps firing: a write on the branch it is in scope for still
    // reaches the queue subscribed to its destination.
    let committed = put_file(&router, repository, "main", Some(&seed), b"# a revision\n").await;
    let records = awaited_records(&router, &queue, 1).await;
    let entry = records[0]["Records"][0].clone();
    assert_eq!(
        (
            entry["eventTriggerName"].as_str(),
            entry["eventTriggerConfigId"].as_str(),
            entry["codecommit"]["references"][0]["commit"].as_str(),
        ),
        (
            Some("in-region"),
            Some(configuration_id.as_str()),
            Some(committed.as_str()),
        ),
        "the stored trigger must keep firing after a refused write, got {entry}"
    );
}

/// A destination in the repository's own Region is what the rule ADMITS, whichever kind it
/// is: the counterpart of every row above, so the suite pins the boundary rather than the
/// refusal alone.
#[tokio::test]
async fn a_destination_in_the_repositorys_region_is_stored() {
    let router = emulator();
    let repository = "trigger-destination-in-region";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;

    let rows: &[(&str, Value)] = &[
        (
            "a topic of the repository's Region",
            json!([trigger("topic", &topic_in(REGION, "releases"))]),
        ),
        (
            "a function of the repository's Region",
            json!([trigger("function", &function_in(REGION, "build"))]),
        ),
        (
            "both kinds of destination at once",
            json!([
                trigger("topic-again", &topic_in(REGION, "releases")),
                trigger("function-again", &function_in(REGION, "build")),
            ]),
        ),
    ];

    for (case, submitted) in rows {
        let configuration_id = put_triggers(&router, repository, submitted).await;
        let stored = ok(
            &router,
            "GetRepositoryTriggers",
            &json!({ "repositoryName": repository }),
        )
        .await;
        assert_eq!(
            (
                string_at(&stored, "/configurationId"),
                stored["triggers"].clone()
            ),
            (configuration_id, submitted.clone()),
            "case {case:?}: a destination in the repository's own Region must be stored, got \
             {stored}"
        );
    }
}
