// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the cluster-level settings of the facility the managed SERVICE runs
//! around the engine — the layer that forwards a write a secondary cluster received to the
//! writer — as `DescribeEngineDefaultClusterParameters` publishes them for a DB cluster
//! parameter group family.
//!
//! The rule under test: a family's published cluster list carries EVERY setting the facility
//! publishes under its engine's own spelling of that namespace, in the report's own
//! parameter-name order, and each of them is reported with the value the layer runs at
//! (`Parameter$ParameterValue`, "the value of the parameter") under the source that value comes
//! from (`Parameter$Source`, `system` for a value the service around the engine supplies). A
//! family of an engine that runs no such layer publishes no entry of the namespace at all.
//!
//! The table spans what the rule generalises over rather than one request: both cluster
//! vocabularies this front door serves and both of the names the MySQL-compatible lines publish
//! the facility under (the `master` pair of the 5.7 line and the `writer` pair of the 8.0 one),
//! two release lines of the Aurora PostgreSQL build whose namespace is dotted, and a family of
//! an engine whose server runs no forwarding layer — covering a value published as a timeout, as
//! a percentage and as a named state, and both apply types.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on, so every assertion reads the XML the
//! emulator itself produced.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_TYPE_DYNAMIC, APPLY_TYPE_STATIC, PARAMETER_SOURCE_SYSTEM,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::emulator;
use crate::engine_default_parameters::{row_of, walk_parameter_report, Reported};
use crate::parameter_group_apply_method::create_cluster_group;

/// The operation under test.
const ACTION: &str = "DescribeEngineDefaultClusterParameters";

/// The largest page the operation admits ("Constraints: Minimum 20, maximum 100"), which the
/// whole report is walked at.
const LARGEST_PAGE: usize = 100;

/// One published setting of the forwarding layer: the name the family's engine publishes it
/// under, the value the layer runs it at, and the two published columns that differ between the
/// engines' spellings of the facility.
struct Setting {
    name: &'static str,
    value: &'static str,
    apply_type: &'static str,
    data_type: &'static str,
}

/// One row of the table: a family, the prefix its engine publishes the facility's namespace
/// under, and the settings that namespace carries for it — empty for an engine whose server
/// runs no such layer.
struct Published {
    case: &'static str,
    family: &'static str,
    /// What every name of the facility's namespace starts with on this family's engine, which
    /// is what makes "every setting of the namespace" readable off the report.
    prefix: &'static str,
    settings: &'static [Setting],
}

/// The namespace the Amazon Aurora PostgreSQL build publishes the forwarding layer under, and
/// its settings: the seconds it waits to establish a forwarded connection and the read
/// consistency a forwarded session is served at.
const APG_WRITE_FORWARD: [Setting; 2] = [
    Setting {
        name: "apg_write_forward.connect_timeout",
        value: "30",
        apply_type: APPLY_TYPE_STATIC,
        data_type: "integer",
    },
    Setting {
        name: "apg_write_forward.consistency_mode",
        value: "session",
        apply_type: APPLY_TYPE_STATIC,
        data_type: "string",
    },
];

/// The pair the 5.7-compatible MySQL line publishes, which names the cluster's reader instances
/// its REPLICAS: how long an idle forwarded connection is kept and how much of the permitted
/// connection count the layer may take.
const AURORA_FWD_MASTER: [Setting; 2] = [
    Setting {
        name: "aurora_fwd_master_idle_timeout",
        value: "60",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
    },
    Setting {
        name: "aurora_fwd_master_max_connections_pct",
        value: "10",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
    },
];

/// The 8.0-compatible line's spelling of that same pair, which names those instances READERS.
const AURORA_FWD_WRITER: [Setting; 2] = [
    Setting {
        name: "aurora_fwd_writer_idle_timeout",
        value: "60",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
    },
    Setting {
        name: "aurora_fwd_writer_max_connections_pct",
        value: "10",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
    },
];

/// The rows the rule is read over.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the dotted namespace of the Aurora PostgreSQL build",
        family: "aurora-postgresql13",
        prefix: "apg_write_forward.",
        settings: &APG_WRITE_FORWARD,
    },
    Published {
        case: "the same namespace on a later line of that engine",
        family: "aurora-postgresql16",
        prefix: "apg_write_forward.",
        settings: &APG_WRITE_FORWARD,
    },
    Published {
        case: "the pair the 5.7-compatible MySQL line publishes",
        family: "aurora-mysql5.7",
        prefix: "aurora_fwd_master_",
        settings: &AURORA_FWD_MASTER,
    },
    Published {
        case: "the pair the 8.0-compatible MySQL line publishes",
        family: "aurora-mysql8.0",
        prefix: "aurora_fwd_writer_",
        settings: &AURORA_FWD_WRITER,
    },
    Published {
        case: "an engine whose server runs no forwarding layer",
        family: "postgres16",
        prefix: "apg_write_forward.",
        settings: &[],
    },
];

