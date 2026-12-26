// SPDX-License-Identifier: CC0-1.0

//! WHICH target a read of a deployment's targets answers for the id it was asked
//! about, over the wire.
//!
//! RULE: a reader of a deployment's targets resolves every requested target id
//! against that deployment's OWN target snapshot, so `BatchGetDeploymentTargets`
//! answers exactly the targets those ids name — one entry per named target, in
//! the order the request named them, each carrying the very id it was asked
//! about — and an id that names no target of the deployment is simply absent
//! from the answer (HTTP 200) wherever the platform's ids do not name hosts the
//! reader resolves for itself
//! (`smithy_query(query="doc",shape="BatchGetDeploymentTargetsInput",member="targetIds")`).
//! `GetDeploymentTarget` answers the same document under the same id and refuses
//! an id the deployment holds no target under, so neither reader can report one
//! target's state under an id the deployment never resolved.
//!
//! That correspondence is what lets a client map an answer back to the id it
//! asked about. What is new here is the OMISSION and the cross-check: the rows
//! below drive the two platforms whose non-target ids are left out rather than
//! refused — Amazon ECS and Lambda — with such an id first, last, between two
//! targets and alone, and check for every id the answer left out that the
//! single-target reader has no target under it either. The suites beside this
//! one already pin the rest: [`super::deployment_targets`] asserts which host
//! targets a batch answers and in which order, and how many targets each
//! platform's batch carries, and
//! [`super::lambda_deployment_target_id_shape`] the SHAPE a Lambda target id has
//! to take.
//!
//! The harness — the router, the `X-Amz-Target` request and the terminal-status
//! poll — is [`super::codedeploy_lifecycle`]'s, the batch and single-target
//! readers are [`super::deployment_targets`]', the group helpers are
//! [`super::list_deployment_targets`]' and the Lambda fixture is
//! [`super::lambda_traffic_shifting`]'s; only the cases here are new.

use serde_json::json;

use crate::codedeploy_lifecycle::{error_code, terminal_deployment, Emulator};
use crate::deployment_targets::{batch, carried, get_one};
use crate::lambda_traffic_shifting::{appspec_revision, function_with_alias, lambda_group};
use crate::list_deployment_targets::{deploy, group_with};

/// One row: the ids a batch read names, and the ids of the targets it has to
/// answer, in the order it has to answer them.
struct Row {
    case: &'static str,
    requested: &'static [&'static str],
    expected: &'static [&'static str],
}

/// Drive `rows` against `deployment`: the batch answers exactly the named targets
/// in the order named, each entry is the document the single-target reader
/// answers for that id, and every named id the answer left out is one the
/// single-target reader has no target under.
async fn check(emulator: &Emulator, deployment: &str, rows: &[Row]) {
    for row in rows {
        let case = row.case;
        // One batch call per row, so every assertion below is about the same
        // answer; the id of each entry is read out of the ONE per-type member the
        // target is carried in, which [`carried`] is the single check of.
        let answered = batch(emulator, deployment, row.requested).await;
        let ids: Vec<String> = answered
            .iter()
            .map(|target| {
                carried(case, target).1["targetId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            ids, row.expected,
            "case {case:?}: naming {:?}, expected the targets {:?} in that order, got {ids:?}",
            row.requested, row.expected
        );

        // Every answered entry IS the target the id names: the single-target
        // reader, asked that same id, answers the same document — so an entry a
        // client maps back to the id it asked about carries that target's own
        // state and no other's.
        for (entry, expected_id) in answered.iter().zip(row.expected) {
            let fetched = get_one(emulator, deployment, expected_id).await;
            assert_eq!(
                entry, &fetched,
                "case {case:?}: expected the batched entry for {expected_id:?} to be the target \
                 the single reader answers, got {entry:?}"
            );
        }

        // And an id the answer left out names no target of this deployment at
        // all, which the single-target reader states rather than serving another
        // target under it.
        for absent in row
            .requested
            .iter()
            .filter(|id| !row.expected.contains(id))
        {
            let (status, body) = emulator
                .call(
                    "GetDeploymentTarget",
                    json!({"deploymentId": deployment, "targetId": absent}),
                )
                .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "DeploymentTargetDoesNotExistException"),
                "case {case:?}: expected {absent:?} to name no target of this deployment, got \
                 {status} {body:?}"
            );
        }
    }
}

