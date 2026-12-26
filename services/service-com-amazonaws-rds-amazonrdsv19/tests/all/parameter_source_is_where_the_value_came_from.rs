// SPDX-License-Identifier: CC0-1.0

//! WHERE a parameter group's reported value came FROM, which is the whole of what
//! `Parameter$Source` answers — asserted on both parameter-group levels of this one `rds` front
//! door, through `DescribeDBParameters` and `DescribeDBClusterParameters`.
//!
//! RULE: `Parameter$Source` is "the source of the parameter value", so a parameter a caller has
//! applied to the group is reported under the caller's source (`user`) at the value applied, and
//! a comparison with the value the parameter's published record carries decides nothing: a
//! setting that writes the very published value came from the caller just as one that writes any
//! other value did. Only `ResetDBParameterGroup` / `ResetDBClusterParameterGroup` takes a setting
//! away, after which the parameter reports under the source its published value comes from again.
//!
//! The rows span what the rule generalises over: both group levels, four engine vocabularies, the
//! published-domain forms a value comes from (a word enumeration whose published list is lower
//! case, one whose published list is upper case, a boolean switch, a numeric run), a parameter
//! whose published value the managed SERVICE supplies rather than the engine, a record whose
//! published value is the FAMILY's own, and a parameter the published list states no value for at
//! all. Each row is driven over BOTH kinds of value — the one the family publishes and one of the
//! caller's own — read from the catalogue the report itself serves rather than written out here,
//! so no row can pass on a value baked into the test.

use service_com_amazonaws_rds_amazonrdsv19::state::{ClusterParameterSpec, PARAMETER_SOURCE_USER};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok};
use crate::parameter_value_source_of_a_setting::{
    create, one_row, published as published_at_level, source_of_the_published_value, write, Level,
};

/// One row: the case, the level, the family, the parameter, and a value of the CALLER's own —
/// one that parameter's published domain admits and that is not the value its family publishes.
type Row = (&'static str, Level, &'static str, &'static str, &'static str);

/// The rows the rule is asserted over; see this suite's header for the axes they span.
///
/// Source of every "caller's own" value: the `AllowedValues` the parameter's own published record
/// carries — the catalogue `DescribeEngineDefaultParameters` and
/// `DescribeEngineDefaultClusterParameters` report — which each row is asserted to admit before
/// it is written.
const ROWS: [Row; 7] = [
    // A word enumeration whose published list is lower case, the row class a value-versus-default
    // comparison read as no setting at all whenever the caller wrote the published word.
    (
        "a word enumeration published in lower case",
        Level::Instance,
        "mysql8.0",
        "binlog_row_image",
        "minimal",
    ),
    // The same vocabulary's enumeration published in UPPER case.
    (
        "a word enumeration published in upper case",
        Level::Instance,
        "mysql8.0",
        "binlog_row_metadata",
        "FULL",
    ),
    // A parameter whose published value the managed SERVICE supplies, so the half a setting takes
    // it out of is that source's rather than the engine's.
    (
        "a value the managed service supplies",
        Level::Instance,
        "mysql8.0",
        "binlog_format",
        "ROW",
    ),
    // A boolean switch of another engine's vocabulary.
    (
        "a boolean switch of another engine's vocabulary",
        Level::Instance,
        "mariadb10.11",
        "slow_query_log",
        "1",
    ),
    // The one record whose published value MOVES with the engine version, so the published value
    // a row writes is the family's own.
    (
        "a record whose published value is the family's own",
        Level::Instance,
        "postgres16",
        "rds.force_ssl",
        "0",
    ),
    // The cluster level, over two more vocabularies: a switch and a word enumeration.
    (
        "a switch of an Aurora cluster catalogue",
        Level::Cluster,
        "aurora-mysql8.0",
        "aurora_enhanced_binlog",
        "1",
    ),
    (
        "a word enumeration of a document engine's cluster catalogue",
        Level::Cluster,
        "docdb5.0",
        "tls",
        "disabled",
    ),
];

