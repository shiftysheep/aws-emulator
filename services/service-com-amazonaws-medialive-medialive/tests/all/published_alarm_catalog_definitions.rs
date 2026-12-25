// SPDX-License-Identifier: CC0-1.0

//! WHAT one row of the AWS-provided cloudwatch alarm template catalog reports,
//! end to end over the restJson1 wire: the published definition of an alarm and
//! of the group that publishes it.
//!
//! The rule under test: an AWS-published catalog read serves the catalog's own
//! table — every group the service publishes, every template published in it,
//! and for each row the published value of every member (a group's `Name`,
//! `Description` and `TemplateCount`; a template's `GroupId`, `Name`,
//! `TargetResourceType`, `MetricName`, `Statistic`, `Period`,
//! `ComparisonOperator`, `Threshold`, `EvaluationPeriods`, `DatapointsToAlarm`,
//! `TreatMissingData` and `Description`) — rather than a row and a sentence
//! computed from the alarm's own parameters. `Description` is "A resource's
//! optional description" and `MetricName` "Must be compatible with
//! targetResourceType", so a published description explains the metric the alarm
//! watches: it is catalog prose, not a restatement of the row's thresholds.
//! Because the table belongs to the SERVICE, the same row is reported on every
//! call, through every regional endpoint and in every process.
//!
//! The suites are TABLES. The first spans the published definitions a recording
//! of this catalog reports — three templates, differing along the member whose
//! published value is reported (prose, a missing-data treatment, a name, a whole
//! alarm definition) and along the group and target resource type they belong to
//! — read through both readers, two regional endpoints and two processes. The
//! second spans the groups of the catalog that publish templates for one target
//! resource type, with the whole group row and every template in it.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted is
//! the emulator's wire behaviour and not an internal table's contents.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{is_aws_provided, list_entries, percent_encoded, reported, GROUPS, TEMPLATES};
use crate::wire::{call_in_region, medialive, DEFAULT_REGION};

/// A second regional endpoint, because a published row belongs to the service
/// and not to a region's account.
const OTHER_REGION: &str = "eu-central-1";

/// The group whose templates the catalog publishes for `ELEMENTAL_INFERENCE_FEED`
/// resources, as a recording of this catalog reports it: the id it is published
/// under, its `Name`, its `Description` and the number of templates in it.
/// Catalog data — the same in every account, every region and every process.
const INFERENCE_FEED_GROUP: (&str, &str, &str, usize) = (
    "aws-9837364",
    "AWS-ElementalInferenceFeedWorkflows",
    "Recommended alarms for AWS Elemental Inference feeds associated with a MediaLive channel",
    4,
);

/// The `CloudWatchAlarmTemplateTargetResourceType` that group's templates
/// generate alarms for (`smithy_query(query="shape",
/// shape="CloudWatchAlarmTemplateTargetResourceType")` declares it among the ten
/// resource types a template may target).
const INFERENCE_FEED_TARGET: &str = "ELEMENTAL_INFERENCE_FEED";