/// RULE: see the module docs — a batch read of an Amazon ECS deployment answers
/// exactly the targets the requested ids name, in the order they name them, each
/// under the id asked about, and leaves out an id that is no target of it.
///
/// Rows differ along how many ids are named, along the ORDER they are named in
/// (including the reverse of the deployment's own resolution order), along
/// whether an id is repeated, and along which half of a well-formed
/// `<clustername>:<servicename>` pair names nothing — with ids that are no target
/// at the start, in the middle and at the end of the list, and a list of nothing
/// but such ids.
#[tokio::test]
async fn a_batch_read_answers_each_named_ecs_target_once_under_the_id_asked_about() {
    let emulator = Emulator::new();
    let application = "target-correspondence-ecs-app";
    // Three targets, so a row can name a SUBSET of them in an order of its own:
    // two services of one cluster and one of another, which is also what tells an
    // unknown service of a known cluster from a known service of an unknown one.
    group_with(
        &emulator,
        application,
        "ECS",
        &json!({"ecsServices": [
            {"clusterName": "prod", "serviceName": "web"},
            {"clusterName": "prod", "serviceName": "api"},
            {"clusterName": "staging", "serviceName": "worker"},
        ]}),
    )
    .await;
    let deployment = deploy(&emulator, application).await;
    terminal_deployment(&emulator, &deployment, "ecs correspondence").await;

    let rows: &[Row] = &[
        Row {
            case: "one of the three targets",
            requested: &["prod:api"],
            expected: &["prod:api"],
        },
        Row {
            case: "every target, in the order the group resolved them",
            requested: &["prod:web", "prod:api", "staging:worker"],
            expected: &["prod:web", "prod:api", "staging:worker"],
        },
        Row {
            case: "every target, named in the reverse of that order",
            requested: &["staging:worker", "prod:api", "prod:web"],
            expected: &["staging:worker", "prod:api", "prod:web"],
        },
        Row {
            case: "a subset, named in an order of its own",
            requested: &["staging:worker", "prod:web"],
            expected: &["staging:worker", "prod:web"],
        },
        Row {
            case: "a target named twice",
            requested: &["prod:api", "prod:api"],
            expected: &["prod:api"],
        },
        Row {
            case: "a target named twice around another",
            requested: &["prod:api", "prod:web", "prod:api"],
            expected: &["prod:api", "prod:web"],
        },
        Row {
            case: "an unknown service of a known cluster, named first",
            requested: &["prod:nothing", "prod:web"],
            expected: &["prod:web"],
        },
        Row {
            case: "an unknown service of a known cluster, named last",
            requested: &["prod:web", "prod:nothing"],
            expected: &["prod:web"],
        },
        Row {
            case: "a known service of an unknown cluster, named between two targets",
            requested: &["prod:web", "nowhere:web", "staging:worker"],
            expected: &["prod:web", "staging:worker"],
        },
        Row {
            case: "the services of another cluster alone",
            requested: &["nowhere:web", "nowhere:api"],
            expected: &[],
        },
    ];

    check(&emulator, &deployment, rows).await;
}

/// RULE: and it holds on the Lambda platform, whose one target is the alias
/// traffic was shifted on — an id naming another alias of the very function the
/// deployment deployed is no target of it, so the batch answers only the alias it
/// shifted, under the id asked about.
///
/// Rows differ along whether the deployment's own target is named, named twice,
/// or named beside an alias of the same function that it never shifted — the id
/// whose answer the report this suite pins was about.
#[tokio::test]
async fn a_batch_read_answers_the_lambda_alias_it_shifted_under_the_id_asked_about() {
    let emulator = Emulator::with_lambda();
    let function = "target-correspondence-fn";
    let alias = "serving";
    function_with_alias(&emulator, function, 2, alias).await;
    let application = format!("{function}-app");
    let group = lambda_group(&emulator, &application, None, &json!({})).await;
    let deployment = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": appspec_revision(function, alias, "1", "2"),
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    terminal_deployment(&emulator, &deployment, "lambda correspondence").await;

    // The ids the rows name: the alias the deployment shifted, and two aliases of
    // the same function that it never shifted.
    let rows: &[Row] = &[
        Row {
            case: "the alias the deployment shifted",
            requested: &["target-correspondence-fn:serving"],
            expected: &["target-correspondence-fn:serving"],
        },
        Row {
            case: "that alias named twice",
            requested: &[
                "target-correspondence-fn:serving",
                "target-correspondence-fn:serving",
            ],
            expected: &["target-correspondence-fn:serving"],
        },
        Row {
            case: "an alias of the same function the deployment never shifted, named first",
            requested: &[
                "target-correspondence-fn:untouched",
                "target-correspondence-fn:serving",
            ],
            expected: &["target-correspondence-fn:serving"],
        },
        Row {
            case: "two aliases of that function the deployment never shifted, alone",
            requested: &[
                "target-correspondence-fn:untouched",
                "target-correspondence-fn:standby",
            ],
            expected: &[],
        },
    ];

    check(&emulator, &deployment, rows).await;
}
