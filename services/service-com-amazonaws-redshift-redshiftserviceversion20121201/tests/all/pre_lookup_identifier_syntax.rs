// SPDX-License-Identifier: CC0-1.0

//! An identifier an operation RESOLVES is judged on its own syntax before
//! anything is looked up, end to end over the awsQuery wire.
//!
//! The RULE every case here asserts: an operation that resolves a
//! caller-supplied identifier against this service's store first holds that value
//! to the syntax its KIND of identifier is documented or modelled to have — the
//! documented maximum length and grammar of a cluster identifier, the documented
//! maximum length of a parameter group name, the minted UUID form of a
//! reserved-node id, the ARN fields of an integration ARN, the cursor form of a
//! page marker — and refuses a value outside it with HTTP 400
//! `InvalidParameterValue` carrying that kind's own fixed sentence, which echoes
//! nothing of the value. Only a value the syntax ADMITS reaches the lookup, where
//! one naming nothing is the resource's own not-found fault. So the two answers
//! are told apart by the request alone: a malformed parameter is never reported as
//! a missing resource.
//!
//! The sentence names the parameter the way the validator that judged it reports
//! it, which is a per-operation attribute: most operations name the member as the
//! model does, while the paths judged by the check shared with the rest of the RDS
//! family name it under that family's member, in the spelling that path answers
//! with.
//!
//! The rows span what the rule generalises over: the identifier KIND, the
//! operation that resolves it (reads, mutations and credential issuance), the name
//! that operation's validator reports, the way the value breaks the syntax (past
//! the maximum length, outside the grammar, outside the modelled expression), and
//! the ADMITTED values either side of each refusal. The expected sentences are
//! spelled out in this suite rather than taken from the crate under test, so
//! wording that drifts fails here.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, invalid_marker_message, Answer, Emulator};

/// The error code this service answers a parameter it cannot honour with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The fixed sentence a value past an identifier's documented maximum is refused
/// with: the parameter the validator names and the maximum are its only variable
/// parts.
fn too_long_message(parameter: &str, max_len: usize) -> String {
    format!(
        "The parameter {parameter} is not a valid identifier because it is longer than {max_len} \
         characters."
    )
}

/// The fixed sentence a value outside the identifier GRAMMAR is refused with.
fn invalid_identifier_message(parameter: &str) -> String {
    format!(
        "The parameter {parameter} is not a valid identifier. Identifiers must begin with a \
         letter; must contain only ASCII letters, digits, and hyphens; and must not end with a \
         hyphen or contain two consecutive hyphens."
    )
}

/// The fixed sentence a value that is not one of the UUID-shaped identifiers this
/// service mints is refused with.
fn malformed_uuid_message(parameter: &str) -> String {
    format!(
        "The parameter {parameter} is not a valid identifier. Identifiers must be valid UUID \
         strings of the form 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' where 'x' is an ASCII \
         character a-f or 0-9."
    )
}

/// The fixed sentence an `IntegrationArn` outside its modelled syntax is refused
/// with: no part of it is variable.
const INVALID_INTEGRATION_ARN: &str =
    "The integration ARN is not valid. Provide another ARN and try again.";

/// A well-formed identifier of exactly `len` characters: a leading letter and then
/// alphanumerics, which every grammar below admits.
fn name_of_length(len: usize) -> String {
    std::iter::once('c')
        .chain(std::iter::repeat_n('x', len - 1))
        .collect()
}

/// Which of the two identifier sentences a value is refused with.
#[derive(Debug, Clone, Copy)]
enum Refusal {
    /// Past the documented maximum length.
    TooLong,
    /// Inside the maximum length but outside the identifier grammar.
    OutsideGrammar,
}

/// POST one action with owned parameters.
async fn call(emulator: &Emulator, action: &str, params: &[(String, String)]) -> Answer {
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call(action, &borrowed).await
}

