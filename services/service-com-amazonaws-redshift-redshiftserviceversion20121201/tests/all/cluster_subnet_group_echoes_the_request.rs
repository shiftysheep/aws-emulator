// SPDX-License-Identifier: CC0-1.0

//! What a cluster subnet group create ECHOES is what the request carried: the name the group
//! is reported under, and — when a `SubnetIds` entry names no subnet of the account — the
//! identifiers the refusal lists.
//!
//! Two rules, both about the create answering with the caller's own values rather than values
//! derived from them:
//!
//! * **A cluster subnet group is reported under exactly the name its create carried**, while
//!   the name is RESOLVED without regard to case: every spelling of a stored name names that
//!   one group, and every read of it — the create's own answer and
//!   `DescribeClusterSubnetGroups` alike — reports the spelling the create carried. That is
//!   what lets a caller that created a group under a name address it by that name and compare
//!   the two: a CloudFormation stack publishing a generated physical name for the group is the
//!   case that needs the two to agree.
//! * **An unusable `SubnetIds` entry is named back verbatim**: the refusal's variable part is
//!   the identifiers the request listed, character for character, so the caller is told which
//!   template value is at fault.
//!
//! The rows differ along what each rule generalises over: for the name, the case form it is
//! spelled in (capitalised, upper, mixed with digits, already lower) and the case form a later
//! read asks for; for the refusal, the FORM of the offending identifier (all zeros, hex
//! digits, the short eight-character form) and how many of them a request names.
//!
//! EC2 is mounted beside Amazon Redshift on ONE engine (the shared harness), so a subnet
//! exists here only because EC2 answered for it.

use crate::cluster_lifecycle::{all_text, Answer, Emulator};