/// The record `family` publishes for `name` at `level`, resolved for that family — a record the
/// engine moved between versions reads as that family's own release carries it. A row of this
/// suite is about a parameter its family publishes, so a name it publishes no record of is a
/// broken row rather than a case.
fn published(level: Level, family: &str, name: &str) -> ClusterParameterSpec {
    published_at_level(level, family, name)
        .unwrap_or_else(|| panic!("{family} must publish a record for {name}"))
}

/// Reset `name` on `group` at `level`, naming that parameter and nothing else.
async fn reset(router: &MultiServiceRouter, level: Level, case: &str, group: &str, name: &str) {
    let (operation, member) = match level {
        Level::Instance => ("ResetDBParameterGroup", "DBParameterGroupName"),
        Level::Cluster => (
            "ResetDBClusterParameterGroup",
            "DBClusterParameterGroupName",
        ),
    };
    let answered = call(
        router,
        operation,
        &[
            (member, group),
            ("Parameters.Parameter.1.ParameterName", name),
        ],
    )
    .await;
    expect_ok(case, answered);
}

/// Assert that `group` reports `name` as the CALLER's, at `value`: the whole report carries it
/// once under `user`, the caller-scoped report carries that same row, and the published half
/// carries it no more.
async fn assert_the_value_is_the_callers(
    router: &MultiServiceRouter,
    level: Level,
    case: &str,
    group: &str,
    name: &str,
    value: &str,
    published_source: &str,
) {
    let whole = one_row(router, level, case, group, name, None).await;
    assert_eq!(
        whole
            .as_ref()
            .map(|row| (row.value.clone(), row.source.clone())),
        Some((
            Some(value.to_string()),
            Some(PARAMETER_SOURCE_USER.to_string())
        )),
        "case {case:?}: the whole report must carry the applied value under the caller's \
         source, got {whole:?}"
    );
    let own = one_row(router, level, case, group, name, Some(PARAMETER_SOURCE_USER)).await;
    assert_eq!(
        own.as_ref()
            .map(|row| (row.value.clone(), row.source.clone())),
        Some((
            Some(value.to_string()),
            Some(PARAMETER_SOURCE_USER.to_string())
        )),
        "case {case:?}: the caller-scoped report must carry the applied value, got {own:?}"
    );
    let published_half = one_row(router, level, case, group, name, Some(published_source)).await;
    assert!(
        published_half.is_none(),
        "case {case:?}: the sources partition the group's parameters, so {published_source:?} \
         carries it no more, got {published_half:?}"
    );
}

/// RULE: a value a caller applied is the caller's whichever value it is — the published one
/// included — and the reset is what gives the parameter back to its published source.
#[tokio::test]
async fn a_value_the_caller_applied_reports_under_the_callers_source() {
    let router = emulator();

    for (index, (case, level, family, name, own_value)) in ROWS.into_iter().enumerate() {
        let case = format!("{case} ({family} {name})");
        let spec = published(level, family, name);
        let published_value = spec.default_value;
        assert!(
            !published_value.is_empty(),
            "case {case:?}: this row is about a parameter its family publishes a value for, got \
             {spec:?}"
        );
        assert!(
            spec.admits(own_value) && own_value != published_value,
            "case {case:?}: {own_value:?} must be a value the published domain {:?} admits and \
             not the published value {published_value:?}",
            spec.allowed_values
        );
        let published_source = source_of_the_published_value(level, family, name);
        let group = create(
            &router,
            level,
            &case,
            &format!("emu-value-came-from-{index}"),
            family,
        )
        .await;

        // Both kinds of value, in both orders of discovery: the value the family publishes
        // first — where a comparison with that published value would answer "no setting" — and
        // then one of the caller's own.
        for (step, value) in [
            ("the value its family publishes", published_value),
            ("a value of the caller's own", own_value),
            ("the value its family publishes again", published_value),
        ] {
            let case = format!("{case}, after applying {step}");
            write(&router, level, &case, &group, name, value).await;
            assert_the_value_is_the_callers(
                &router,
                level,
                &case,
                &group,
                name,
                value,
                published_source,
            )
            .await;
        }

        // And the reset is the one call that gives the parameter back to its published source,
        // at the value that source publishes. Driven at the instance level: a CLUSTER parameter
        // whose change is still waiting on a reboot is refused the reset
        // (`InvalidDBParameterGroupState`), which is that operation's own rule and its own
        // suite's (`cluster_parameter_groups`).
        if level != Level::Instance {
            continue;
        }
        let case = format!("{case}, after the reset");
        reset(&router, level, &case, &group, name).await;
        let own = one_row(
            &router,
            level,
            &case,
            &group,
            name,
            Some(PARAMETER_SOURCE_USER),
        )
        .await;
        assert!(
            own.is_none(),
            "case {case:?}: the reset takes the caller's setting away, got {own:?}"
        );
        let published_half = one_row(
            &router,
            level,
            &case,
            &group,
            name,
            Some(published_source),
        )
        .await;
        assert_eq!(
            published_half
                .as_ref()
                .map(|row| (row.value.clone(), row.source.clone())),
            Some((
                Some(published_value.to_string()),
                Some(published_source.to_string())
            )),
            "case {case:?}: after the reset the parameter reports under {published_source:?} at \
             the published value, got {published_half:?}"
        );
    }
}