/// Call `action` naming one cluster identifier, with the row's other parameters.
async fn ask_about_cluster(
    emulator: &Emulator,
    action: &str,
    extra: &[(&str, &str)],
    identifier: &str,
) -> Answer {
    let mut params: Vec<(String, String)> =
        vec![("ClusterIdentifier".to_string(), identifier.to_string())];
    params.extend(
        extra
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    );
    call(emulator, action, &params).await
}

/// One row of [`CLUSTER_SCOPED`]: the operation, the name its validator reports
/// the offending parameter under, and the other members its request has to carry.
type ClusterScopedRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The operations that RESOLVE a `ClusterIdentifier`, each with the NAME its own
/// validator reports the offending parameter under and the other members the
/// request has to carry to reach that validator: the ones the recorded
/// divergences were filed about, the reads that take the identifier as a filter,
/// the mutations, and the credential issuance.
///
/// The reported name is a per-operation attribute: most operations name the
/// member as the model does, while the paths judged by the validator shared with
/// the rest of the RDS family name it under that family's member, in the spelling
/// that path answers with.
const CLUSTER_SCOPED: &[ClusterScopedRow] = &[
    ("ResumeCluster", "ClusterIdentifier", &[]),
    ("PauseCluster", "ClusterIdentifier", &[]),
    (
        "ModifyClusterSnapshotSchedule",
        "ClusterIdentifier",
        &[("ScheduleIdentifier", "nightly-schedule")],
    ),
    ("RebootCluster", "DBInstanceIdentifer", &[]),
    ("ResizeCluster", "DBInstanceIdentifier", &[]),
    ("DescribeClusters", "DBInstanceIdentifier", &[]),
    ("DescribeResize", "ClusterIdentifier", &[]),
    ("DescribeClusterDbRevisions", "ClusterIdentifier", &[]),
    ("DescribeUsageLimits", "ClusterIdentifier", &[]),
    ("DescribeEndpointAccess", "ClusterIdentifier", &[]),
    ("DescribeEndpointAuthorization", "ClusterIdentifier", &[]),
    ("DescribeTableRestoreStatus", "ClusterIdentifier", &[]),
    ("ListRecommendations", "ClusterIdentifier", &[]),
    ("ModifyClusterIamRoles", "ClusterIdentifier", &[]),
    ("ModifyCluster", "ClusterIdentifier", &[]),
    ("ModifyClusterMaintenance", "ClusterIdentifier", &[]),
    (
        "ModifyClusterDbRevision",
        "ClusterIdentifier",
        &[("RevisionTarget", "1.0.21262")],
    ),
    ("RotateEncryptionKey", "ClusterIdentifier", &[]),
    ("CancelResize", "ClusterIdentifier", &[]),
    ("FailoverPrimaryCompute", "ClusterIdentifier", &[]),
    ("DisableLogging", "ClusterIdentifier", &[]),
    (
        "DeleteCluster",
        "ClusterIdentifier",
        &[("SkipFinalClusterSnapshot", "true")],
    ),
    (
        "DescribeNodeConfigurationOptions",
        "ClusterIdentifier",
        &[("ActionType", "resize-cluster")],
    ),
];

