// SPDX-License-Identifier: CC0-1.0

//! A parameter group's CONFIGURATION CHANGE: the event each parameter a modify settles
//! records, and the notification every event subscription scoped to it is owed.
//!
//! The RULE under test: **a change to a parameter of a parameter group is a recorded event of
//! this front door — source type `db-parameter-group`, published identifier
//! `RDS-EVENT-0037`, category `configuration change`, source ARN the group's own under that
//! source type's `pg` qualifier, message naming the parameter, the value and the apply method
//! the change settled — so `DescribeEvents` reports it, and it is published to the Amazon SNS
//! topic of every ACTIVE, enabled event subscription whose `SourceType` / `SourceIds` /
//! `EventCategories` admit it, while a subscription that is not activated is published
//! nothing.** Sources: `ModifyDBClusterParameterGroup` / `ModifyDBParameterGroup` ("changes to
//! dynamic parameters are applied immediately. Changes to static parameters require a reboot"),
//! `DescribeEvents` and `CreateEventSubscription$Enabled`.
//!
//! What THIS suite can reach is the control-plane half: the event the change records and what
//! `DescribeEvents` reports of it, over the awsQuery wire, with this service mounted alone.
//! The delivery half — the envelope that arrives on a queue subscribed to the topic — needs
//! Amazon SNS and Amazon SQS mounted beside this service and is pinned by the router suite
//! `core/router/tests/all/rds_event_subscription_notifies_its_subscribed_queue.rs`; the
//! fan-out decision itself (which subscriptions a recorded change owes, and in whose voice) is
//! pinned by the unit tests of `crate::state::event_notifications`.
//!
//! The rows span what the rule generalises over: the LEVEL of parameter group the change is
//! made at (cluster and instance), the engine family the group belongs to (the graph engine's
//! and a relational one's), the parameter and value the change carries, and whether the
//! request names the apply method or leaves it to the parameter's own apply type.

use crate::db_instances::{call, emulator, expect_ok, subtrees, text, texts, REGION};

/// The canonical account id every generated emulator presents, which the event's source ARN
/// carries.
const ACCOUNT: &str = "000000000000";

/// The event source type both levels of parameter group publish under, and the category the
/// published table records a parameter change in.
const SOURCE_TYPE: &str = "db-parameter-group";
const CATEGORY: &str = "configuration change";

/// One row: a parameter change at one level of parameter group.
struct Row {
    case: &'static str,
    /// The create of the group, and the modify of it: `CreateDBClusterParameterGroup` /
    /// `ModifyDBClusterParameterGroup` for the cluster level, and the instance-level pair.
    create: &'static str,
    modify: &'static str,
    /// The group-name member both of those calls carry.
    key: &'static str,
    group: &'static str,
    family: &'static str,
    parameter: &'static str,
    value: &'static str,
    /// The `ApplyMethod` the request names, or `None` to leave it to the parameter's apply
    /// type.
    asked_apply_method: Option<&'static str>,
    /// The apply method the change must settle — and so the one its message must name.
    settled_apply_method: &'static str,
}

/// The rows of the table.
const ROWS: &[Row] = &[
    Row {
        case: "a graph-engine cluster parameter group, apply method asked for",
        create: "CreateDBClusterParameterGroup",
        modify: "ModifyDBClusterParameterGroup",
        key: "DBClusterParameterGroupName",
        group: "emu-cfg-neptune-cpg",
        family: "neptune1.4",
        parameter: "neptune_query_timeout",
        value: "61000",
        asked_apply_method: Some("pending-reboot"),
        settled_apply_method: "pending-reboot",
    },
    Row {
        case: "a graph-engine cluster parameter group, apply method left to the parameter",
        create: "CreateDBClusterParameterGroup",
        modify: "ModifyDBClusterParameterGroup",
        key: "DBClusterParameterGroupName",
        group: "emu-cfg-neptune-implied",
        family: "neptune1.4",
        parameter: "neptune_enable_slow_query_log",
        value: "info",
        asked_apply_method: None,
        // A dynamic parameter is applied immediately.
        settled_apply_method: "immediate",
    },
    Row {
        case: "a relational cluster parameter group",
        create: "CreateDBClusterParameterGroup",
        modify: "ModifyDBClusterParameterGroup",
        key: "DBClusterParameterGroupName",
        group: "emu-cfg-aurora-cpg",
        family: "aurora-mysql8.0",
        parameter: "time_zone",
        value: "UTC",
        asked_apply_method: Some("immediate"),
        settled_apply_method: "immediate",
    },
    Row {
        case: "an instance-level DB parameter group",
        create: "CreateDBParameterGroup",
        modify: "ModifyDBParameterGroup",
        key: "DBParameterGroupName",
        group: "emu-cfg-neptune-pg",
        family: "neptune1.4",
        parameter: "neptune_query_timeout",
        value: "62000",
        asked_apply_method: Some("pending-reboot"),
        settled_apply_method: "pending-reboot",
    },
];

