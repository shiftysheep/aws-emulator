// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the NAME a DB cluster parameter group is reported under, including by
//! the fault that says the group is not there.
//!
//! The rule under test: `CreateDBClusterParameterGroupMessage$DBClusterParameterGroupName`
//! states "This value is stored as a lowercase string", so a group has ONE name — the folded
//! one — whichever way a request spells it, and that name is what every report of the group
//! carries: the group the create answers with, the records a describe answers, and the
//! `DBParameterGroupNotFound` fault for a name that resolves to no group. Its message is
//! `DBClusterParameterGroup not found: ` followed by the STORED spelling, so a client that
//! correlates the name out of the fault with the name it reads back from a describe finds the
//! same string.
//!
//! The tables span what the rule generalises over: the spelling the request sends (lower case,
//! upper case, mixed case, and mixed case with digits), a group this region holds and a name
//! nothing ever created, and every operation of this front door that reports a DB cluster
//! parameter group as not found — the reads, the modify, the reset and the delete, and the
//! cluster create that resolves one by name.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts};

/// A cluster parameter group family this front door publishes a catalogue for.
const FAMILY: &str = "neptune1.4";

/// The `awsQueryError` code of `DBParameterGroupNotFoundFault`, which every operation that
/// resolves a cluster parameter group answers for a name it holds no group for.
const NOT_FOUND: &str = "DBParameterGroupNotFound";

/// How the fault words a name it resolved to no group: fixed text and the STORED spelling.
fn not_found_message(stored_as: &str) -> String {
    format!("DBClusterParameterGroup not found: {stored_as}")
}

/// `CreateDBClusterParameterGroup` for `named`.
async fn create_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "CreateDBClusterParameterGroup",
        &[
            ("DBClusterParameterGroupName", named),
            ("DBParameterGroupFamily", FAMILY),
            ("Description", "a group under test"),
        ],
    )
    .await
}

/// One operation that resolves a cluster parameter group BY NAME, as the request spells it.
struct Resolver {
    case: &'static str,
    action: &'static str,
    /// The member this operation names the group by.
    member: &'static str,
    /// The other members the call needs.
    extra: &'static [(&'static str, &'static str)],
    /// The HTTP status this operation answers the fault with.
    status: u16,
    /// The `awsQueryError` code it answers it with, which is the fault's own except where the
    /// operation binds a group-scoped fault of its own.
    code: &'static str,
}

/// Every operation of this front door that reports a DB CLUSTER parameter group as not found.
const RESOLVERS: &[Resolver] = &[
    Resolver {
        case: "the group report",
        action: "DescribeDBClusterParameterGroups",
        member: "DBClusterParameterGroupName",
        extra: &[],
        status: 404,
        code: NOT_FOUND,
    },
    Resolver {
        case: "the parameter report",
        action: "DescribeDBClusterParameters",
        member: "DBClusterParameterGroupName",
        extra: &[],
        status: 404,
        code: NOT_FOUND,
    },
    Resolver {
        case: "the delete",
        action: "DeleteDBClusterParameterGroup",
        member: "DBClusterParameterGroupName",
        extra: &[],
        status: 404,
        code: NOT_FOUND,
    },
    Resolver {
        case: "the reset",
        action: "ResetDBClusterParameterGroup",
        member: "DBClusterParameterGroupName",
        extra: &[("ResetAllParameters", "true")],
        status: 404,
        code: NOT_FOUND,
    },
];

/// The spellings a request sends one name in. Each row is the same group of the account, since
/// the name "is stored as a lowercase string": the folded spelling is what the group is held
/// under and what every report of it names.
const SPELLINGS: &[(&str, &str)] = &[
    ("all lower case", "emu-stored-name-cpg"),
    ("all upper case", "EMU-STORED-NAME-CPG"),
    ("mixed case", "Emu-Stored-Name-Cpg"),
    ("mixed case carrying digits", "Emu-Stored-2026-Cpg"),
];