#[tokio::test]
async fn a_cluster_identifier_outside_its_documented_syntax_is_refused_before_the_lookup() {
    let emulator = Emulator::new();
    // One cluster that IS there, so the refusals below are the syntax check and
    // not an "every request is refused" artefact.
    let present = emulator.create_minimal("syntax-order-present").await;
    assert_eq!(
        present.status, 200,
        "case seed syntax-order-present: expected 200, got {} with body {}",
        present.status, present.body
    );

    // The documented maximum of a cluster identifier, read off the rule the crate
    // states it on rather than restated here.
    let max_len = state::CLUSTER_IDENTIFIER_RULE.max_len;

    // The forms a value can be outside the syntax in, and WHICH of the two
    // sentences each is refused with: the LENGTH is judged first, so a value
    // breaking both carries the length sentence.
    let malformed: Vec<(&str, String, Refusal)> = vec![
        (
            "one character past the maximum",
            name_of_length(max_len + 1),
            Refusal::TooLong,
        ),
        (
            "far past the maximum",
            name_of_length(max_len + 192),
            Refusal::TooLong,
        ),
        (
            "past the maximum and ending in a hyphen",
            format!("{}-", name_of_length(max_len)),
            Refusal::TooLong,
        ),
        (
            "an underscore",
            "has_underscore".to_string(),
            Refusal::OutsideGrammar,
        ),
        (
            "a trailing hyphen",
            "trailing-hyphen-".to_string(),
            Refusal::OutsideGrammar,
        ),
        (
            "two consecutive hyphens",
            "double--hyphen".to_string(),
            Refusal::OutsideGrammar,
        ),
        (
            "a leading digit",
            "7leading-digit".to_string(),
            Refusal::OutsideGrammar,
        ),
        ("a dot", "dot.name".to_string(), Refusal::OutsideGrammar),
    ];

    for (action, parameter, extra) in CLUSTER_SCOPED {
        for (why, identifier, refusal) in &malformed {
            let case = format!("{action} with {why}");
            // Each operation's validator names the parameter the way that
            // operation reports it, so the expected sentence is assembled from
            // the row's own name.
            let expected = match refusal {
                Refusal::TooLong => too_long_message(parameter, max_len),
                Refusal::OutsideGrammar => invalid_identifier_message(parameter),
            };
            let answer = ask_about_cluster(&emulator, action, extra, identifier).await;
            assert_refusal(&case, &answer, 400, INVALID_PARAMETER_VALUE, &expected);
            // The sentence is fixed text: nothing of the value reaches it, so a
            // caller matching it sees the same sentence whatever it sent.
            let message = answer.text("Message").unwrap_or_default();
            assert!(
                !message.contains(identifier.as_str()),
                "case {case}: expected the refusal to carry nothing of the value, got {message:?}"
            );
        }

        // A value the syntax ADMITS takes the other branch: the lookup's own
        // fault. The rows span both bounds the grammar admits and the case, none
        // of which this account holds a cluster under.
        for (why, identifier) in [
            ("a plain absent name", "no-such-cluster".to_string()),
            ("the shortest absent name", name_of_length(1)),
            ("an absent name at the maximum", name_of_length(max_len)),
            ("an absent name in mixed case", "No-Such-Cluster".to_string()),
        ] {
            let case = format!("{action} with {why}");
            let answer = ask_about_cluster(&emulator, action, extra, &identifier).await;
            assert_eq!(
                (answer.status, answer.error_code().as_deref()),
                (404, Some("ClusterNotFound")),
                "case {case}: expected 404 / ClusterNotFound, got {} / {:?} with body {}",
                answer.status,
                answer.error_code(),
                answer.body
            );
        }
    }
}

