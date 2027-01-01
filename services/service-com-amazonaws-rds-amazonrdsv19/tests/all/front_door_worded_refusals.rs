// SPDX-License-Identifier: CC0-1.0

//! The refusals this front door WORDS ITSELF for a value whose domain it publishes, where the
//! model's own constraint would otherwise answer first with the framework's clause.
//!
//! Three rules, each asserted over a TABLE spanning what the rule generalises over rather than
//! over the one request any recording carried:
//!
//! * a value a request offers as the identifier of the GLOBAL DATABASE it creates, joins or
//!   renames onto is held to the rule the API publishes for one — at every member that carries
//!   such a value, in every operation that declares one — and refused with the sentence this
//!   front door words that class with, quoting the value the caller sent, however long it is and
//!   whichever clause it broke (the model's own `@length` and `@pattern` are both wider than that
//!   rule, so the values the modelled constraint refuses are a SUBSET of the ones the published
//!   rule does);
//! * a create that names a global database resolves THAT reference before the regional resources
//!   the cluster is placed in, so a client branching on `GlobalClusterNotFoundFault` is told
//!   about the global database it named whatever else of the request resolves;
//! * the apply method a parameter change asks for names one of the two methods whichever letter
//!   case it is spelled in — the change is then answered by the rule that method is about — while
//!   a value naming neither is refused by stating the two and the value the request carried.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so the assertions read
//! the XML the emulator itself answered with.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    published_cluster_parameters, ClusterParameterSpec, APPLY_TYPE_DYNAMIC, APPLY_TYPE_STATIC,
    MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN, PARAMETER_SOURCE_USER,
};
use crate::cluster_parameter_groups::{create_group as create_cluster_group, modify as modify_group};
use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts};
use crate::requests_aws_refuses::admitted_value;

/// The Query API code this front door answers a value its own member does not admit with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The code it answers two request values that cannot hold together with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

// ---------------------------------------------------------------------------
// Rule 1: the identifier a request offers for a global database
// ---------------------------------------------------------------------------

/// The sentence this front door refuses a value that is no identifier TOKEN of its member with:
/// the member's subject, two spaces (part of the text, not a typo) and the value as sent.
/// Written out here rather than read from the crate, so a drift in it fails this test.
fn invalid_global_cluster_identifier(value: &str) -> String {
    format!("Invalid global cluster identifier:  {value}")
}

/// The sentence it refuses a token of that shape which breaks one of the two HYPHEN rules with.
fn not_a_valid_identifier(member: &str) -> String {
    format!(
        "The parameter {member} is not a valid identifier. Identifiers must begin with a \
         letter; must contain only ASCII letters, digits, and hyphens; and must not end with \
         a hyphen or contain two consecutive hyphens."
    )
}

/// One row of the value table: the case, the value the request carries, and how the refusal is
/// worded — or `None` where the published rule admits the value.
type ValueRow<'v> = (&'static str, &'v str, Option<fn(&str, &str) -> String>);

/// One row of the member table: the action, the member of it that offers a global database's
/// identifier, the other parameters that call needs, and the answer an identifier the published
/// rule ADMITS earns from it against a store that holds no global database — `None` where the
/// call is served, else the modelled fault it is refused with (always a 404 here).
type MemberRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    Option<&'static str>,
);