/// `CreateClusterSubnetGroup` over `subnet_ids`, under `name`.
async fn create_group(emulator: &Emulator, name: &str, subnet_ids: &[String]) -> Answer {
    let mut params: Vec<(String, String)> = vec![
        ("ClusterSubnetGroupName".to_string(), name.to_string()),
        ("Description".to_string(), "the group under test".to_string()),
    ];
    for (index, subnet_id) in subnet_ids.iter().enumerate() {
        params.push((
            format!("SubnetIds.SubnetIdentifier.{}", index + 1),
            subnet_id.clone(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("CreateClusterSubnetGroup", &borrowed).await
}

/// One spelling of a group's name: the one a create carries, and the spellings a later read
/// asks for.
struct NameCase {
    case: &'static str,
    /// The name the create carries, which is the name every read must report.
    requested: &'static str,
    /// Spellings of that same name a later read addresses the group by, each of which names
    /// THIS group.
    spellings: &'static [&'static str],
}

/// The table the name rule is asserted over: the rows differ in the case form the create
/// spelled the name in, and each names the spellings a read may ask for.
const NAME_CASES: &[NameCase] = &[
    NameCase {
        case: "a capitalised name",
        requested: "Echoed-Subnets",
        spellings: &["Echoed-Subnets", "echoed-subnets", "ECHOED-SUBNETS"],
    },
    NameCase {
        case: "an upper-case name",
        requested: "UPPER-SUBNETS",
        spellings: &["UPPER-SUBNETS", "upper-subnets", "Upper-Subnets"],
    },
    NameCase {
        case: "a mixed-case name carrying digits",
        requested: "Group2Subnets3Here",
        spellings: &["Group2Subnets3Here", "group2subnets3here", "GROUP2SUBNETS3HERE"],
    },
    NameCase {
        case: "a name already in lower case",
        requested: "plain-subnets",
        spellings: &["plain-subnets", "PLAIN-SUBNETS", "Plain-Subnets"],
    },
];

#[tokio::test]
async fn a_subnet_group_is_reported_under_the_name_its_create_carried() {
    let emulator = Emulator::new();

    for row in NAME_CASES {
        let case = row.case;
        let subnet_ids = emulator.subnet_ids(case, 1).await;
        let created = create_group(&emulator, row.requested, &subnet_ids).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected 200, got {} with body {}",
            created.status, created.body
        );
        // The create's own answer reports the name as asked for.
        assert_eq!(
            created.text("ClusterSubnetGroupName").as_deref(),
            Some(row.requested),
            "case {case}: expected the create to report the requested name {:?}, got {:?}",
            row.requested,
            created.text("ClusterSubnetGroupName")
        );

        // ...and so does every read, however the read spells the name it asks about.
        for spelling in row.spellings {
            let described = emulator
                .call(
                    "DescribeClusterSubnetGroups",
                    &[("ClusterSubnetGroupName", spelling)],
                )
                .await;
            assert_eq!(
                described.status, 200,
                "case {case}, read as {spelling:?}: expected the group to resolve, got {} \
                 with body {}",
                described.status, described.body
            );
            assert_eq!(
                all_text(&described.body, "ClusterSubnetGroupName"),
                vec![row.requested.to_string()],
                "case {case}, read as {spelling:?}: expected exactly the group under the name \
                 its create carried, got body {}",
                described.body
            );
        }

        // The same rule decides IDENTITY: a second create spelling the name in another case
        // asks for the group that already exists.
        let repeat = create_group(
            &emulator,
            &row.requested.to_ascii_uppercase(),
            &subnet_ids,
        )
        .await;
        assert_eq!(
            (repeat.status, repeat.error_code().as_deref()),
            (400, Some("ClusterSubnetGroupAlreadyExists")),
            "case {case}: expected a second create in another case to be the group's own \
             already-exists fault, got {} with body {}",
            repeat.status,
            repeat.body
        );
    }
}

/// The fixed text of the refusal a `SubnetIds` list naming subnets the account does not have
/// earns, written out here rather than computed from the code under test. The one variable
/// part is the identifiers, comma-joined, exactly as the request spelled them.
fn invalid_subnets_refusal(requested: &[&str]) -> String {
    format!(
        "Some input subnets in :[{}] are invalid.",
        requested.join(",")
    )
}

/// The table the echo rule is asserted over: identifiers of the `subnet-` form EC2 mints no
/// subnet for, differing in the FORM of the identifier and in how many a request names.
///
/// The all-zero row matters on its own: a request may name an identifier whose digits happen
/// to read like other values this emulator carries, and the refusal still names the string the
/// request carried and nothing else.
const UNUSABLE_SUBNET_CASES: &[(&str, &[&str])] = &[
    ("one identifier of all zeros", &["subnet-0000000000000000"]),
    (
        "one identifier of hexadecimal digits",
        &["subnet-0a1b2c3d4e5f60718"],
    ),
    ("one identifier in the short form", &["subnet-0abc1234"]),
    (
        "two identifiers, both unusable",
        &["subnet-0000000000000000", "subnet-0ffffffffffffffff"],
    ),
];

#[tokio::test]
async fn an_unusable_subnet_is_named_back_exactly_as_the_request_spelled_it() {
    let emulator = Emulator::new();

    for (case, requested) in UNUSABLE_SUBNET_CASES {
        let subnet_ids: Vec<String> = requested.iter().map(|id| (*id).to_string()).collect();
        let refused = create_group(&emulator, "group-over-absent-subnets", &subnet_ids).await;
        assert_eq!(
            (refused.status, refused.error_code().as_deref()),
            (400, Some("InvalidParameterValue")),
            "case {case}: expected the create to be refused, got {} with body {}",
            refused.status,
            refused.body
        );
        let expected = invalid_subnets_refusal(requested);
        assert_eq!(
            refused.text("Message").as_deref(),
            Some(expected.as_str()),
            "case {case}: expected the refusal {expected:?}, got {:?}",
            refused.text("Message")
        );

        // Nothing was stored: the refusal is a refusal, not a create reported as one.
        let described = emulator
            .call(
                "DescribeClusterSubnetGroups",
                &[("ClusterSubnetGroupName", "group-over-absent-subnets")],
            )
            .await;
        assert_eq!(
            (described.status, described.error_code().as_deref()),
            (400, Some("ClusterSubnetGroupNotFoundFault")),
            "case {case}: expected no group to have been stored, got {} with body {}",
            described.status,
            described.body
        );
    }
}