#[tokio::test]
async fn a_resolved_parameter_group_name_is_refused_past_its_documented_maximum() {
    let emulator = Emulator::new();

    // The documented maximum of a cluster parameter group name, read off the rule
    // the crate states it on. The validator reports the member under the name the
    // shared RDS-family validator carries it under.
    let max_len = state::PARAMETER_GROUP_NAME_RULE.max_len;
    let expected = too_long_message("DBParameterGroupName", max_len);

    // Every operation that RESOLVES a group name against the store, with the other
    // members each needs to reach its own validator.
    let resolvers: &[(&str, &[(&str, &str)])] = &[
        ("DescribeClusterParameterGroups", &[]),
        ("DescribeClusterParameters", &[]),
        ("DeleteClusterParameterGroup", &[]),
        (
            "ModifyClusterParameterGroup",
            &[
                ("Parameters.Parameter.1.ParameterName", "enable_user_activity_logging"),
                ("Parameters.Parameter.1.ParameterValue", "true"),
            ],
        ),
    ];

    for (action, extra) in resolvers {
        for (why, name) in [
            ("one character past the maximum", name_of_length(max_len + 1)),
            ("far past the maximum", name_of_length(max_len + 128)),
        ] {
            let case = format!("{action} with {why}");
            let mut params: Vec<(String, String)> =
                vec![("ParameterGroupName".to_string(), name.clone())];
            params.extend(
                extra
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string())),
            );
            let answer = call(&emulator, action, &params).await;
            assert_refusal(&case, &answer, 400, INVALID_PARAMETER_VALUE, &expected);
            let message = answer.text("Message").unwrap_or_default();
            assert!(
                !message.contains(name.as_str()),
                "case {case}: expected the refusal to carry nothing of the value, got {message:?}"
            );
        }

        // A name the length admits reaches the lookup — including one carrying a
        // dot, the form this service's OWN default groups are named in, which is
        // why the resolve paths judge the length and not the identifier grammar.
        for (why, name) in [
            ("an absent name", "no-such-group".to_string()),
            (
                "the default group of a family no version publishes",
                "default.redshift-9.9".to_string(),
            ),
            ("an absent name at the maximum", name_of_length(max_len)),
        ] {
            let case = format!("{action} with {why}");
            let mut params: Vec<(String, String)> =
                vec![("ParameterGroupName".to_string(), name.clone())];
            params.extend(
                extra
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string())),
            );
            let answer = call(&emulator, action, &params).await;
            assert_eq!(
                (answer.status, answer.error_code().as_deref()),
                (404, Some("ClusterParameterGroupNotFound")),
                "case {case}: expected 404 / ClusterParameterGroupNotFound, got {} / {:?} with \
                 body {}",
                answer.status,
                answer.error_code(),
                answer.body
            );
        }
    }
}

#[tokio::test]
async fn a_reserved_node_id_that_is_not_a_minted_uuid_is_refused_before_the_lookup() {
    let emulator = Emulator::new();
    let expected = malformed_uuid_message("ReservedNodeId");

    // The forms a value can fail the minted 8-4-4-4-12 lower-case hexadecimal
    // form in: a group of the wrong width, a character outside the hexadecimal
    // alphabet, the wrong number of groups, and no groups at all.
    for (why, value) in [
        (
            "a last group one character too long",
            "d0b0a366-0b5b-fe00-511a-911b115b61390",
        ),
        (
            "a last group one character too short",
            "d0b0a366-0b5b-fe00-511a-911b115b613",
        ),
        (
            "a hexadecimal digit out of range",
            "d0b0a366-0b5b-fe00-511a-911b115b613g",
        ),
        (
            "upper-case hexadecimal",
            "D0B0A366-0B5B-FE00-511A-911B115B6139",
        ),
        ("one group too few", "d0b0a366-0b5b-fe00-911b115b6139"),
        ("no groups at all", "reserved-node-1"),
        ("a plain word", "nonsense"),
    ] {
        let case = format!("DescribeReservedNodes with {why}");
        let answer = emulator
            .call("DescribeReservedNodes", &[("ReservedNodeId", value)])
            .await;
        assert_refusal(&case, &answer, 400, INVALID_PARAMETER_VALUE, &expected);
        let message = answer.text("Message").unwrap_or_default();
        assert!(
            !message.contains(value),
            "case {case}: expected the refusal to carry nothing of the value, got {message:?}"
        );
    }

    // A value of the minted form reaches the lookup, where one this account holds
    // no reservation under is the reservation's own not-found fault.
    for (why, value) in [
        ("all zeroes", "00000000-0000-0000-0000-000000000000"),
        ("all f", "ffffffff-ffff-ffff-ffff-ffffffffffff"),
        ("a mixed value", "d0b0a366-0b5b-fe00-511a-911b115b6139"),
    ] {
        let case = format!("DescribeReservedNodes with {why}");
        let answer = emulator
            .call("DescribeReservedNodes", &[("ReservedNodeId", value)])
            .await;
        assert_eq!(
            (answer.status, answer.error_code().as_deref()),
            (404, Some("ReservedNodeNotFound")),
            "case {case}: expected 404 / ReservedNodeNotFound, got {} / {:?} with body {}",
            answer.status,
            answer.error_code(),
            answer.body
        );
    }

    // The unfiltered read is still served, so the refusals above are the member
    // and not the operation.
    let listed = emulator.call("DescribeReservedNodes", &[]).await;
    assert_eq!(
        listed.status, 200,
        "case DescribeReservedNodes with no filter: expected 200, got {} with body {}",
        listed.status, listed.body
    );
}