/// A value outside the published identifier rule is refused with this front door's own sentence
/// at EVERY member a request offers a global database's identifier at, including the values the
/// model's own `@pattern` and `@length` refuse — which reach the caller as the framework's
/// constraint clause unless the published rule is applied in front of it.
///
/// The rows span every clause of the rule (the leading letter, the alphabet, the length bound and
/// the two hyphen rules), each side of the published bound, a value past the MODELLED bound
/// (quoted in full, where a violation carries only an elided prefix), and both sentences this
/// front door words the class with.
#[tokio::test]
async fn a_global_database_identifier_outside_the_published_rule_is_worded_by_this_front_door() {
    let router = emulator();
    let longest = format!("g{}", "a".repeat(MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN - 1));
    let one_past_the_bound = format!("g{}", "a".repeat(MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN));
    // Past the MODELLED maximum of 255 as well, so the validating walk would elide the value it
    // echoes; the sentence still quotes what the caller sent.
    let past_the_modelled_bound = format!("g{}", "a".repeat(300));

    // (case, value, the sentence it is refused with, or `None` where the rule admits it)
    let values: [ValueRow<'_>; 9] = [
        ("letters, digits and hyphens", "emu-gc-1", None),
        ("the longest admitted identifier", longest.as_str(), None),
        (
            "one character past the published bound",
            one_past_the_bound.as_str(),
            Some(|_, value| invalid_global_cluster_identifier(value)),
        ),
        (
            "past the modelled bound as well",
            past_the_modelled_bound.as_str(),
            Some(|_, value| invalid_global_cluster_identifier(value)),
        ),
        (
            "a leading digit, which the modelled pattern also refuses",
            "1emu-gc",
            Some(|_, value| invalid_global_cluster_identifier(value)),
        ),
        (
            "an underscore",
            "emu_gc",
            Some(|_, value| invalid_global_cluster_identifier(value)),
        ),
        (
            "a colon, which the modelled pattern admits",
            "emu:gc",
            Some(|_, value| invalid_global_cluster_identifier(value)),
        ),
        (
            "a trailing hyphen",
            "emu-gc-",
            Some(|member, _| not_a_valid_identifier(member)),
        ),
        (
            "two consecutive hyphens",
            "emu--gc",
            Some(|member, _| not_a_valid_identifier(member)),
        ),
    ];

    // (the action, the member it offers a global database's identifier at, the other parameters
    // it needs, what an admitted identifier earns). The actions run in this order: the create
    // that JOINS a global database is answered its not-found fault while the store holds none,
    // the create that MINTS one is served, and the rename addresses a global database that was
    // never created.
    let members: [MemberRow; 3] = [
        (
            "CreateDBCluster",
            "GlobalClusterIdentifier",
            &[
                ("DBClusterIdentifier", "emu-joining-cluster"),
                ("Engine", "aurora-postgresql"),
            ],
            Some("GlobalClusterNotFoundFault"),
        ),
        (
            "CreateGlobalCluster",
            "GlobalClusterIdentifier",
            &[("Engine", "aurora-postgresql")],
            None,
        ),
        (
            "ModifyGlobalCluster",
            "NewGlobalClusterIdentifier",
            &[("GlobalClusterIdentifier", "emu-gc-held")],
            Some("GlobalClusterNotFoundFault"),
        ),
    ];

    for (action, member, extra, admitted) in members {
        for (case, value, expected) in &values {
            let case = format!("{action}.{member}: {case}");
            let mut params: Vec<(&str, &str)> = vec![(member, value)];
            params.extend_from_slice(extra);
            let answered = call(&router, action, &params).await;
            let Some(expected) = expected else {
                // A value the rule ADMITS is not refused as a parameter at all: the call goes on
                // to resolve the global database it names, and is answered by that resolution.
                match admitted {
                    Some(fault) => {
                        expect_error(&case, answered, 404, fault);
                    }
                    None => {
                        expect_ok(&case, answered);
                    }
                }
                continue;
            };
            let refused = expect_error(&case, answered, 400, INVALID_PARAMETER_VALUE);
            let message = text(&refused, "Message");
            assert_eq!(
                message,
                expected(member, value),
                "case {case:?}: expected this front door's own sentence, got {message:?}"
            );
        }
    }
}