/// The published definitions a recording of this catalog reports, as
/// (the published template id, the member, the value the catalog publishes it
/// with).
///
/// Each row is a member whose published value a client reads and acts on: the
/// prose it shows a human, the missing-data treatment an alarm built from the
/// template inherits, the name a client resolves the template by, and the alarm
/// definition itself. They span three published templates in three published
/// groups and two target resource types, so the rule is asserted over the
/// catalog's rows rather than over one of them.
fn published_definitions() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        // The whole published definition of one alarm, including the prose that
        // names what the alarm watches rather than its thresholds.
        ("aws-0165772", "groupId", json!("aws-9837364")),
        (
            "aws-0165772",
            "name",
            json!("AWS-GetMetadataErrors-ElementalInferenceFeedWorkflows"),
        ),
        (
            "aws-0165772",
            "targetResourceType",
            json!(INFERENCE_FEED_TARGET),
        ),
        ("aws-0165772", "metricName", json!("GetMetadataRequestCount")),
        ("aws-0165772", "statistic", json!("Sum")),
        ("aws-0165772", "period", json!(60)),
        (
            "aws-0165772",
            "comparisonOperator",
            json!("GreaterThanThreshold"),
        ),
        ("aws-0165772", "threshold", json!(0.0)),
        ("aws-0165772", "evaluationPeriods", json!(1)),
        ("aws-0165772", "datapointsToAlarm", json!(1)),
        ("aws-0165772", "treatMissingData", json!("notBreaching")),
        (
            "aws-0165772",
            "description",
            json!(
                "Failed requests for Elemental Inference results, such as crop points and \
                 subtitles. Creates one alarm for 4xx and one for 5xx."
            ),
        ),
        ("aws-0165772", "tags", json!({})),
        // A published description that explains the metric: prose a sentence
        // built from the row's statistic, threshold and periods cannot produce.
        (
            "aws-0253256",
            "description",
            json!(
                "The number of seconds in which the channel input contained one or more \
                 unrecoverable packets. For a channel that implements automatic input failover \
                 we recommend that you choose the dimension set that includes the \
                 ActiveInputFailoverLabel dimension so that you get data for only one input."
            ),
        ),
        ("aws-0253256", "metricName", json!("ChannelInputErrorSeconds")),
        ("aws-0253256", "treatMissingData", json!("missing")),
        // A published missing-data treatment that is not the one most rows of
        // the catalog carry, so it cannot come from a default.
        ("aws-0563153", "treatMissingData", json!("missing")),
        ("aws-0563153", "metricName", json!("InputLossSeconds")),
        ("aws-0563153", "statistic", json!("Maximum")),
    ]
}

/// Every template the SERVICE publishes in `region`, keyed by its `Id`.
async fn published_templates(
    router: &MultiServiceRouter,
    region: &str,
) -> BTreeMap<String, Value> {
    list_entries(router, region, TEMPLATES, "cloudWatchAlarmTemplates")
        .await
        .into_iter()
        .filter(is_aws_provided)
        .map(|template| (reported(&template, "id"), template))
        .collect()
}

/// One `GetCloudWatchAlarmTemplate`/`GetCloudWatchAlarmTemplateGroup` on
/// `identifier`, which `Identifier` admits as "either be its id or current name".
async fn get(
    router: &MultiServiceRouter,
    region: &str,
    collection: &str,
    identifier: &str,
) -> Value {
    let uri = format!("{collection}/{}", percent_encoded(identifier));
    let (status, body) = call_in_region(router, region, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "expected GET {uri} to answer 200, got {status}: {body}"
    );
    body
}

/// Rule: each member of a published alarm template reports the value the catalog
/// publishes for that id — through the listing and through the single get, and
/// identically through another regional endpoint and in another process.
///
/// The rows are the published definitions this suite's table spells out, each
/// read in four places.
#[tokio::test]
async fn every_published_member_is_served_as_the_catalog_publishes_it() {
    let here = medialive();
    let elsewhere = medialive();

    let readings: [(&str, BTreeMap<String, Value>); 3] = [
        ("the default region", published_templates(&here, DEFAULT_REGION).await),
        ("another region", published_templates(&here, OTHER_REGION).await),
        (
            "another process",
            published_templates(&elsewhere, DEFAULT_REGION).await,
        ),
    ];

    for (id, member, published) in published_definitions() {
        for (where_read, catalog) in &readings {
            let case = format!("{id}.{member} in {where_read}");
            let template = catalog.get(id).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the published template among {:?}",
                    catalog.keys().collect::<Vec<&String>>()
                )
            });
            assert_eq!(
                template.get(member).cloned().unwrap_or(Value::Null),
                published,
                "case {case:?}: expected the published value {published}, got {:?}",
                template.get(member)
            );
        }

        // The single get answers from the same published row, by the id and by
        // the name the catalog publishes it under.
        let listed = &readings[0].1[id];
        for identifier in [id.to_string(), reported(listed, "name")] {
            let case = format!("{id}.{member} read by {identifier:?}");
            let read = get(&here, DEFAULT_REGION, TEMPLATES, &identifier).await;
            assert_eq!(
                read.get(member).cloned().unwrap_or(Value::Null),
                published,
                "case {case:?}: expected the published value {published}, got {:?}",
                read.get(member)
            );
        }
    }
}

