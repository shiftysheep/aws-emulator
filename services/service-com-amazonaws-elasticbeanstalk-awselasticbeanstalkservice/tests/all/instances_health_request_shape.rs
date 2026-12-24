// SPDX-License-Identifier: CC0-1.0

//! WHERE `DescribeInstancesHealth` decides a refusal: the SHAPE of the request
//! first, the account's own records afterwards.
//!
//! RULE: a value outside a constraint the model declares is a statement about the
//! request itself, so it is refused before any environment is resolved — HTTP 400
//! `ValidationError` in AWS's validation envelope, worded identically whichever
//! selector the request carries and whatever the account holds. Only a request
//! whose shape the model admits is then answered from the store: the instances the
//! named environment is made of, or the refusal that environment's absence earns.
//!
//! What this adds over `instances_health_validation_message.rs`, which spans the
//! REJECTED VALUE over an account holding nothing: the rows here span the account's
//! own STATE — an environment still launching, one that has settled, one the clock
//! has terminated, and names and ids no environment holds — against one malformed
//! request, which is the half of the rule that says the refusal reads no state.
//! The published value set and the sentence it goes into are that suite's, imported
//! rather than restated.
//!
//! The harness is the one `lifecycle.rs` owns: the same `MultiServiceRouter` the
//! production binary mounts, spoken to with a form-urlencoded `Action=…` body, and
//! every wait is a poll for the CONDITION the environment reaches.

use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
use crate::instances_health_validation_message::expected_message;

/// The application every environment below is launched under.
const APPLICATION: &str = "shape-app";

/// The environment waited into `Ready` — the one a well-formed request is served
/// the instances of.
const READY: &str = "shape-ready-env";

/// The environment left in `Launching`: an operation is in progress on it, which
/// is a state of its own for a read to meet.
const LAUNCHING: &str = "shape-launching-env";

/// The environment the clock has terminated, which runs nothing.
const TERMINATED: &str = "shape-gone-env";

/// A name no environment of the account holds.
const UNKNOWN_NAME: &str = "shape-ghost-env";

/// An id no environment of the account holds, in the form the service mints one
/// in (`e-` and ten lower-case alphanumerics).
const UNKNOWN_ID: &str = "e-ghostghost";

/// The value the rows below put outside `InstancesHealthAttribute`'s set.
const REJECTED: &str = "NotARealAttribute";

/// One row: which selector the request carries, and what it names.
struct SelectorCase {
    case: &'static str,
    params: &'static [(&'static str, &'static str)],
}

/// The rows: every selector form, over every state the account's environments are
/// in.
const SELECTORS: &[SelectorCase] = &[
    SelectorCase {
        case: "an environment that has settled, named by name",
        params: &[("EnvironmentName", READY)],
    },
    SelectorCase {
        case: "an environment still launching",
        params: &[("EnvironmentName", LAUNCHING)],
    },
    SelectorCase {
        case: "an environment the clock has terminated",
        params: &[("EnvironmentName", TERMINATED)],
    },
    SelectorCase {
        case: "a name no environment holds",
        params: &[("EnvironmentName", UNKNOWN_NAME)],
    },
    SelectorCase {
        case: "an id no environment holds",
        params: &[("EnvironmentId", UNKNOWN_ID)],
    },
    SelectorCase {
        case: "no environment selector at all",
        params: &[],
    },
    SelectorCase {
        case: "a pagination token beside the malformed attribute",
        params: &[("EnvironmentName", READY), ("NextToken", "a-token")],
    },
];

/// Create [`APPLICATION`].
async fn application(emulator: &Emulator) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "fixture: CreateApplication answered {} with body {}",
        created.status, created.body
    );
}

/// Launch `environment` on top of the fixture application, WITHOUT waiting for the
/// launch the clock owes.
async fn launch(emulator: &Emulator, environment: &str) {
    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "fixture {environment:?}: CreateEnvironment answered {} with body {}",
        launched.status, launched.body
    );
}

/// The account the rows are driven against: one application, one environment
/// waited into `Ready`, one left launching, and one waited into `Terminated`.
async fn account() -> Emulator {
    let emulator = Emulator::new();
    application(&emulator).await;
    launch(&emulator, READY).await;
    launch(&emulator, TERMINATED).await;
    // Waited for as a CONDITION, never as a fixed time: both launches are due one
    // status-transition span after the call that started them.
    wait_for_status(&emulator, "fixture", READY, "Ready").await;
    wait_for_status(&emulator, "fixture", TERMINATED, "Ready").await;
    let terminated = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", TERMINATED)])
        .await;
    assert_eq!(
        terminated.status, 200,
        "fixture {TERMINATED:?}: TerminateEnvironment answered {} with body {}",
        terminated.status, terminated.body
    );
    wait_for_status(&emulator, "fixture", TERMINATED, "Terminated").await;
    // Launched LAST and never waited for, so this one is still in its initial
    // deployment while the rows below run.
    launch(&emulator, LAUNCHING).await;
    emulator
}

