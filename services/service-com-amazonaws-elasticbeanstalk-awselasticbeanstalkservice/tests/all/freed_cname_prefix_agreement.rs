// SPDX-License-Identifier: CC0-1.0

//! The value a launch is refused a HELD CNAME prefix for, once that prefix has been
//! freed and taken by another environment.
//!
//! RULE: "DNS name (…) is not available." quotes the value the environment HOLDING the
//! prefix publishes as its `EnvironmentDescription$CNAME` ("the URL to the CNAME for
//! this environment"), so the refusal follows the holder: a prefix a terminated
//! environment freed and a second launch then took is refused for what the SECOND
//! environment publishes, not for what the first one did, and the terminated record
//! goes on reporting the value it held.
//!
//! The rows span what the rule generalises over: whether the prefix was freed by a
//! termination before the second launch took it, the case of the prefix (a name carries
//! it as one folded label, so `TAKEN-PREFIX` and `taken-prefix` are one reservation),
//! and the Region, since the same prefix in two Regions is two reservations.
//!
//! What a single holder's refusal names is `reserved_cname_name_and_refusal.rs`'s
//! subject; this suite is about the value moving WITH the hold.

use crate::lifecycle::{Emulator, POLL_INTERVAL, SOLUTION_STACK, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "freed-prefix-app";

/// One prefix, taken, freed and taken again.
struct Row {
    case: &'static str,
    /// The prefix the first launch states.
    prefix: &'static str,
    /// The prefix the second launch states, which is the same reservation — spelled the
    /// way the row is about.
    retaken_as: &'static str,
    region: &'static str,
    first: &'static str,
    second: &'static str,
    /// The environment a third launch — the refused one — asks for.
    contender: &'static str,
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a prefix freed and taken again",
        prefix: "freed-prefix-site",
        retaken_as: "freed-prefix-site",
        region: TEST_REGION,
        first: "freed-first",
        second: "freed-second",
        contender: "freed-contender",
    },
    Row {
        case: "the same reservation spelled in another case",
        prefix: "freed-mixed-prefix",
        retaken_as: "Freed-MIXED-Prefix",
        region: TEST_REGION,
        first: "freed-mixed-first",
        second: "freed-mixed-second",
        contender: "freed-mixed-contender",
    },
    Row {
        case: "another Region",
        prefix: "freed-prefix-site",
        retaken_as: "freed-prefix-site",
        region: "eu-central-1",
        first: "freed-elsewhere-first",
        second: "freed-elsewhere-second",
        contender: "freed-elsewhere-contender",
    },
];

/// Launch `environment` in `region`, taking `prefix`.
async fn launch(
    emulator: &Emulator,
    region: &str,
    environment: &str,
    prefix: &str,
) -> crate::lifecycle::Answer {
    emulator
        .call_in_region(
            region,
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                ("CNAMEPrefix", prefix),
            ],
        )
        .await
}

/// The `CNAME` and `Status` `DescribeEnvironments` reports for `environment`.
async fn described(
    emulator: &Emulator,
    region: &str,
    environment: &str,
) -> (Option<String>, Option<String>) {
    let answer = emulator
        .call_in_region(
            region,
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    (
        answer
            .value("Environments/member/CNAME")
            .map(str::to_string),
        answer
            .value("Environments/member/Status")
            .map(str::to_string),
    )
}

/// Wait until `environment` reports `expected` — the CONDITION, polled until a generous
/// deadline, since the transition is one the clock completes.
async fn wait_for(emulator: &Emulator, case: &str, region: &str, environment: &str, expected: &str) {
    let deadline = std::time::Instant::now() + STATUS_DEADLINE;
    loop {
        if described(emulator, region, environment).await.1.as_deref() == Some(expected) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: environment {environment} never reached {expected}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `CNAME` of a settled environment, which the refusal below is held to.
async fn published(emulator: &Emulator, case: &str, region: &str, environment: &str) -> String {
    described(emulator, region, environment)
        .await
        .0
        .unwrap_or_else(|| panic!("case {case:?}: expected {environment} to publish a CNAME"))
}

/// RULE: the refusal names what the environment holding the prefix publishes NOW.
#[tokio::test]
async fn a_retaken_prefix_is_refused_for_what_its_new_holder_publishes() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let created = emulator
            .call_in_region(
                row.region,
                "CreateApplication",
                &[("ApplicationName", APPLICATION)],
            )
            .await;
        assert!(
            created.status == 200 || created.error_code() == "InvalidParameterValue",
            "case {case:?}: expected the fixture application, got {} and body {}",
            created.status,
            created.body
        );

        // The first environment takes the prefix and publishes a value for it.
        let launched = launch(&emulator, row.region, row.first, row.prefix).await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from the first CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        wait_for(&emulator, case, row.region, row.first, eb::state::STATUS_READY).await;
        let first_published = published(&emulator, case, row.region, row.first).await;

        // Terminating it frees the prefix, so a second launch may take it — and the
        // termination is a transition the CLOCK completes, so the test waits for the
        // CONDITION.
        let terminated = emulator
            .call_in_region(
                row.region,
                "TerminateEnvironment",
                &[("EnvironmentName", row.first)],
            )
            .await;
        assert_eq!(
            terminated.status, 200,
            "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
            terminated.status, terminated.body
        );
        wait_for(
            &emulator,
            case,
            row.region,
            row.first,
            eb::state::STATUS_TERMINATED,
        )
        .await;

        let retaken = launch(&emulator, row.region, row.second, row.retaken_as).await;
        assert_eq!(
            retaken.status, 200,
            "case {case:?}: a launch must be able to take a prefix nothing holds, got {} and \
             body {}",
            retaken.status, retaken.body
        );
        wait_for(
            &emulator,
            case,
            row.region,
            row.second,
            eb::state::STATUS_READY,
        )
        .await;
        let second_published = published(&emulator, case, row.region, row.second).await;

        // A third launch asking for the prefix is refused for what the environment
        // holding it NOW publishes.
        let refused = launch(&emulator, row.region, row.contender, row.prefix).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected the third launch to be refused, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_message(),
            format!("DNS name ({second_published}) is not available."),
            "case {case:?}: the refusal names what the holder publishes now, got {:?}",
            refused.error_message()
        );

        // And the terminated environment still reports the value IT held, so the
        // refusal moved with the hold rather than rewriting either record.
        assert_eq!(
            published(&emulator, case, row.region, row.first).await,
            first_published,
            "case {case:?}: the terminated environment keeps the value it published"
        );
    }
}