/// A call that RESOLVES an existing global database rather than offering an identifier for one is
/// not held to the rule this way: its identifier is a reference, answered by the resolution the
/// operation makes — the modelled 404 for a global database this store does not hold — which is
/// the other side of the line rule 1 draws.
///
/// Every value below is one the published rule refuses and the MODEL admits, so nothing but the
/// line itself decides the answer: were the pass to claim these members, each would be a 400
/// carrying the subject sentence instead.
#[tokio::test]
async fn a_member_that_resolves_a_global_database_is_answered_by_that_resolution() {
    let router = emulator();
    let too_long = format!("g{}", "a".repeat(MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN));
    // (case, the identifier the call addresses a global database by)
    let values: [(&str, &str); 3] = [
        ("a character an identifier may not carry", "emu.gc"),
        ("a trailing hyphen", "emu-gc-"),
        ("one character past the published bound", too_long.as_str()),
    ];
    for (case, value) in values {
        // (the action, the parameters it carries beside that identifier)
        let calls: [(&str, &[(&str, &str)]); 3] = [
            ("DescribeGlobalClusters", &[]),
            ("DeleteGlobalCluster", &[]),
            (
                "ModifyGlobalCluster",
                &[("NewGlobalClusterIdentifier", "emu-gc-renamed")],
            ),
        ];
        for (action, extra) in calls {
            let case = format!("{action}: {case}");
            let mut params: Vec<(&str, &str)> = vec![("GlobalClusterIdentifier", value)];
            params.extend_from_slice(extra);
            expect_error(
                &case,
                call(&router, action, &params).await,
                404,
                "GlobalClusterNotFoundFault",
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: which reference a create resolves first
// ---------------------------------------------------------------------------
/// A create that names a global database no create stored answers `GlobalClusterNotFoundFault`
/// with the sentence AWS words that fault with — before anything about the networking the
/// cluster would be placed in is resolved — and once the global database exists the same request
/// is answered for the next reference instead.
#[tokio::test]
async fn a_create_resolves_the_global_database_before_the_resources_it_is_placed_in() {
    let router = emulator();
    // A well-formed identifier the published rule admits, spelled in mixed case: the fault's
    // sentence quotes the spelling the REQUEST carried, while the lookup folds it.
    let global = "Emu-GC-Missing";
    let joining = |named: &str| -> Vec<(&'static str, String)> {
        vec![
            ("DBClusterIdentifier", "emu-cluster-joining".to_string()),
            ("Engine", "aurora-postgresql".to_string()),
            // A DB subnet group no create stored, so the networking reference cannot resolve
            // either: the answer still has to be about the global database.
            ("DBSubnetGroupName", "emu-sng-missing".to_string()),
            ("GlobalClusterIdentifier", named.to_string()),
        ]
    };

    let refused = expect_error(
        "a global database that does not exist",
        call(&router, "CreateDBCluster", &joining(global)).await,
        404,
        "GlobalClusterNotFoundFault",
    );
    assert_eq!(
        text(&refused, "Message"),
        format!("Global cluster {global} not found"),
        "case \"a global database that does not exist\": expected the fault AWS words this \
         class with, got {refused}"
    );

    // With the global database created, the same request is refused for the reference BEHIND it
    // — the DB subnet group — so the order is a sequence of resolutions rather than one check
    // standing in for another.
    expect_ok(
        "create the global database",
        call(
            &router,
            "CreateGlobalCluster",
            &[
                ("GlobalClusterIdentifier", global),
                ("Engine", "aurora-postgresql"),
            ],
        )
        .await,
    );
    expect_error(
        "the same create once the global database exists",
        call(&router, "CreateDBCluster", &joining(global)).await,
        404,
        "DBSubnetGroupNotFoundFault",
    );

    // And a create that names only the global database joins it: the membership the global
    // database reports is what makes the resolution above a read of real state.
    expect_ok(
        "a create that names the global database and no subnet group",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", "emu-cluster-member"),
                ("Engine", "aurora-postgresql"),
                ("GlobalClusterIdentifier", global),
            ],
        )
        .await,
    );
    let reported = expect_ok(
        "the global database after the join",
        call(
            &router,
            "DescribeGlobalClusters",
            &[("GlobalClusterIdentifier", global)],
        )
        .await,
    );
    assert!(
        texts(&reported, "DBClusterArn")
            .iter()
            .any(|arn| arn.contains("emu-cluster-member")),
        "the global database must report the cluster that joined it, got {reported}"
    );
}

// ---------------------------------------------------------------------------
// Rule 3: the apply method a parameter change asks for
// ---------------------------------------------------------------------------

/// A Neptune cluster parameter group family: one this emulator publishes a parameter catalog
/// for, so the apply type of each parameter below is read from that catalog rather than assumed.
const FAMILY: &str = "neptune1.3";

/// The first modifiable parameter of `FAMILY` whose published apply type is `apply_type`, with a
/// value its own record admits.
fn parameter_of_apply_type(apply_type: &str) -> (&'static ClusterParameterSpec, String) {
    let spec = published_cluster_parameters(FAMILY)
        .expect("this family publishes a catalog")
        .iter()
        .find(|spec| spec.is_modifiable && spec.apply_type == apply_type)
        .unwrap_or_else(|| panic!("the catalog must publish a modifiable {apply_type} parameter"));
    let value = admitted_value(spec);
    (spec, value)
}

/// The apply method is read as the method it NAMES whichever case it is spelled in, so a
/// case-variant of `immediate` is answered by the rule that method is about — the static
/// parameter it targets — rather than as a value outside the enumerated set, and a case-variant
/// the rule admits is SERVED and stored under the method's modelled spelling.
#[tokio::test]
async fn an_apply_method_names_its_method_in_any_letter_case() {
    let router = emulator();
    let group = create_cluster_group(&router, "the group under test", "methods-case-cpg", FAMILY)
        .await;
    let (static_parameter, static_value) = parameter_of_apply_type(APPLY_TYPE_STATIC);
    let (dynamic_parameter, dynamic_value) = parameter_of_apply_type(APPLY_TYPE_DYNAMIC);

    // Every spelling of `immediate` names that method, and asking for it on a STATIC parameter
    // is the combination this front door refuses.
    for spelling in ["immediate", "Immediate", "IMMEDIATE", "ImMeDiAtE"] {
        let case = format!("{spelling:?} on a static parameter");
        let refused = expect_error(
            &case,
            modify_group(
                &router,
                &group,
                static_parameter.name,
                &static_value,
                Some(spelling),
            )
            .await,
            400,
            INVALID_PARAMETER_COMBINATION,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message, "cannot use immediate apply method for static parameter",
            "case {case:?}: expected the rule the method is about, got {message:?}"
        );
    }

    // Every spelling of a method the parameter DOES admit is served, and the group stores the
    // method's modelled spelling whichever case the request asked for it in.
    for (parameter, value, spelling) in [
        (static_parameter.name, static_value.as_str(), "pending-reboot"),
        (static_parameter.name, static_value.as_str(), "Pending-Reboot"),
        (static_parameter.name, static_value.as_str(), "PENDING-REBOOT"),
        (dynamic_parameter.name, dynamic_value.as_str(), "Immediate"),
        (dynamic_parameter.name, dynamic_value.as_str(), "IMMEDIATE"),
    ] {
        let case = format!("{spelling:?} on {parameter}");
        expect_ok(
            &case,
            modify_group(&router, &group, parameter, value, Some(spelling)).await,
        );
        let reported = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBClusterParameters",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Source", PARAMETER_SOURCE_USER),
                ],
            )
            .await,
        );
        let stored: Vec<(String, String)> = texts(&reported, "ParameterName")
            .into_iter()
            .zip(texts(&reported, "ApplyMethod"))
            .collect();
        let expected = spelling.to_ascii_lowercase();
        assert!(
            stored
                .iter()
                .any(|(name, method)| name == parameter && *method == expected),
            "case {case:?}: expected {parameter} stored with the method's modelled spelling \
             {expected:?}, got {stored:?}"
        );
    }

    // A value naming NEITHER method is refused by stating the two and the value the request
    // carried, under the code a value its member does not admit carries.
    for spelling in ["deferred", "Deferred", "whenever", "pending reboot"] {
        let case = format!("{spelling:?} names neither method");
        let refused = expect_error(
            &case,
            modify_group(
                &router,
                &group,
                dynamic_parameter.name,
                &dynamic_value,
                Some(spelling),
            )
            .await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message,
            format!("ApplyMethod can be either immediate or pending-reboot but not:{spelling}"),
            "case {case:?}: expected the published refusal wording, got {message:?}"
        );
    }
}