/// RULE (the shape half): one malformed `AttributeNames` earns one refusal,
/// whichever selector the request carries and whatever the account holds.
#[tokio::test]
async fn a_malformed_attribute_is_refused_before_any_environment_is_resolved() {
    let emulator = account().await;
    let expected = expected_message(&[REJECTED]);

    for SelectorCase { case, params } in SELECTORS {
        let mut sent: Vec<(&str, &str)> = params.to_vec();
        sent.push(("AttributeNames.member.1", REJECTED));
        let refused = emulator.call("DescribeInstancesHealth", &sent).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "ValidationError",
            "case {case:?}: expected error code ValidationError, got {:?} in body {}",
            refused.error_code(),
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// RULE (the state half): a request whose shape the model admits is answered from
/// the store — the instances the named environment is made of, or the refusal its
/// absence earns.
#[tokio::test]
async fn a_well_formed_request_is_answered_from_the_account() {
    let emulator = account().await;

    // The id the store minted for the settled environment, read back the way a
    // client reads it: a request may name an environment by either.
    let described = emulator
        .call("DescribeEnvironments", &[("EnvironmentNames.member.1", READY)])
        .await;
    let environment_id = described
        .expect("Environments/member/EnvironmentId", "fixture")
        .to_string();
    let instances: Vec<String> = emulator
        .call(
            "DescribeEnvironmentResources",
            &[("EnvironmentName", READY)],
        )
        .await
        .values_at("EnvironmentResources/Instances/member/Id")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !instances.is_empty(),
        "fixture: a settled environment is made of at least one instance"
    );

    // Served rows: the same environment named either way reports the instances its
    // own inventory holds.
    for (case, params) in [
        (
            "the settled environment by name",
            vec![("EnvironmentName", READY)],
        ),
        (
            "the settled environment by id",
            vec![("EnvironmentId", environment_id.as_str())],
        ),
    ] {
        let mut sent = params;
        sent.push(("AttributeNames.member.1", "All"));
        let answered = emulator.call("DescribeInstancesHealth", &sent).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200, got {} and body {}",
            answered.status, answered.body
        );
        let reported: Vec<String> = answered
            .values_at("InstanceHealthList/member/InstanceId")
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            reported, instances,
            "case {case:?}: expected the environment's own instances {instances:?}, got \
             {reported:?} in body {}",
            answered.body
        );
    }

    // And an environment the account does not hold is refused for THAT, after the
    // shape was admitted: a well-formed value the store cannot use.
    for (case, params, message) in [
        (
            "a name no environment holds",
            vec![("EnvironmentName", UNKNOWN_NAME)],
            format!("No Environment found for EnvironmentName = '{UNKNOWN_NAME}'."),
        ),
        (
            "an id no environment holds",
            vec![("EnvironmentId", UNKNOWN_ID)],
            format!("No Environment found for EnvironmentId = '{UNKNOWN_ID}'."),
        ),
    ] {
        let mut sent = params;
        sent.push(("AttributeNames.member.1", "All"));
        let refused = emulator.call("DescribeInstancesHealth", &sent).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected error code InvalidParameterValue, got {:?} in body {}",
            refused.error_code(),
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {case:?}: expected {message:?}, got {:?}",
            refused.error_message()
        );
    }

    // A request naming NEITHER selector is refused for the absence itself, in the
    // sentence this service words that absence with.
    let case = "no environment selector at all";
    let refused = emulator
        .call(
            "DescribeInstancesHealth",
            &[("AttributeNames.member.1", "All")],
        )
        .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400, got {} and body {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_message(),
        "You must specify either EnvironmentName or EnvironmentId.",
        "case {case:?}: expected the absent-selector sentence, got {:?}",
        refused.error_message()
    );

    // And an environment the clock has terminated runs nothing, so it is made of no
    // instance for this report to carry.
    let case = "the terminated environment";
    let gone = emulator
        .call(
            "DescribeInstancesHealth",
            &[
                ("EnvironmentName", TERMINATED),
                ("AttributeNames.member.1", "All"),
            ],
        )
        .await;
    assert_eq!(
        gone.status, 200,
        "case {case:?}: expected HTTP 200, got {} and body {}",
        gone.status, gone.body
    );
    assert!(
        gone.values_at("InstanceHealthList/member/InstanceId")
            .is_empty(),
        "case {case:?}: an environment that runs nothing reports no instance health, got {}",
        gone.body
    );
}
