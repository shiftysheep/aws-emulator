// SPDX-License-Identifier: CC0-1.0

//! The ONE value an environment publishes for the CNAME prefix it holds, across
//! every path that reports it.
//!
//! RULE: a CNAME prefix in a Region is held by at most one environment, and that
//! environment publishes ONE value for the name it carries —
//! `EnvironmentDescription$CNAME`, "the URL to the CNAME for this environment"
//! (target `DNSCname`, @length 1..255, from
//! `smithy_query(query="shape", shape="EnvironmentDescription")`). Every path that
//! reports that CNAME reports that one value: the accepting `CreateEnvironment`'s
//! own `EnvironmentDescription` — which names the prefix the request stated, so
//! the value is known the moment the call is accepted — every later read of the
//! environment, and the sentence a later launch stating the held prefix is refused
//! with, "DNS name (…) is not available.", which a caller matches against what it
//! already holds for the environment blocking it.
//!
//! The rows span what the rule generalises over: the prefix's length at both ends
//! of the `DNSCnamePrefix` @length(4, 63) bound and one length between them, its
//! character classes and its case (a prefix is a host name label, and DNS compares
//! labels case-insensitively, so a contender may ask for it in another case), the
//! Region the launch is addressed to (the same prefix in two Regions is two
//! reservations), and whether the holder is still launching or has settled.
//!
//! What this suite does NOT repeat: the FORM of the published value
//! (`published_environment_name.rs`, `created_environment_cname.rs`), that a
//! request stating it is SERVED the environment
//! (`published_endpoint_is_dialable.rs`) and the hold itself
//! (`cname_reservation.rs`). What it holds is that all three reads name ONE value.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::lifecycle::{
    assert_published_cname, wait_for_status, Answer, Emulator, SOLUTION_STACK, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every row launches under.
const APPLICATION: &str = "refusal-agreement-app";

/// The modelled length bounds of `DNSCname`, the shape
/// `EnvironmentDescription$CNAME` targets (@length min 1 max 255).
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// One row: the prefix a launch takes, and how a later launch asks for it.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The environment that TAKES the prefix.
    holder: &'static str,
    /// The environment a second launch, the refused one, asks for.
    contender: &'static str,
    /// The `CNAMEPrefix` the holder states.
    prefix: String,
    /// The `CNAMEPrefix` the contender states — the same reservation, in whatever
    /// case a client writes the label in.
    contended: String,
    /// Whether the holder is waited out to `Ready` before the contender asks, so
    /// the rule is held across both sides of the transition the clock owes a
    /// launch.
    settled: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix of letters and hyphens, asked for while the holder is launching",
            region: TEST_REGION,
            holder: "agreement-plain",
            contender: "agreement-plain-intruder",
            prefix: "agreement-plain-site".to_string(),
            contended: "agreement-plain-site".to_string(),
            settled: false,
        },
        Row {
            case: "the same prefix, asked for once the holder has settled",
            region: TEST_REGION,
            holder: "agreement-settled",
            contender: "agreement-settled-intruder",
            prefix: "agreement-settled-site".to_string(),
            contended: "agreement-settled-site".to_string(),
            settled: true,
        },
        Row {
            // The shortest prefix `DNSCnamePrefix` admits.
            case: "a prefix at the shortest published length",
            region: TEST_REGION,
            holder: "agreement-shortest",
            contender: "agreement-shortest-intruder",
            prefix: "abcd".to_string(),
            contended: "abcd".to_string(),
            settled: false,
        },
        Row {
            // The longest prefix `DNSCnamePrefix` admits.
            case: "a prefix at the longest published length",
            region: TEST_REGION,
            holder: "agreement-longest",
            contender: "agreement-longest-intruder",
            prefix: "a".repeat(63),
            contended: "a".repeat(63),
            settled: false,
        },
        Row {
            case: "a prefix between the published bounds",
            region: TEST_REGION,
            holder: "agreement-middling",
            contender: "agreement-middling-intruder",
            prefix: "b".repeat(30),
            contended: "b".repeat(30),
            settled: false,
        },
        Row {
            case: "digits only",
            region: TEST_REGION,
            holder: "agreement-digits",
            contender: "agreement-digits-intruder",
            prefix: "12345".to_string(),
            contended: "12345".to_string(),
            settled: false,
        },
        Row {
            case: "a prefix the contender asks for in another case",
            region: TEST_REGION,
            holder: "agreement-mixed",
            contender: "agreement-mixed-intruder",
            prefix: "Agreement-MIXED-Case".to_string(),
            contended: "agreement-mixed-case".to_string(),
            settled: true,
        },
        Row {
            case: "another Region",
            region: "eu-central-1",
            holder: "agreement-elsewhere",
            contender: "agreement-elsewhere-intruder",
            // The same prefix as the first row: in another Region it is another
            // reservation, which this Region's own holder takes.
            prefix: "agreement-plain-site".to_string(),
            contended: "agreement-plain-site".to_string(),
            settled: false,
        },
    ]
}

