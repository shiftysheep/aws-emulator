// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH parameters a DB cluster parameter group of the graph engine's
//! families has: the name-existence rule `ModifyDBClusterParameterGroup` and
//! `ResetDBClusterParameterGroup` are gated by.
//!
//! This front door serves three control planes (`src/service.rs`): Amazon RDS, Amazon
//! DocumentDB and Amazon Neptune publish one wire identity, so a graph client's parameter
//! writes land here.
//!
//! The rule under test: a DB cluster parameter group of a family whose engine's parameter
//! list the managed SERVICE defines and publishes CLOSED carries every parameter of that
//! published list, so a write naming one of them is applied and only a name the whole list
//! lacks is refused with "Could not find parameter with name: <name>" — HTTP 400 under the
//! Query API's `InvalidParameterValue`. The published report and the two writes read ONE
//! vocabulary, so a name the family's engine-default report publishes can never be refused as
//! unknown by a write, and a name it does not publish can never be accepted.
//!
//! Each table spans what the rule generalises over rather than the one parameter a recorded
//! request named: every entry of the engine's published cluster list — the logging switches
//! and their threshold, the streams pair, the lab-mode and query-engine switches, the two
//! caches, the machine-learning integration and the autoscaling configuration — read from the
//! wire report itself, over several published families of the engine, including the one whose
//! name carries no dot; and, for the refusal, names that differ in FORM (another engine's
//! cluster parameter, another engine's per-instance parameter, a name of this engine's own
//! prefix that no release publishes, a published name in the wrong case, and a value that is
//! no parameter name at all).
//!
//! The harness (`emulator`, `call`, `expect_ok`, `expect_error` and the element readers) is
//! the [`crate::db_instances`] suite's, the group create is
//! [`crate::cluster_parameter_groups`]'s, the value derivation is that suite's
//! `admitted_and_refused` and the report walker is
//! [`crate::engine_default_parameters::walk_parameter_report`] — reused rather than copied.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    parameter_not_found_message, published_cluster_parameters, ClusterParameterSpec,
    PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_parameter_groups::{admitted_and_refused, create_group, modify};
use crate::db_instances::{call, emulator, expect_error, expect_ok, subtrees, text};

/// The Query API code this front door answers a parameter name no family of the engine has
/// with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The report that publishes a cluster family's own parameter list.
const CLUSTER_DEFAULTS: &str = "DescribeEngineDefaultClusterParameters";

/// The smallest page the reports admit ("Constraints: Minimum 20, maximum 100"), so the
/// vocabulary is read the way a client reads it: page by page to the end.
const SMALLEST_PAGE: usize = 20;

/// The published families of the graph engine these tables are driven over.
///
/// Source: the `DBParameterGroupFamily` values the engine-version catalogue publishes for this
/// engine (`DescribeDBEngineVersions`). The rows differ along the SHAPE of the family name and
/// the release line it names: the first line, whose name carries no dot, a middle line, and the
/// current one — the one the issue cited.
const FAMILIES: [&str; 4] = ["neptune1", "neptune1.2", "neptune1.3", "neptune1.4"];

/// Parameters of the engine's published cluster list that the issue which prompted this suite
/// cited, and parameters of it that it cited nothing about.
///
/// A published list is only a vocabulary if it is the WHOLE list, so this table guards the
/// catalog against shrinking back to the handful of names it once carried: each entry must be
/// a parameter a group of every published family of the engine has.
const MUST_BE_PUBLISHED: [&str; 6] = [
    // The two the issue named.
    "neptune_slow_query_log_threshold",
    "neptune_streams_expiry_days",
    // Four it named nothing about, one per other facility the engine's cluster list
    // configures: its experimental features, its lookup cache, its machine-learning
    // integration and its read-replica autoscaling. Its QUERY ENGINE is not one of them: that
    // setting configures one DB instance of a cluster and is published by the DB-parameter
    // report (`crate::neptune_reference_catalogs`), not here.
    "neptune_lab_mode",
    "neptune_lookup_cache",
    "neptune_ml_iam_role",
    "neptune_autoscaling_config",
];

/// The names a group of a graph-engine family does NOT have, each in a different form.
///
/// Source: the other engines' own published lists (a cluster-level and a per-instance name
/// of each), and names no release of this engine publishes at all. A published name in the
/// WRONG CASE is one of them because a parameter name is resolved exactly, the way this front
/// door resolves every parameter name.
const OUTSIDE_THE_VOCABULARY: [(&str, &str); 5] = [
    (
        "another engine's cluster parameter",
        "binlog_format",
    ),
    (
        "another engine's per-instance parameter",
        "autocommit",
    ),
    (
        "this engine's own prefix on a name no release publishes",
        "neptune_enable_audit_log_destination",
    ),
    (
        "a published name in the wrong case",
        "NEPTUNE_STREAMS",
    ),
    (
        "a value that is no parameter name at all",
        "not-a-parameter",
    ),
];

/// The names the family's cluster-level engine-default report publishes, read over the wire
/// and paged to the end.
async fn published_names(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<String> {
    crate::engine_default_parameters::walk_parameter_report(
        router,
        case,
        CLUSTER_DEFAULTS,
        "DBParameterGroupFamily",
        family,
        SMALLEST_PAGE,
    )
    .await
    .0
    .into_iter()
    .map(|row| row.name)
    .collect()
}

/// The in-crate catalog entry the family publishes for `name`.
fn spec_of(family: &str, name: &str) -> &'static ClusterParameterSpec {
    published_cluster_parameters(family)
        .and_then(|catalog| catalog.iter().find(|spec| spec.name == name))
        .unwrap_or_else(|| panic!("case {family:?}: expected {name} to be published"))
}

