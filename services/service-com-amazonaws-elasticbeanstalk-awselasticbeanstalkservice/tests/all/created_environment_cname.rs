// SPDX-License-Identifier: CC0-1.0

//! The endpoint an environment PUBLISHES across its launch, over this service's
//! awsQuery surface.
//!
//! RULE: `EnvironmentDescription$CNAME` ("the URL to the CNAME for this
//! environment", target `DNSCname` @length 1..255) is the DNS NAME the environment
//! carries for the CNAME prefix it holds, and `EndpointURL` ("for load-balanced,
//! autoscaling environments, the URL to the LoadBalancer. For single-instance
//! environments, the IP address of the instance") is the host of what ANSWERS
//! behind it. The `EndpointURL` is PROVISIONED, so it is not
//! reported for an environment whose initial deployment has not finished — the
//! status the model documents as "Launching: Environment is in the process of
//! initial deployment" — while the CNAME follows the prefix: "if specified, the
//! environment attempts to use this value as the prefix for the CNAME... If not
//! specified, the CNAME is generated automatically by appending a random
//! alphanumeric string to the environment name"
//! (`CreateEnvironmentMessage$CNAMEPrefix`), so a launch that STATED its prefix
//! reports that name in its own answer and a launch that stated none reports it
//! once the provisioning that generated the prefix has finished. The launch takes
//! its CNAME prefix either way, which is what makes that prefix unavailable to
//! every later launch: so the prefix the launch took is exactly the one
//! `CheckDNSAvailability` reports as taken from the accepting call onwards, a
//! second launch asking for it is refused by the name the holder publishes, and
//! the name the settled environment publishes names that same prefix.
//!
//! The rows span what the rule generalises over: whether the request stated a
//! prefix or left it to be generated, the prefix's length at both ends of the
//! `DNSCnamePrefix` @length(4, 63) bound and one length between them, its case
//! (a prefix is a host name label, and DNS compares labels case-insensitively),
//! and the Region the launch is addressed to (the same prefix in two Regions is
//! two names).
//!
//! `launch_phase_guard.rs` holds the same rule across the launch's own
//! transition, and `published_environment_name.rs` the FORM of the published
//! value; this suite is about the launching call's own answer.

use crate::lifecycle::{
    assert_published_cname, wait_for_status_in_region, Answer, Emulator, SOLUTION_STACK,
    TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every row launches under.
const APPLICATION: &str = "created-cname-app";

/// The modelled length bounds of `DNSCname`, the shape
/// `EnvironmentDescription$CNAME` targets (@length min 1 max 255).
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// The two members an environment publishes its endpoint in, which the rule
/// holds alike: `EnvironmentDescription$CNAME` and `EnvironmentDescription$EndpointURL`.
const PUBLISHED_MEMBERS: [&str; 2] = ["CNAME", "EndpointURL"];

/// One row: the Region the launch is addressed to, the environment it launches
/// and the `CNAMEPrefix` it states, if any.
struct Row {
    case: &'static str,
    region: &'static str,
    environment_name: &'static str,
    cname_prefix: Option<String>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix the request stated",
            region: TEST_REGION,
            environment_name: "created-stated-env",
            cname_prefix: Some("created-stated-site".to_string()),
        },
        Row {
            case: "no prefix at all, generated from the environment name",
            region: TEST_REGION,
            environment_name: "created-generated-env",
            cname_prefix: None,
        },
        Row {
            // The shortest prefix `DNSCnamePrefix` admits.
            case: "a prefix at the shortest published length",
            region: TEST_REGION,
            environment_name: "created-shortest-env",
            cname_prefix: Some("abcd".to_string()),
        },
        Row {
            // The longest prefix `DNSCnamePrefix` admits.
            case: "a prefix at the longest published length",
            region: TEST_REGION,
            environment_name: "created-longest-env",
            cname_prefix: Some("c".repeat(63)),
        },
        Row {
            case: "a prefix between the published bounds",
            region: TEST_REGION,
            environment_name: "created-middling-env",
            cname_prefix: Some("c".repeat(30)),
        },
        Row {
            case: "a prefix in mixed case",
            region: TEST_REGION,
            environment_name: "created-mixed-env",
            cname_prefix: Some("Created-MIXED-Case".to_string()),
        },
        Row {
            case: "another Region",
            region: "eu-central-1",
            environment_name: "created-elsewhere-env",
            // The same prefix as the first row: in another Region it is another
            // name, which no environment of that Region holds.
            cname_prefix: Some("created-stated-site".to_string()),
        },
    ]
}