/// The `CreateEnvironment` parameters a launch of `environment` taking `prefix`
/// sends.
fn params<'row>(environment: &'row str, prefix: &'row str) -> Vec<(&'row str, &'row str)> {
    vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", environment),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
        ("CNAMEPrefix", prefix),
    ]
}

/// Call `action` in `region`, failing the named case unless it answered 200.
async fn ok_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answer = emulator.call_in_region(region, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// The `CNAME` `DescribeEnvironments` reports for `environment` in `region`.
async fn read_back(emulator: &Emulator, case: &str, region: &str, environment: &str) -> String {
    ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[
            ("EnvironmentNames.member.1", environment),
            ("IncludeDeleted", "true"),
        ],
    )
    .await
    .expect("Environments/member/CNAME", case)
    .to_string()
}

/// RULE: the value the accepting launch publishes for the prefix it took is the
/// value every later read of that environment reports and the value the refusal
/// of a later launch stating the prefix quotes.
#[tokio::test]
async fn the_refusal_quotes_the_cname_the_holder_publishes() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        // The fixture application, in the Region this row's calls are signed for.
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

        // The launch that TAKES the prefix publishes, in its own answer, the value
        // it carries for the name that prefix forms: the request stated the
        // prefix, so taking it is what the accepted call did.
        let launched = ok_in(
            &emulator,
            case,
            row.region,
            "CreateEnvironment",
            &params(row.holder, &row.prefix),
        )
        .await;
        let published = launched.expect("CNAME", case).to_string();
        assert!(
            DNS_CNAME_LENGTH.contains(&published.len()),
            "case {case:?}: expected a CNAME within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
             {published:?}",
            published.len()
        );
        assert_published_cname(case, &published);
        assert_eq!(
            launched.value("Status"),
            Some(eb::state::STATUS_LAUNCHING),
            "case {case:?}: a new environment starts Launching, got body {}",
            launched.body
        );

        // Waiting out the launch the clock owes — as the CONDITION, never as a
        // fixed time — changes nothing about the value: it is the prefix's, taken
        // when the call was accepted.
        if row.settled {
            wait_for_status(&emulator, case, row.holder, eb::state::STATUS_READY).await;
        }

        // Every read of the environment reports that one value.
        let read = read_back(&emulator, case, row.region, row.holder).await;
        assert_eq!(
            read, published,
            "case {case:?}: a read of the holder reports the CNAME its launch published, got \
             {read:?}"
        );

        // And a later launch asking for the prefix it holds is refused by that
        // same value, so the caller can match the sentence against what it
        // already holds for the environment blocking it.
        let refused = emulator
            .call_in_region(
                row.region,
                "CreateEnvironment",
                &params(row.contender, &row.contended),
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a prefix an environment holds cannot be taken, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: unexpected error code in {}",
            refused.body
        );
        let expected = format!("DNS name ({published}) is not available.");
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );

        // The refusal left the holder's publication alone: a refused launch
        // changes nothing a later caller sees.
        let after = read_back(&emulator, case, row.region, row.holder).await;
        assert_eq!(
            after, published,
            "case {case:?}: the refused launch must leave the holder's CNAME as it was, got \
             {after:?}"
        );
    }
}