/// Rule: a group the service publishes reports its own published row — its
/// `Name`, the `Description` it is published with and the count of the templates
/// in it — and the catalog serves every template published in it, each targeting
/// the resource type that group publishes alarms for.
///
/// The rows are the group's members, then every template the group publishes,
/// read through the listing and through the get by both identifier forms.
#[tokio::test]
async fn a_published_group_serves_the_templates_published_in_it() {
    let router = medialive();
    let (group_id, group_name, group_description, template_count) = INFERENCE_FEED_GROUP;

    let groups = list_entries(
        &router,
        DEFAULT_REGION,
        GROUPS,
        "cloudWatchAlarmTemplateGroups",
    )
    .await;
    let group = groups
        .iter()
        .find(|group| reported(group, "id") == group_id)
        .unwrap_or_else(|| {
            panic!(
                "expected the published group {group_id} among {:?}",
                groups
                    .iter()
                    .map(|group| reported(group, "id"))
                    .collect::<Vec<String>>()
            )
        });

    for (member, published) in [
        ("id", json!(group_id)),
        ("name", json!(group_name)),
        ("description", json!(group_description)),
        ("templateCount", json!(template_count)),
        ("tags", json!({})),
        (
            "arn",
            json!(format!(
                "arn:aws:medialive:{DEFAULT_REGION}::cloudwatch-alarm-template-group:{group_id}"
            )),
        ),
    ] {
        assert_eq!(
            group.get(member).cloned().unwrap_or(Value::Null),
            published,
            "case {member:?}: expected the published value {published}, got {:?}",
            group.get(member)
        );
    }

    // Both identifier forms resolve the published group to the same row.
    for identifier in [group_id, group_name] {
        let read = get(&router, DEFAULT_REGION, GROUPS, identifier).await;
        for member in ["id", "name", "description", "arn"] {
            assert_eq!(
                read.get(member).cloned().unwrap_or(Value::Null),
                group.get(member).cloned().unwrap_or(Value::Null),
                "case {identifier:?}/{member}: expected the get to report the listed value, \
                 got {:?} against {:?}",
                read.get(member),
                group.get(member)
            );
        }
    }

    // Every template the group publishes is served, each targeting the resource
    // type the group publishes alarms for, and the count the group reports is
    // that many.
    let catalog = published_templates(&router, DEFAULT_REGION).await;
    let published_in_group: BTreeSet<String> = catalog
        .iter()
        .filter(|(_, template)| reported(template, "groupId") == group_id)
        .map(|(id, _)| id.clone())
        .collect();
    assert_eq!(
        published_in_group.len(),
        template_count,
        "expected the {template_count} templates the catalog publishes in {group_name}, \
         got {published_in_group:?}"
    );

    for id in &published_in_group {
        let case = format!("published template {id}");
        let template = &catalog[id];
        assert_eq!(
            template.get("targetResourceType").cloned().unwrap_or(Value::Null),
            json!(INFERENCE_FEED_TARGET),
            "case {case:?}: expected the resource type the group publishes alarms for, got {:?}",
            template.get("targetResourceType")
        );
        assert_eq!(
            reported(template, "arn"),
            format!("arn:aws:medialive:{DEFAULT_REGION}::cloudwatch-alarm-template:{id}"),
            "case {case:?}: expected the service-owned ARN built from the published id, got {:?}",
            template.get("arn")
        );
        let read = get(&router, DEFAULT_REGION, TEMPLATES, id).await;
        assert_eq!(
            reported(&read, "groupId"),
            group_id,
            "case {case:?}: expected the get to report the publishing group, got {:?}",
            read.get("groupId")
        );
    }
}
