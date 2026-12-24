// SPDX-License-Identifier: CC0-1.0

//! The ONE value a CNAME prefix names: what `CheckDNSAvailability` reports for a
//! free prefix is what the environment taking that prefix publishes and what a later
//! launch stating it is refused for.
//!
//! RULE: a CNAME prefix in a Region names ONE reservation, minted in one place, so
//! every path that reports a CNAME for that prefix reports a name leading with that
//! prefix under that Region: "the fully qualified CNAME to reserve when
//! CreateEnvironment is called with the provided prefix"
//! (`smithy_query(operation="CheckDNSAvailability")`) is what the report hands a
//! caller before the prefix is taken, the `EnvironmentDescription$CNAME` of the
//! environment that then takes it is the name it carries for that prefix — the
//! member the model gives the same `DNSCname` shape, under a label of the
//! environment's own — and "DNS name (…) is not available." quotes the value that
//! environment PUBLISHES for it, read off the environment holding the prefix, when
//! a later launch asks for it.
//!
//! The rows span what the rule generalises over: the length of the prefix at both
//! published bounds of `DNSCnamePrefix` (@length 4..63), its character classes and
//! case, and the Region — the same prefix in two Regions is two names, which is why
//! the Region is a label of each.
//!
//! What this suite does NOT repeat: whether a prefix reports available at all
//! (`dns_availability.rs`), the member's form on its own
//! (`fully_qualified_cname_form.rs`) and the reads of it across the environment's
//! whole life (`published_cname_agreement.rs`). What it holds is that the one
//! reservation is named about the same prefix by all three reads of it, and that
//! the refusal quotes the name the holder publishes.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::lifecycle::{
    assert_published_cname, assert_reserved_cname, Emulator, SOLUTION_STACK, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "reserved-name-app";

/// One prefix, asked about and then taken.
struct Row {
    case: &'static str,
    /// The `CNAMEPrefix` the launch states, which the reported name must carry as
    /// its leading label.
    prefix: String,
    /// The Region the calls are signed for, which the name must carry as its second
    /// label.
    region: &'static str,
    /// The environment the launch that TAKES the prefix creates.
    environment: &'static str,
    /// The environment a second launch, the refused one, asks for.
    contender: &'static str,
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix of letters and hyphens",
            prefix: "reserved-name-site".to_string(),
            region: TEST_REGION,
            environment: "reserved-plain",
            contender: "reserved-plain-again",
        },
        Row {
            case: "the shortest prefix the model admits",
            prefix: "abcd".to_string(),
            region: TEST_REGION,
            environment: "reserved-short",
            contender: "reserved-short-again",
        },
        Row {
            case: "the longest prefix the model admits",
            prefix: "z".repeat(63),
            region: TEST_REGION,
            environment: "reserved-long",
            contender: "reserved-long-again",
        },
        Row {
            case: "digits only",
            prefix: "12345".to_string(),
            region: TEST_REGION,
            environment: "reserved-digits",
            contender: "reserved-digits-again",
        },
        Row {
            case: "a mixed-case prefix, folded into one label",
            prefix: "Reserved-MIXED".to_string(),
            region: TEST_REGION,
            environment: "reserved-mixed",
            contender: "reserved-mixed-again",
        },
        Row {
            case: "another Region",
            prefix: "reserved-name-site".to_string(),
            region: "eu-central-1",
            environment: "reserved-elsewhere",
            contender: "reserved-elsewhere-again",
        },
        Row {
            case: "a Region whose name has three parts",
            prefix: "reserved-name-site".to_string(),
            region: "ap-southeast-2",
            environment: "reserved-three-parts",
            contender: "reserved-three-parts-again",
        },
    ]
}

/// The `FullyQualifiedCNAME` the report names for `prefix` in `region`, which only a
/// prefix that is still free has one of.
async fn reported_name(emulator: &Emulator, case: &str, region: &str, prefix: &str) -> String {
    let answer = emulator
        .call_in_region(region, "CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.expect("Available", case),
        "true",
        "case {case:?}: nothing holds {prefix:?} in {region} yet, got {}",
        answer.body
    );
    answer.expect("FullyQualifiedCNAME", case).to_string()
}

/// Launch `environment` under the fixture application, taking `prefix`, and answer
/// the whole answer so the caller can state what it expected of it.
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

/// RULE: the prefix a free prefix is reported to reserve is the prefix the
/// environment taking it publishes a name for, and the name a launch asking for the
/// prefix once it is held is refused for is that published name — one prefix, one
/// reservation, three reads.
#[tokio::test]
async fn the_name_a_prefix_reserves_is_the_one_a_later_launch_is_refused_for() {
    let emulator = Emulator::new();

    for row in rows() {
        let created = emulator
            .call_in_region(
                row.region,
                "CreateApplication",
                &[("ApplicationName", APPLICATION)],
            )
            .await;
        assert!(
            created.status == 200 || created.error_code() == "InvalidParameterValue",
            "case {:?}: expected the fixture application, got {} and body {}",
            row.case,
            created.status,
            created.body
        );

        // What the report hands a client while the prefix is still free.
        let reserved = reported_name(&emulator, row.case, row.region, &row.prefix).await;
        assert_reserved_cname(row.case, &reserved, row.region, &row.prefix);

        // The launch that TAKES the prefix, which publishes the name it carries for
        // it — in its own answer, since the prefix it states is the one it takes —
        // and reads back with it.
        let launched = launch(&emulator, row.region, row.environment, &row.prefix).await;
        assert_eq!(
            launched.status, 200,
            "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
            row.case, launched.status, launched.body
        );
        let environment_id = launched.expect("EnvironmentId", row.case).to_string();
        let published = launched.expect("CNAME", row.case).to_string();
        assert_published_cname(row.case, &published);
        // The NAME that environment carries for the prefix it took: one prefix,
        // one reservation, however it is read. It leads with the same prefix in
        // the same Region as the value the report handed out while the prefix was
        // free.
        let held = eb::state::published_environment_cname(row.region, &row.prefix, &environment_id);
        assert_eq!(
            eb::state::environment_address_parts(&held),
            eb::state::environment_address_parts(&reserved),
            "case {:?}: the environment taking the prefix carries a name for the prefix it was \
             reported to reserve, got body {}",
            row.case,
            launched.body
        );
        let described = emulator
            .call_in_region(
                row.region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.environment)],
            )
            .await;
        assert_eq!(
            described.value("Environments/member/CNAME"),
            Some(published.as_str()),
            "case {:?}: every read of the environment reports that one name, got body {}",
            row.case,
            described.body
        );

        // And the one that asks for it afterwards, refused for the value the
        // holder PUBLISHES: one prefix in one Region is one reservation, and the
        // refusal names what a client already holds for the environment blocking
        // it.
        let refused = launch(&emulator, row.region, row.contender, &row.prefix).await;
        assert_eq!(
            refused.status, 400,
            "case {:?}: expected the launch to be refused a prefix an environment holds, got {} \
             and body {}",
            row.case, refused.status, refused.body
        );
        let expected = format!("DNS name ({published}) is not available.");
        assert_eq!(
            refused.error_message(),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            refused.error_message()
        );
    }
}