/// One `<Event>` of a `DescribeEvents` answer, read out of the XML.
#[derive(Debug, PartialEq, Eq)]
struct ReportedEvent {
    source_identifier: String,
    source_type: String,
    categories: Vec<String>,
    message: String,
    source_arn: String,
}

/// Every `<Event>` the answer carries, in document order.
fn reported_events(xml: &str) -> Vec<ReportedEvent> {
    subtrees(xml, "Event")
        .iter()
        .map(|event| ReportedEvent {
            source_identifier: text(event, "SourceIdentifier"),
            source_type: text(event, "SourceType"),
            categories: texts(event, "EventCategory"),
            message: text(event, "Message"),
            source_arn: text(event, "SourceArn"),
        })
        .collect()
}

/// RULE: every parameter a modify settles records one configuration-change event of its
/// group, which `DescribeEvents` reports with the group's identifier, the
/// `db-parameter-group` source type, the `configuration change` category, the group's `pg`
/// source ARN and a message naming the parameter, the value and the apply method settled.
#[tokio::test]
async fn a_parameter_change_records_the_groups_configuration_change_event() {
    let router = emulator();
    for row in ROWS {
        let case = row.case;
        expect_ok(
            case,
            call(
                &router,
                row.create,
                &[
                    (row.key, row.group),
                    ("DBParameterGroupFamily", row.family),
                    ("Description", "a configuration-change row"),
                ],
            )
            .await,
        );
        // A group that was only created has changed no parameter, so it has no event yet.
        let before = expect_ok(
            case,
            call(
                &router,
                "DescribeEvents",
                &[
                    ("SourceType", SOURCE_TYPE),
                    ("SourceIdentifier", row.group),
                ],
            )
            .await,
        );
        assert_eq!(
            reported_events(&before),
            Vec::new(),
            "case {case:?}: a group whose parameters nobody changed has no event, got {before}"
        );

        let mut params: Vec<(&str, &str)> = vec![
            (row.key, row.group),
            ("Parameters.Parameter.1.ParameterName", row.parameter),
            ("Parameters.Parameter.1.ParameterValue", row.value),
        ];
        if let Some(asked) = row.asked_apply_method {
            params.push(("Parameters.Parameter.1.ApplyMethod", asked));
        }
        expect_ok(case, call(&router, row.modify, &params).await);

        let listed = expect_ok(
            case,
            call(
                &router,
                "DescribeEvents",
                &[
                    ("SourceType", SOURCE_TYPE),
                    ("SourceIdentifier", row.group),
                ],
            )
            .await,
        );
        let expected = ReportedEvent {
            source_identifier: row.group.to_string(),
            source_type: SOURCE_TYPE.to_string(),
            categories: vec![CATEGORY.to_string()],
            message: format!(
                "Updated parameter {} to {} with apply method {}",
                row.parameter, row.value, row.settled_apply_method
            ),
            source_arn: format!("arn:aws:rds:{REGION}:{ACCOUNT}:pg:{}", row.group),
        };
        assert_eq!(
            reported_events(&listed),
            vec![expected],
            "case {case:?}: expected the one configuration-change event of {}, got {listed}",
            row.group
        );

        // The event is narrowed the way every other recorded event is: another source type
        // reports none of it, and so does a category the change was not recorded under.
        for (narrowing, params) in [
            (
                "another source type",
                vec![
                    ("SourceType", "db-instance"),
                    ("SourceIdentifier", row.group),
                ],
            ),
            (
                "another category",
                vec![
                    ("SourceType", SOURCE_TYPE),
                    ("SourceIdentifier", row.group),
                    ("EventCategories.EventCategory.1", "failure"),
                ],
            ),
            (
                "another source identifier",
                vec![
                    ("SourceType", SOURCE_TYPE),
                    ("SourceIdentifier", "emu-cfg-no-such-group"),
                ],
            ),
        ] {
            let narrowed = expect_ok(case, call(&router, "DescribeEvents", &params).await);
            assert_eq!(
                reported_events(&narrowed),
                Vec::new(),
                "case {case:?}: a read narrowed by {narrowing} reports none of this event, \
                 got {narrowed}"
            );
        }
    }

    // Every row's event is in the one region log, which a read naming no source at all
    // reports: the events are the changes this suite made and nothing else.
    let all = expect_ok("the whole log", call(&router, "DescribeEvents", &[] as &[(&str, &str)]).await);
    let reported = reported_events(&all);
    assert_eq!(
        reported.len(),
        ROWS.len(),
        "expected one event per row, got {reported:?}"
    );
    assert!(
        reported
            .iter()
            .all(|event| event.source_type == SOURCE_TYPE && event.categories == [CATEGORY]),
        "every recorded change is a configuration change of a parameter group, got {reported:?}"
    );
}