/// The complement, so the rule is not read as a statement about published values: a parameter the
/// published list states NO value for reports a caller's setting under the caller's source too,
/// and the reset gives it back to the published half at no value at all.
///
/// The rows are the two ways a published list states no value: an entry the engine autosizes at
/// startup, and a name the family's published list carries no record of (its vocabulary is a
/// sample of the engine's, so the name is carried without invented metadata).
#[tokio::test]
async fn a_parameter_with_no_published_value_reports_a_setting_as_the_callers_too() {
    let router = emulator();

    // (case, level, family, parameter, a value, whether the family publishes a record of it)
    let rows: [(&str, Level, &str, &str, &str, bool); 3] = [
        (
            "an entry the engine autosizes from the permitted connection count",
            Level::Instance,
            "mysql8.0",
            "back_log",
            "128",
            true,
        ),
        (
            "another autosized entry",
            Level::Instance,
            "mariadb10.11",
            "host_cache_size",
            "256",
            true,
        ),
        (
            "a name the published list carries no record of",
            Level::Instance,
            "postgres16",
            "autovacuum_naptime",
            "60",
            false,
        ),
    ];

    for (index, (case, level, family, name, value, publishes)) in rows.into_iter().enumerate() {
        let case = format!("{case} ({family} {name})");
        let spec = published_at_level(level, family, name);
        assert_eq!(
            spec.is_some(),
            publishes,
            "case {case:?}: expected the family to publish a record == {publishes}, got {spec:?}"
        );
        assert!(
            spec.as_ref()
                .is_none_or(|spec| spec.default_value.is_empty()),
            "case {case:?}: this row is about a parameter the published list states no value for"
        );
        let published_source = source_of_the_published_value(level, family, name);
        let group = create(
            &router,
            level,
            &case,
            &format!("emu-unvalued-came-from-{index}"),
            family,
        )
        .await;

        write(&router, level, &case, &group, name, value).await;
        assert_the_value_is_the_callers(
            &router,
            level,
            &case,
            &group,
            name,
            value,
            published_source,
        )
        .await;

        reset(&router, level, &case, &group, name).await;
        let own = one_row(
            &router,
            level,
            &case,
            &group,
            name,
            Some(PARAMETER_SOURCE_USER),
        )
        .await;
        assert!(
            own.is_none(),
            "case {case:?}: the reset takes the caller's setting away, got {own:?}"
        );
        let published_half = one_row(
            &router,
            level,
            &case,
            &group,
            name,
            Some(published_source),
        )
        .await;
        assert_eq!(
            published_half.as_ref().and_then(|row| row.value.clone()),
            None,
            "case {case:?}: after the reset the parameter carries the value its published list \
             states, which is none, got {published_half:?}"
        );
        assert_eq!(
            published_half.is_some(),
            publishes,
            "case {case:?}: the published half carries the parameter exactly where the family \
             publishes a record of it, got {published_half:?}"
        );
    }
}