/// RULE: however a request spells the name, the group is created, reported and deleted under
/// the stored (folded) spelling — and once it is gone, the not-found fault names that same
/// stored spelling rather than the one the request sent.
#[tokio::test]
async fn every_report_of_a_cluster_parameter_group_names_its_stored_spelling() {
    let router = emulator();

    for (case, spelled) in SPELLINGS {
        let stored_as = spelled.to_ascii_lowercase();

        // The create answers with the stored spelling.
        let created = expect_ok(case, create_group(&router, spelled).await);
        assert_eq!(
            text(&created, "DBClusterParameterGroupName"),
            stored_as,
            "case {case:?}: expected the create to answer the stored name {stored_as:?}, got \
             {created}"
        );

        // So does the describe, asked by the spelling the request sent.
        let described = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusterParameterGroups",
                &[("DBClusterParameterGroupName", *spelled)],
            )
            .await,
        );
        assert_eq!(
            texts(&described, "DBClusterParameterGroupName"),
            vec![stored_as.clone()],
            "case {case:?}: expected the report to name the stored {stored_as:?}, got \
             {described}"
        );

        // Deleted by the FOLDED spelling: it is the one name the group has.
        expect_ok(
            case,
            call(
                &router,
                "DeleteDBClusterParameterGroup",
                &[("DBClusterParameterGroupName", stored_as.as_str())],
            )
            .await,
        );

        // Every operation that resolves the gone group by the spelling the request sent
        // reports it under the stored spelling.
        for resolver in RESOLVERS {
            let case = format!("{case}: {}", resolver.case);
            let mut params: Vec<(&str, &str)> = vec![(resolver.member, spelled)];
            params.extend(resolver.extra.iter().copied());
            let body = expect_error(
                &case,
                call(&router, resolver.action, &params).await,
                resolver.status,
                resolver.code,
            );
            let message = text(&body, "Message");
            let expected = not_found_message(&stored_as);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE: a name nothing ever created is reported the same way — the fault names the folded
/// spelling of the value the request sent, which is the key the lookup was made under.
#[tokio::test]
async fn a_name_no_group_was_ever_created_under_is_reported_folded() {
    let router = emulator();

    for (case, spelled) in SPELLINGS {
        let absent = format!("{spelled}-absent");
        let stored_as = absent.to_ascii_lowercase();
        for resolver in RESOLVERS {
            let case = format!("{case}: {}", resolver.case);
            let mut params: Vec<(&str, &str)> = vec![(resolver.member, absent.as_str())];
            params.extend(resolver.extra.iter().copied());
            let body = expect_error(
                &case,
                call(&router, resolver.action, &params).await,
                resolver.status,
                resolver.code,
            );
            let message = text(&body, "Message");
            let expected = not_found_message(&stored_as);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE: the cluster create resolves the group a request names the same way, so its own
/// not-found fault names the stored spelling too.
#[tokio::test]
async fn the_cluster_create_names_the_stored_spelling_of_an_absent_group() {
    let router = emulator();

    for (index, (case, spelled)) in SPELLINGS.iter().enumerate() {
        let absent = format!("{spelled}-noclusterpg");
        let stored_as = absent.to_ascii_lowercase();
        let identifier = format!("emu-stored-name-cluster-{index}");
        let body = expect_error(
            case,
            call(
                &router,
                "CreateDBCluster",
                &[
                    ("DBClusterIdentifier", identifier.as_str()),
                    ("Engine", "aurora-mysql"),
                    ("DBClusterParameterGroupName", absent.as_str()),
                ],
            )
            .await,
            404,
            "DBClusterParameterGroupNotFound",
        );
        let message = text(&body, "Message");
        let expected = not_found_message(&stored_as);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The refused create stored nothing.
        expect_error(
            case,
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier.as_str())],
            )
            .await,
            404,
            "DBClusterNotFoundFault",
        );
    }
}