/// Every row of one family's whole cluster-default report, page by page.
async fn cluster_defaults(router: &MultiServiceRouter, case: &str, family: &str) -> Vec<Reported> {
    walk_parameter_report(
        router,
        case,
        ACTION,
        "DBParameterGroupFamily",
        family,
        LARGEST_PAGE,
    )
    .await
    .0
}

/// Every setting of the facility's namespace is published for the family, in the report's own
/// order, each carrying the value the layer runs at.
#[tokio::test]
async fn a_family_publishes_every_setting_of_the_forwarding_layer_with_its_value() {
    let router = emulator();

    for row in PUBLISHED {
        let case = format!("{} ({})", row.case, row.family);
        let rows = cluster_defaults(&router, &case, row.family).await;
        assert!(
            !rows.is_empty(),
            "case {case:?}: a cluster family publishes cluster-level defaults, got none"
        );

        // Read in BOTH directions: the namespace's rows are exactly the settings it publishes,
        // in the report's order, so neither a member of the set may be missing nor one this
        // emulator invented be reported.
        let carried: Vec<&str> = rows
            .iter()
            .map(|reported| reported.name.as_str())
            .filter(|name| name.starts_with(row.prefix))
            .collect();
        let expected: Vec<&str> = row.settings.iter().map(|setting| setting.name).collect();
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the namespace's whole published set {expected:?}, got \
             {carried:?}"
        );

        for setting in row.settings {
            let case = format!("{case} {}", setting.name);
            let Some(reported) = row_of(&rows, setting.name) else {
                panic!("case {case:?}: the family publishes this setting, got no row for it");
            };
            assert_eq!(
                reported.value.as_deref(),
                Some(setting.value),
                "case {case:?}: expected the value the layer runs at {:?}, got {:?}",
                setting.value,
                reported.value
            );
            // The value comes from the system around the engine rather than from the engine's
            // own build, which is what `Source` distinguishes.
            assert_eq!(
                reported.source.as_deref(),
                Some(PARAMETER_SOURCE_SYSTEM),
                "case {case:?}: expected the source a service-supplied value carries, got {:?}",
                reported.source
            );
            assert_eq!(
                (reported.apply_type.as_deref(), reported.data_type.as_deref()),
                (Some(setting.apply_type), Some(setting.data_type)),
                "case {case:?}: expected the published apply type {:?} and data type {:?}, got \
                 {reported:?}",
                setting.apply_type,
                setting.data_type
            );
        }
    }
}

/// The same rule read at the OTHER door onto a family's cluster parameters: a DB cluster
/// parameter group of the family inherits the family's whole published list, so the forwarding
/// layer's settings are reported there with the same value and the same source.
#[tokio::test]
async fn a_group_of_the_family_inherits_the_layers_settings_with_their_values() {
    let router = emulator();

    for (index, row) in PUBLISHED.iter().enumerate() {
        if row.settings.is_empty() {
            continue;
        }
        let case = format!("{} in a group of {}", row.case, row.family);
        let group = format!("emu-write-forwarding-{index}");
        let group = create_cluster_group(&router, &case, &group, row.family).await;
        let rows = walk_parameter_report(
            &router,
            &case,
            "DescribeDBClusterParameters",
            "DBClusterParameterGroupName",
            &group,
            LARGEST_PAGE,
        )
        .await
        .0;
        for setting in row.settings {
            let case = format!("{case} {}", setting.name);
            let Some(reported) = row_of(&rows, setting.name) else {
                panic!(
                    "case {case:?}: a group inherits its family's whole published list, got no \
                     row for this setting among {:?}",
                    rows.iter().map(|row| &row.name).collect::<Vec<_>>()
                );
            };
            assert_eq!(
                (reported.value.as_deref(), reported.source.as_deref()),
                (Some(setting.value), Some(PARAMETER_SOURCE_SYSTEM)),
                "case {case:?}: expected the published value {:?} under the source a \
                 service-supplied value carries, got {reported:?}",
                setting.value
            );
        }
    }
}