impl Row {
    /// The CNAME PREFIX this launch ends up holding: the one it stated, and the
    /// environment's own name for a launch that stated none ("if not specified,
    /// the CNAME is generated automatically by appending a random alphanumeric
    /// string to the environment name", so the leading label is that name).
    fn held_prefix(&self) -> String {
        self.cname_prefix
            .clone()
            .unwrap_or_else(|| self.environment_name.to_string())
    }

    /// The `CreateEnvironment` parameters this row launches with.
    fn params(&self) -> Vec<(&str, &str)> {
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", self.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(prefix) = self.cname_prefix.as_deref() {
            params.push(("CNAMEPrefix", prefix));
        }
        params
    }
}

/// Call `action` in `region`, failing the named case unless it answered 200.
async fn ok_in(emulator: &Emulator, case: &str, region: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answer = emulator.call_in_region(region, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// Create the application every row launches under.
async fn given_application(emulator: &Emulator) {
    ok_in(
        emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
}

/// The one `Environments/member` `DescribeEnvironments` reports for
/// `environment_id` in `region`, as an answer over its own members.
async fn described(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_id: &str,
) -> Answer {
    let mut reported = ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[
            ("EnvironmentIds.member.1", environment_id),
            ("IncludeDeleted", "true"),
        ],
    )
    .await
    .elements_at("Environments/member");
    reported
        .pop()
        .unwrap_or_else(|| panic!("case {case:?}: expected environment {environment_id} to be described"))
}

/// Assert that `answer` publishes what an environment whose initial deployment is
/// still running publishes: the value its prefix names where that prefix was
/// STATED by the launch, and nothing where it was generated — never an
/// `EndpointURL`, which is answered by resources the launch is still provisioning.
fn assert_publishes_no_endpoint(case: &str, where_from: &str, answer: &Answer, stated: bool) {
    assert_eq!(
        answer.value("CNAME").is_some(),
        stated,
        "case {case:?}: {where_from} of an environment that is still {launching} reports the \
         value a STATED prefix names and nothing for a generated one, got {actual:?} in body \
         {body}",
        launching = eb::state::STATUS_LAUNCHING,
        actual = answer.value("CNAME"),
        body = answer.body
    );
    assert!(
        answer.value("EndpointURL").is_none(),
        "case {case:?}: {where_from} of an environment that is still {launching} must report no \
         EndpointURL, got {actual:?} in body {body}",
        launching = eb::state::STATUS_LAUNCHING,
        actual = answer.value("EndpointURL"),
        body = answer.body
    );
}

/// RULE: the launching call reports the value a prefix it STATED names and no
/// `EndpointURL`, every read of it while it reports that status reports the same,
/// and once the launch has finished both members are there, the `CNAME` being the
/// one value the launch's prefix names.
#[tokio::test]
async fn a_launch_publishes_no_endpoint_until_it_has_finished() {
    let emulator = Emulator::new();
    given_application(&emulator).await;

    // Every row is launched first and waited on afterwards, so the transition the
    // clock owes each environment is waited for as a CONDITION rather than once
    // per row in turn.
    let mut launched: Vec<String> = Vec::new();
    for row in rows() {
        let case = row.case;
        let created = ok_in(
            &emulator,
            case,
            row.region,
            "CreateEnvironment",
            &row.params(),
        )
        .await;
        let environment_id = created.expect("EnvironmentId", case).to_string();
        assert_eq!(
            created.value("Status"),
            Some(eb::state::STATUS_LAUNCHING),
            "case {case:?}: a new environment starts Launching, got body {}",
            created.body
        );
        // Nothing answers behind the name yet, so the call that accepted it
        // publishes no `EndpointURL`; the name itself is reported where the launch
        // stated the prefix it takes.
        assert_publishes_no_endpoint(
            case,
            "the launching call's answer",
            &created,
            row.cname_prefix.is_some(),
        );

        // And a read of that environment agrees with the status it reports: the
        // same publication while it is still launching, both members once the
        // launch the clock owed has finished.
        let read = described(&emulator, case, row.region, &environment_id).await;
        if read.value("Status") == Some(eb::state::STATUS_LAUNCHING) {
            assert_publishes_no_endpoint(case, "a read", &read, row.cname_prefix.is_some());
        }
        launched.push(environment_id);
    }

    // Once the provisioning the launch started has finished — waited for as the
    // CONDITION, never as a fixed time — the environment publishes both members,
    // and its `CNAME` is the name the prefix the launch took forms.
    for (row, environment_id) in rows().into_iter().zip(launched) {
        let case = row.case;
        wait_for_status_in_region(
            &emulator,
            row.region,
            case,
            row.environment_name,
            eb::state::STATUS_READY,
        )
        .await;
        let settled = described(&emulator, case, row.region, &environment_id).await;
        for member in PUBLISHED_MEMBERS {
            assert!(
                settled.value(member).is_some(),
                "case {case:?}: a settled environment must publish its {member}, got body {}",
                settled.body
            );
        }
        let cname = settled.expect("CNAME", case).to_string();
        assert!(
            DNS_CNAME_LENGTH.contains(&cname.len()),
            "case {case:?}: expected a CNAME within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
             {cname:?}",
            cname.len()
        );
        assert_published_cname(case, &cname);
        // And it keeps that name on every later read.
        assert_eq!(
            described(&emulator, case, row.region, &environment_id)
                .await
                .value("CNAME"),
            Some(cname.as_str()),
            "case {case:?}: the settled environment must keep the CNAME it published"
        );
    }
}

/// RULE at the one-holder invariant: the prefix the launch took is HELD from that
/// call onwards, so `CheckDNSAvailability` reports it taken and a second launch
/// asking for it is refused by the very value the check reported for that prefix
/// while it was still free.
#[tokio::test]
async fn the_prefix_a_launch_took_is_held_before_any_name_is_published() {
    let emulator = Emulator::new();
    given_application(&emulator).await;

    for row in rows() {
        let case = row.case;
        // The NAME the prefix would reserve, read from the service while it is
        // still free: "the fully qualified CNAME to reserve when CreateEnvironment
        // is called with the provided prefix".
        let reserved = ok_in(
            &emulator,
            case,
            row.region,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", row.held_prefix().as_str())],
        )
        .await
        .expect("FullyQualifiedCNAME", case)
        .to_string();
        let created = ok_in(
            &emulator,
            case,
            row.region,
            "CreateEnvironment",
            &row.params(),
        )
        .await;
        assert_publishes_no_endpoint(
            case,
            "the launching call's answer",
            &created,
            row.cname_prefix.is_some(),
        );
        // A launch that stated its prefix answers with the ADDRESS this emulator
        // answers the name it carries for that prefix at: one prefix, one
        // reservation, whichever path reports it — and the reservation itself is
        // what the check below reports on.
        let published = created.value("CNAME").map(str::to_string);
        if row.cname_prefix.is_some() {
            let published = published
                .as_deref()
                .unwrap_or_else(|| panic!("case {case:?}: a stated prefix publishes its name"));
            assert_published_cname(case, published);
        }
        // The prefix the launch TOOK is the one the check reports on, and it is
        // taken from this call onwards — the launch is not waited for.
        let prefix = service_common::data_plane_addressing::dns_label(&row.held_prefix());
        let checked = ok_in(
            &emulator,
            case,
            row.region,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", prefix.as_str())],
        )
        .await;
        assert_eq!(
            checked.value("Available"),
            Some("false"),
            "case {case:?}: the prefix the launch took must report unavailable, got body {}",
            checked.body
        );
        assert!(
            checked.value("FullyQualifiedCNAME").is_none(),
            "case {case:?}: a prefix that is not available names no CNAME to reserve, got body {}",
            checked.body
        );

        // And a second launch asking for that prefix is refused for the name the
        // environment holding it publishes — the bare name the prefix reserves
        // while that holder is still launching under a prefix it generated, since
        // it publishes none yet.
        let refused = emulator
            .call_in_region(
                row.region,
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", "created-intruder-env"),
                    ("SolutionStackName", SOLUTION_STACK.as_str()),
                    ("CNAMEPrefix", prefix.as_str()),
                ],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a prefix a launch holds cannot be taken, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: unexpected error code in {}",
            refused.body
        );
        let expected = format!(
            "DNS name ({}) is not available.",
            match published.as_deref() {
                // The holder PUBLISHES a value for the name it carries — a launch
                // that STATED its prefix does so from its accepting call onwards —
                // so the refusal quotes that very value.
                Some(published) => published.to_string(),
                // A holder whose prefix was GENERATED publishes nothing while its
                // initial deployment runs, so the refusal names the bare name the
                // prefix reserves — the value the check reported above.
                None => reserved.clone(),
            }
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}
