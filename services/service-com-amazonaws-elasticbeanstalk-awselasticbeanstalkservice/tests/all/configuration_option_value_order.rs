// SPDX-License-Identifier: CC0-1.0

//! The ORDER a configuration option's value list is published in, read over this
//! service's awsQuery surface.
//!
//! RULE: `ConfigurationOptionDescription$ValueOptions` — "if specified, values for the
//! configuration option are selected from this list"
//! (`smithy_query(operation="DescribeConfigurationOptions")`) — is reported in the
//! order the option reference publishes that list for that option, never sorted and
//! never in the order a map or a set happens to hold. A client that renders or
//! validates against the list (presenting the first entry as the narrowest or default
//! choice) is shown the list AWS shows.
//!
//! The rows are options of the published catalog whose documented order is NOT the
//! sorted one, so a serializer that sorted the list fails them: the managed-update
//! level (`patch | minor`, narrowest level first) and the two log retentions (the
//! retention periods in days, which ascend numerically rather than as text). Each row
//! names where its order comes from. A sorted list would satisfy an assertion written
//! over an alphabetical option, which is why none is a row here.
//!
//! What the rest of a description carries — its `DefaultValue`, `ChangeSeverity`,
//! `UserDefined` and `ValueType` — is `configuration_options.rs`'s subject; this suite
//! is about the ORDER of the value list alone.

use crate::lifecycle::{Emulator, SOLUTION_STACK};

/// One row: an option of the published catalog, and the value list AWS publishes for
/// it, in order.
struct Row {
    namespace: &'static str,
    option_name: &'static str,
    /// SOURCE: the "Configuration options" reference's own listing for this option.
    value_options: &'static [&'static str],
}

/// The rows. Every one of them has a published order that differs from the sorted
/// one, which is what makes the assertion about ORDER rather than about membership.
const ROWS: &[Row] = &[
    Row {
        // "UpdateLevel: the highest level of update to apply with managed platform
        // updates. Possible values: patch | minor" — narrowest level first.
        namespace: "aws:elasticbeanstalk:managedactions:platformupdate",
        option_name: "UpdateLevel",
        value_options: &["patch", "minor"],
    },
    Row {
        // "RetentionInDays: the number of days to keep the archived logs" — the
        // retention periods CloudWatch Logs publishes, which ascend as NUMBERS and so
        // read out of order as text (`120` before `14`).
        namespace: "aws:elasticbeanstalk:cloudwatch:logs",
        option_name: "RetentionInDays",
        value_options: LOG_RETENTION_IN_DAYS,
    },
    Row {
        // The same value set on the second log group an environment streams, so the
        // order is not a property of one catalog entry.
        namespace: "aws:elasticbeanstalk:cloudwatch:logs:health",
        option_name: "RetentionInDays",
        value_options: LOG_RETENTION_IN_DAYS,
    },
];

/// The retention periods both rows above publish, in the order the reference lists
/// them: ascending days. Written out here rather than read from the service, so the
/// suite states the order itself.
///
/// SOURCE: the "Configuration options" reference's `RetentionInDays` listing, which is
/// CloudWatch Logs' own set of retention periods.
const LOG_RETENTION_IN_DAYS: &[&str] = &[
    "1", "3", "5", "7", "14", "30", "60", "90", "120", "150", "180", "365", "400", "545", "731",
    "1827", "3653",
];

/// RULE: every option's value list is described in the order the reference publishes
/// it.
#[tokio::test]
async fn a_described_option_reports_its_value_list_in_the_published_order() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = &format!("{} / {}", row.namespace, row.option_name);
        let answer = emulator
            .call(
                "DescribeConfigurationOptions",
                &[
                    ("SolutionStackName", SOLUTION_STACK.as_str()),
                    ("Options.member.1.Namespace", row.namespace),
                    ("Options.member.1.OptionName", row.option_name),
                ],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from DescribeConfigurationOptions, got {} and body {}",
            answer.status, answer.body
        );
        let described = answer.elements_at("Options/member");
        assert_eq!(
            described.len(),
            1,
            "case {case:?}: expected exactly the option asked about, got {} in body {}",
            described.len(),
            answer.body
        );
        let reported: Vec<&str> = described[0].values_at("ValueOptions/member");
        assert_eq!(
            reported, row.value_options,
            "case {case:?}: expected the published value order {:?}, got {reported:?}",
            row.value_options
        );
        // The order is a fact of the option, not of the call: a second read reports it
        // the same way.
        let again = emulator
            .call(
                "DescribeConfigurationOptions",
                &[
                    ("SolutionStackName", SOLUTION_STACK.as_str()),
                    ("Options.member.1.Namespace", row.namespace),
                    ("Options.member.1.OptionName", row.option_name),
                ],
            )
            .await;
        let described_again = again.elements_at("Options/member");
        let read_again: Vec<&str> = described_again
            .first()
            .map(|option| option.values_at("ValueOptions/member"))
            .unwrap_or_default();
        assert_eq!(
            read_again, reported,
            "case {case:?}: expected the same order on a second read, got {read_again:?}"
        );
    }
}