/// An integration ARN assembled field by field, so a row can put one field
/// outside its own form while leaving every other one well formed.
fn integration_arn(partition: &str, service: &str, region: &str, account: &str) -> String {
    format!("arn:{partition}:{service}:{region}:{account}:integration:{INTEGRATION_ID}")
}

/// An identifier of the 8-4-4-4-12 lower-case hexadecimal form the modelled
/// expression pins an integration's own id to.
const INTEGRATION_ID: &str = "ffffffff-ffff-ffff-ffff-ffffffffffff";

#[tokio::test]
async fn an_integration_arn_that_is_no_integrations_arn_is_refused_before_the_lookup() {
    let emulator = Emulator::new();

    // The rows differ along WHICH field of the ARN is not the field it has to be:
    // the Region, the account, the service namespace. Each satisfies the member's
    // modelled expression — which leaves those fields open — so each reaches the
    // handler, and each names a resource no AWS service could hold.
    let malformed: Vec<(String, String)> = vec![
        (
            "a Region field longer than any Region".to_string(),
            integration_arn("aws", "redshift", &"x".repeat(40), "000000000000"),
        ),
        (
            "a Region field of padded digits".to_string(),
            integration_arn("aws", "redshift", &"9".repeat(64), "000000000000"),
        ),
        (
            "an account field of too few digits".to_string(),
            integration_arn("aws", "redshift", "us-west-2", "1234"),
        ),
        (
            "an account field of too many digits".to_string(),
            integration_arn("aws", "redshift", "us-west-2", &"0".repeat(64)),
        ),
        (
            "a service field longer than any namespace".to_string(),
            integration_arn("aws", &"x".repeat(80), "us-west-2", "000000000000"),
        ),
        (
            "a service field carrying a further field".to_string(),
            integration_arn("aws", "redshift:extra", "us-west-2", "000000000000"),
        ),
    ];

    for (why, value) in &malformed {
        let case = format!("DescribeInboundIntegrations with {why}");
        assert!(
            value.chars().count() <= state::INTEGRATION_ARN_MAX_LEN,
            "case {case}: the row must stay inside the modelled maximum, got {}",
            value.chars().count()
        );
        let answer = emulator
            .call("DescribeInboundIntegrations", &[("IntegrationArn", value)])
            .await;
        assert_refusal(
            &case,
            &answer,
            400,
            INVALID_PARAMETER_VALUE,
            INVALID_INTEGRATION_ARN,
        );
        let message = answer.text("Message").unwrap_or_default();
        assert!(
            !message.contains(value.as_str()),
            "case {case}: expected the refusal to carry nothing of the value, got {message:?}"
        );
    }

    // A value outside the member's modelled EXPRESSION or its modelled maximum
    // LENGTH never reaches the lookup either: the constraints the model publishes
    // are applied in front of every handler, so each of these is a refused request
    // rather than a missing integration.
    for (why, value) in [
        ("no arn prefix at all", "integration-1".to_string()),
        (
            "the wrong resource type",
            "arn:aws:redshift:us-west-2:000000000000:cluster:some-cluster".to_string(),
        ),
        (
            "an identifier that is not 8-4-4-4-12 hexadecimal",
            "arn:aws:redshift:us-west-2:000000000000:integration:not-a-uuid".to_string(),
        ),
        (
            "a value past the modelled maximum length",
            integration_arn(
                "aws",
                &"x".repeat(state::INTEGRATION_ARN_MAX_LEN),
                "us-west-2",
                "000000000000",
            ),
        ),
    ] {
        let case = format!("DescribeInboundIntegrations with {why}");
        let answer = emulator
            .call("DescribeInboundIntegrations", &[("IntegrationArn", &value)])
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected 400, got {} / {:?} with body {}",
            answer.status,
            answer.error_code(),
            answer.body
        );
    }

    // An ARN whose every field IS the field it has to be reaches the lookup, where
    // one naming no integration is the integration's own not-found fault. The rows
    // span the partition, the producing service — an inbound integration is
    // reported to its target by whichever service produced it — and the
    // partition-global spelling, whose Region and account fields are empty.
    for (why, value) in [
        (
            "an ARN of this control plane",
            integration_arn("aws", "redshift", "us-west-2", "000000000000"),
        ),
        (
            "an ARN of another producing service",
            integration_arn("aws", "dynamodb", "eu-central-1", "123456789012"),
        ),
        (
            "an ARN of another partition",
            integration_arn("aws-us-gov", "redshift", "us-gov-west-1", "000000000000"),
        ),
        (
            "an ARN with no Region and no account",
            integration_arn("aws", "redshift", "", ""),
        ),
    ] {
        let case = format!("DescribeInboundIntegrations with {why}");
        let answer = emulator
            .call("DescribeInboundIntegrations", &[("IntegrationArn", &value)])
            .await;
        assert_eq!(
            (answer.status, answer.error_code().as_deref()),
            (404, Some("IntegrationNotFoundFault")),
            "case {case}: expected 404 / IntegrationNotFoundFault, got {} / {:?} with body {}",
            answer.status,
            answer.error_code(),
            answer.body
        );
    }

    // The unfiltered read is still served, so the refusals above are the member
    // and not the operation.
    let listed = emulator.call("DescribeInboundIntegrations", &[]).await;
    assert_eq!(
        listed.status, 200,
        "case DescribeInboundIntegrations with no filter: expected 200, got {} with body {}",
        listed.status, listed.body
    );
}