/// Set several parameters on `group` in ONE request, the way a client tuning a group does:
/// "A maximum of 20 parameters can be modified in a single request."
async fn modify_many(
    router: &MultiServiceRouter,
    group: &str,
    settings: &[(String, String)],
) -> (u16, String) {
    let mut params: Vec<(String, String)> = vec![(
        "DBClusterParameterGroupName".to_string(),
        group.to_string(),
    )];
    for (position, (name, value)) in settings.iter().enumerate() {
        let index = position + 1;
        params.push((
            format!("Parameters.Parameter.{index}.ParameterName"),
            name.clone(),
        ));
        params.push((
            format!("Parameters.Parameter.{index}.ParameterValue"),
            value.clone(),
        ));
    }
    call(router, "ModifyDBClusterParameterGroup", &params).await
}

/// The `(ParameterName, ParameterValue)` pairs a group reports as the CALLER's.
async fn user_settings(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<(String, String)> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBClusterParameters",
            &[
                ("DBClusterParameterGroupName", group),
                ("Source", PARAMETER_SOURCE_USER),
            ],
        )
        .await,
    );
    subtrees(&body, "Parameter")
        .into_iter()
        .map(|entry| (text(&entry, "ParameterName"), text(&entry, "ParameterValue")))
        .collect()
}

#[tokio::test]
async fn every_parameter_the_graph_engine_publishes_can_be_set_on_a_group_of_its_families() {
    let router = emulator();

    for (index, family) in FAMILIES.iter().enumerate() {
        let case = format!("{family}: the engine's published cluster vocabulary");
        let published = published_names(&router, &case, family).await;
        assert!(
            !published.is_empty(),
            "case {case:?}: expected the family to publish its engine's cluster parameters"
        );

        // The published list is the vocabulary, so the names the issue cited and the names it
        // cited nothing about are all in it.
        for name in MUST_BE_PUBLISHED {
            assert!(
                published.contains(&name.to_string()),
                "case {case:?}: expected {name} among the published parameters, got \
                 {published:?}"
            );
        }

        // One value per published parameter, derived from that parameter's OWN published
        // domain rather than named here, so the table is the catalog itself.
        let settings: Vec<(String, String)> = published
            .iter()
            .map(|name| {
                let spec = spec_of(family, name);
                let (admitted, _) = admitted_and_refused(spec);
                let value = admitted
                    .first()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: {name} must admit at least one value")
                    })
                    .clone();
                (name.clone(), value)
            })
            .collect();

        let group = create_group(&router, &case, &format!("emu-graph-vocab-{index}"), family).await;
        let answered = expect_ok(&case, modify_many(&router, &group, &settings).await);
        assert_eq!(
            text(&answered, "DBClusterParameterGroupName"),
            group,
            "case {case:?}: expected the group name echoed, got {answered}"
        );

        // ...and every one of them is reported back as the caller's: a write the gate admits
        // is a write the group carries.
        let mut reported = user_settings(&router, &case, &group).await;
        reported.sort();
        let mut expected = settings.clone();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the group to carry every value set, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_name_the_graph_engines_vocabulary_lacks_is_refused_as_not_found() {
    let router = emulator();

    for (index, family) in FAMILIES.iter().enumerate() {
        let case = format!("{family}: a name outside the vocabulary");
        let group =
            create_group(&router, &case, &format!("emu-graph-unknown-{index}"), family).await;

        for (shape, name) in OUTSIDE_THE_VOCABULARY {
            let case = format!("{family}: {shape} ({name})");
            let answered = expect_error(
                &case,
                modify(&router, &group, name, "1", None).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&answered, "Message");
            assert_eq!(
                message,
                parameter_not_found_message(name),
                "case {case:?}: expected the not-found wording, got {message:?}"
            );
            // A refused write stores nothing, so the group still carries no setting at all.
            let carried = user_settings(&router, &case, &group).await;
            assert!(
                carried.is_empty(),
                "case {case:?}: a refused write must store nothing, got {carried:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_reset_reads_the_same_graph_vocabulary_the_modify_does() {
    let router = emulator();
    let family = FAMILIES[FAMILIES.len() - 1];
    let case = format!("{family}: reset over the published vocabulary");
    let published = published_names(&router, &case, family).await;

    // A reset of every published parameter is served: each one is a parameter of the group,
    // whether or not the group carries a value of its own for it.
    let group = create_group(&router, &case, "emu-graph-reset-all", family).await;
    let mut params: Vec<(String, String)> = vec![(
        "DBClusterParameterGroupName".to_string(),
        group.clone(),
    )];
    for (position, name) in published.iter().enumerate() {
        let index = position + 1;
        params.push((
            format!("Parameters.Parameter.{index}.ParameterName"),
            name.clone(),
        ));
    }
    let answered = expect_ok(
        &case,
        call(&router, "ResetDBClusterParameterGroup", &params).await,
    );
    assert_eq!(
        text(&answered, "DBClusterParameterGroupName"),
        group,
        "case {case:?}: expected the group name echoed, got {answered}"
    );

    // ...and a name the vocabulary lacks is refused by the reset in the one wording the
    // modify is refused in, because there is no such parameter to put back either.
    for (shape, name) in OUTSIDE_THE_VOCABULARY {
        let case = format!("{family}: reset {shape} ({name})");
        let answered = expect_error(
            &case,
            call(
                &router,
                "ResetDBClusterParameterGroup",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Parameters.Parameter.1.ParameterName", name),
                ],
            )
            .await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&answered, "Message");
        assert_eq!(
            message,
            parameter_not_found_message(name),
            "case {case:?}: expected the not-found wording, got {message:?}"
        );
    }
}