#[tokio::test]
async fn a_marker_no_cursor_of_this_service_could_be_is_refused_before_the_page_is_cut() {
    let emulator = Emulator::new();

    // Every paginated read recorded refusing such a cursor shares one pager, so the
    // rule is asserted across the operations whose pages are cut by it.
    // `DescribeClusters` pages under its own window, where such a cursor is served
    // as the sequence's empty end (`crate::describe_clusters_identifier_filter`).
    let paginated = [
        "DescribeReservedNodes",
        "DescribeClusterParameterGroups",
        "DescribeUsageLimits",
        "DescribeSnapshotCopyGrants",
    ];

    // A cursor this service issues is an offset, a separator and a short tag, so
    // none of these could have come from its pager. The rows differ along the
    // alphabet, the FORM of the forgery (a digest, a bare offset, an offset under
    // a forged tag, a word) and the length, from a handful of characters to the
    // kilobytes a corrupted cursor can carry.
    let unplaceable = [
        ("a repeated hexadecimal digest", "2a13edda77ba6298".repeat(10)),
        ("a long run of one letter", "a".repeat(64)),
        ("a long run of digits", "7".repeat(120)),
        (
            "a cursor of several kilobytes",
            "b792c425a18119e9f01d11ae46da9d9d".repeat(128),
        ),
        ("not a cursor at all", "bogus".to_string()),
        ("a bare offset", "4".to_string()),
        ("an offset with a forged tag", "4.deadbeef".to_string()),
    ];

    for action in paginated {
        for (why, cursor) in &unplaceable {
            let case = format!("{action} with {why}");
            let answer = emulator.call(action, &[("Marker", cursor)]).await;
            assert_refusal(
                &case,
                &answer,
                400,
                INVALID_PARAMETER_VALUE,
                &invalid_marker_message(cursor),
            );
        }

        // The read itself is served when it carries no cursor, so the refusals
        // above are the member and not the operation.
        let listed = emulator.call(action, &[]).await;
        assert_eq!(
            listed.status, 200,
            "case {action} with no cursor: expected 200, got {} with body {}",
            listed.status, listed.body
        );
    }
}
