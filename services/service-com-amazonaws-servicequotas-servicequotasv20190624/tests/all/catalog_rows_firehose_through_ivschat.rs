// SPDX-License-Identifier: CC0-1.0

//! A default-quota row carries the quota the service publishes under ITS OWN `QuotaCode`,
//! asserted over the nine catalogs this suite covers (`firehose`, `rds`, `sso`, `monitoring`,
//! `ses`, `directconnect`, `emr-containers`, `iottwinmaker` and `ivschat`).
//!
//! THE RULE: for a given `ServiceCode`, `ListAWSDefaultServiceQuotas` serves the quotas that
//! service publishes, each row keyed by its `QuotaCode` and carrying the `QuotaName`, `Value`,
//! `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`, `QuotaContext` and
//! `Description` published UNDER THAT CODE — never a neighbouring quota's and never a wording
//! of this emulator's — and a code the service publishes answers a row rather than nothing. A
//! quota the service publishes as a quota OF ONE RESOURCE says so: it is published as
//! adjustable with the `RESOURCE` scope and the resource type its plane applies to, so a client
//! reading it is told both that the limit can be raised and that it is counted per resource.
//!
//! * BINDING — each pinned code reports its own quota's members, through the listing and
//!   through the single `GetAWSDefaultServiceQuota` read alike, at every endpoint the catalog
//!   is published at.
//! * SCOPE — a per-resource row answers on the resource plane (a `ContextId` selects a
//!   resource's record and an increase may be asked for it), while a row managed for the
//!   account answers on the account plane and refuses a `ContextId`.
//! * IDENTITY — one quota is published under one code, so no catalog publishes a name twice.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each of
//! the nine service codes, which states which quota each `QuotaCode` publishes and the members
//! published under it, as `src/state/quota_rows.rs` and `src/state/quota_rows/*.rs` carry them.
//! A member no source available here states is a choice of this catalog rather than a published
//! fact, so the row leaves it out of the pinning ([`Row::value`] and [`Row::description`] are
//! `None` for such a member) and nothing is asserted about it. No value here is a per-run one:
//! a published catalog row reads the same for every caller and every Region.
//!
//! The table spans what the rule generalises over rather than one recorded row: nine service
//! codes; per-API rates, per-API throttles and per-resource capacities beside counted planes, a
//! measured size and a timeout; `None` beside `Megabytes` and `Milliseconds` units; adjustable
//! rows beside hard limits; limits from 5 to 500 000; the one-second rate window beside the
//! five-minute count window and rows with no window at all; rows metered by a `CallCount`, by a
//! `ResourceCount` and by nothing; rows published with a resource scope beside rows managed for
//! the account; and rows this issue never cited (the delivery-stream plane of an account), so
//! the rule is asserted past the cited cases.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `call_count`, `resource_count`) is the one `quota_workflow.rs` owns. The ROW SHAPE is this
//! suite's own rather than that module's `PublishedRow`: the shared shape pins neither a
//! `QuotaContext` nor an unsourced `Value`, and adding either to its `expected_facts` /
//! `served_facts` readers would make every other catalog suite that shares them assert a
//! context and a limit it deliberately pins nothing about.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, resource_count,
    Client, Metric, ACCOUNT,
};

/// The nine catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "firehose",
    "rds",
    "sso",
    "monitoring",
    "ses",
    "directconnect",
    "emr-containers",
    "iottwinmaker",
    "ivschat",
];

/// The `AWS/Usage` display names the metered rows pinned here are published under.
const FIREHOSE_USAGE: &str = "Firehose";
const RDS_DATA_API_USAGE: &str = "RDS Data API";
const RDS_USAGE: &str = "RDS";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const SES_USAGE: &str = "SES";
const DIRECT_CONNECT_USAGE: &str = "Direct Connect";
const EMR_CONTAINERS_USAGE: &str = "EMR Containers";
const IVSCHAT_USAGE: &str = "IVSChat";

/// The resource type Amazon Data Firehose publishes its per-stream capacities against.
const DELIVERY_STREAM: &str = "AWS::KinesisFirehose::DeliveryStream";

/// The `QuotaContext` a row published as a quota OF ONE RESOURCE carries: the scope the
/// records of the quota answer for, the resource type that plane applies to and the level an
/// increase may be asked for at.
struct Context {
    scope: &'static str,
    scope_type: &'static str,
    adjustable_at_level: &'static str,
}

/// The context of a capacity Amazon Data Firehose publishes PER DELIVERY STREAM.
const PER_DELIVERY_STREAM: Context = Context {
    scope: "RESOURCE",
    scope_type: DELIVERY_STREAM,
    adjustable_at_level: "PER_RESOURCE",
};

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    /// The published `Value`, where a source available here states it; `None` for a row whose
    /// quota is sourced but whose limit is not.
    value: Option<f64>,
    unit: &'static str,
    adjustable: bool,
    /// The published `Description`, where a source available here states it; `None` for a row
    /// the catalog words in its service's own class voice.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)`, for a row published over a window.
    period: Option<(i32, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, where it publishes one.
    metric: Option<Metric>,
    /// The `QuotaContext` every record of the quota reports, for a quota published as a quota
    /// of one resource; `None` for a quota managed for the account, which publishes none.
    context: Option<Context>,
}

/// The rows this suite pins, service by service.
fn rows() -> Vec<Row> {
    vec![
        // firehose — the three capacities of ONE delivery stream: published as raisable for an
        // individual stream, with the stream's own resource type named in the context every
        // record reports, over the one-second window a rate carries and with no API call count
        // (they meter a stream's throughput, not an operation's calls).
        Row {
            service_code: "firehose",
            quota_code: "L-17D4EADE",
            quota_name: "Rate of records",
            value: Some(500_000.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum capacity in records per second for a delivery stream in the \
                 current Region.",
            ),
            period: Some((1, "SECOND")),
            metric: None,
            context: Some(PER_DELIVERY_STREAM),
        },
        Row {
            service_code: "firehose",
            quota_code: "L-7681C790",
            quota_name: "Rate of Put requests",
            value: Some(2000.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of combined PutRecord and PutRecordBatch requests per \
                 second for a delivery stream in the current Region.",
            ),
            period: Some((1, "SECOND")),
            metric: None,
            context: Some(PER_DELIVERY_STREAM),
        },
        Row {
            service_code: "firehose",
            quota_code: "L-937C879B",
            quota_name: "Rate of data",
            value: Some(5.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum capacity in mebibyte per second for a delivery stream in the \
                 current Region.",
            ),
            period: Some((1, "SECOND")),
            metric: None,
            context: Some(PER_DELIVERY_STREAM),
        },
        // The DELIVERY-STREAM plane of the ACCOUNT, a row this issue never cited: a count of
        // resources managed for the account, so it reports no context at all beside the three
        // per-stream rows above.
        Row {
            service_code: "firehose",
            quota_code: "L-14BB0BE7",
            quota_name: "Delivery streams",
            value: Some(5000.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of delivery streams you can create in this account in the \
                 current Region.",
            ),
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(FIREHOSE_USAGE, "DeliveryStreams")),
            context: None,
        },
        // rds — the Data API's request RATE, metered by the call count of the Data API's own
        // usage rather than of one operation; the DB SHARD GROUP plane, published over the
        // five-minute window with no series at all; and the JSON response SIZE in megabytes.
        Row {
            service_code: "rds",
            quota_code: "L-ECDFB241",
            quota_name: "Data API requests per second",
            value: Some(1000.0),
            unit: "None",
            adjustable: false,
            description: None,
            period: Some((1, "SECOND")),
            metric: Some(call_count(RDS_DATA_API_USAGE, "All")),
            context: None,
        },
        Row {
            service_code: "rds",
            quota_code: "L-75AC651F",
            quota_name: "DB shard groups",
            value: Some(5.0),
            unit: "None",
            adjustable: true,
            description: None,
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(RDS_USAGE, "DBShardGroup")),
            context: None,
        },
        Row {
            service_code: "rds",
            quota_code: "L-C0506D15",
            quota_name: "Data API maximum size of JSON response string",
            value: Some(10.0),
            unit: "Megabytes",
            adjustable: false,
            description: None,
            period: None,
            metric: None,
            context: None,
        },
        // sso — the USERS one identity store supports, the largest limit pinned here.
        Row {
            service_code: "sso",
            quota_code: "L-3C8D41A0",
            quota_name: "Number of users supported in IAM Identity Center",
            value: Some(1_000_000.0),
            unit: "None",
            adjustable: true,
            description: Some("The default number of users supported in IAM Identity Center."),
            period: None,
            metric: None,
            context: None,
        },
        // monitoring — the QUERY-DEFINITION read's rate, a row of CloudWatch's per-API rate
        // class, beside the PromQL ALARM count published over the five-minute window with no
        // series.
        Row {
            service_code: "monitoring",
            quota_code: "L-25F0DE0E",
            quota_name: "Rate of GetMetricDataQueryDefinition requests",
            value: Some(5.0),
            unit: "None",
            adjustable: false,
            description: Some(
                "The maximum number of GetMetricDataQueryDefinition requests that you can \
                 make, per second, in this account in the current region.",
            ),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDWATCH_USAGE, "GetMetricDataQueryDefinition")),
            context: None,
        },
        Row {
            service_code: "monitoring",
            quota_code: "L-857D2C24",
            quota_name: "Number of PromQL alarms",
            value: Some(15_000.0),
            unit: "None",
            adjustable: false,
            description: Some(
                "The maximum number of PromQL alarms that you can have in this account in the \
                 current region.",
            ),
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(CLOUDWATCH_USAGE, "PromQLAlarm")),
            context: None,
        },
        // ses — the EMAIL IDENTITY plane of the Region, counted by the service's resource-count
        // series for that identity type over the window those counts are published on.
        Row {
            service_code: "ses",
            quota_code: "L-5C01A92C",
            quota_name: "Email identity count",
            value: Some(10_000.0),
            unit: "None",
            adjustable: true,
            description: None,
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(SES_USAGE, "EmailIdentity")),
            context: None,
        },
        // directconnect — the LAGs of a Region, with the sentence this service words an AWS
        // REGION with, beside the Direct Connect GATEWAY plane of the account.
        Row {
            service_code: "directconnect",
            quota_code: "L-42DEC0EF",
            quota_name: "LAGs per Region",
            value: Some(10.0),
            unit: "None",
            adjustable: false,
            description: Some(
                "The maximum number of link aggregation groups (LAGs) per AWS Region.",
            ),
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(DIRECT_CONNECT_USAGE, "LagsPerRegion")),
            context: None,
        },
        Row {
            service_code: "directconnect",
            quota_code: "L-62B7491E",
            quota_name: "Direct Connect gateways per account",
            value: Some(200.0),
            unit: "None",
            adjustable: false,
            description: Some("The maximum number of AWS Direct Connect gateways per account."),
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(
                DIRECT_CONNECT_USAGE,
                "DirectConnectGateway",
            )),
            context: None,
        },
        // emr-containers — the two planes of an API throttle, each metered by that operation's
        // own call count and published over no window: the SUSTAINED rate, worded as the
        // requests this service processes per second, and a BURST allowance.
        Row {
            service_code: "emr-containers",
            quota_code: "L-0E144DD3",
            quota_name: "CreateManagedEndpoint API throttle rate quota",
            value: Some(1.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of CreateManagedEndpoint API requests can be processed per \
                 second in this account in the current Region.",
            ),
            period: None,
            metric: Some(call_count(EMR_CONTAINERS_USAGE, "CreateManagedEndpoint")),
            context: None,
        },
        Row {
            service_code: "emr-containers",
            quota_code: "L-153AD8B0",
            quota_name: "CreateVirtualCluster API throttle burst quota",
            value: None,
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of CreateVirtualCluster API requests allowed to be \
                 processed in one burst in this account in the current Region.",
            ),
            period: None,
            metric: Some(call_count(EMR_CONTAINERS_USAGE, "CreateVirtualCluster")),
            context: None,
        },
        // iottwinmaker — the planes of one job, one workspace and one entity, each worded as
        // this service words its own, beside the TAGS of one resource.
        Row {
            service_code: "iottwinmaker",
            quota_code: "L-56552C16",
            quota_name: "Number of SiteWise import resources per job",
            value: Some(5_000.0),
            unit: "None",
            adjustable: true,
            description: Some("The maximum number of SiteWise import resources per job."),
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "iottwinmaker",
            quota_code: "L-E97A4C92",
            quota_name: "Component types per workspace",
            value: Some(1_000.0),
            unit: "None",
            adjustable: true,
            description: Some("The maximum number of unique component types per workspace."),
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "iottwinmaker",
            quota_code: "L-FE672086",
            quota_name: "Components per entity",
            value: Some(30.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of components that can be defined on one entity.",
            ),
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "iottwinmaker",
            quota_code: "L-43909161",
            quota_name: "Number of TwinMaker export resources per job",
            value: Some(100_000.0),
            unit: "None",
            adjustable: true,
            description: None,
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "iottwinmaker",
            quota_code: "L-2064CF20",
            quota_name: "Number of SiteWise export resources per job",
            value: Some(5_000.0),
            unit: "None",
            adjustable: true,
            description: None,
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "iottwinmaker",
            quota_code: "L-6A666826",
            quota_name: "Tags per resource",
            value: Some(50.0),
            unit: "None",
            adjustable: false,
            description: Some(
                "The maximum number of tags that can be placed on any resource with an ARN \
                 (like workspace, entity, component type, etc.).",
            ),
            period: None,
            metric: None,
            context: None,
        },
        // ivschat — the DisconnectUser rate, worded as the requests that may be made across all
        // the account's rooms; the room and logging-configuration planes, worded as the
        // resources that may be created per account; the handler TIMEOUT in milliseconds, which
        // names the fallback result the service applies on a timeout; and the CONCURRENT
        // CONNECTION plane, metered by this service's resource count.
        Row {
            service_code: "ivschat",
            quota_code: "L-0CF8D910",
            quota_name: "Rate of DisconnectUser requests",
            value: Some(100.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of DisconnectUser requests that can be made per second \
                 across all your rooms.",
            ),
            period: Some((1, "SECOND")),
            metric: None,
            context: None,
        },
        Row {
            service_code: "ivschat",
            quota_code: "L-85B84D18",
            quota_name: "Rooms",
            value: Some(50_000.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of rooms that can be created per account in the current \
                 AWS region.",
            ),
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "ivschat",
            quota_code: "L-F87B0F22",
            quota_name: "Logging Configurations",
            value: Some(10.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of logging configurations that can be created per account \
                 in the current AWS region.",
            ),
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "ivschat",
            quota_code: "L-12580D29",
            quota_name: "Message review handler timeout period",
            value: Some(200.0),
            unit: "Milliseconds",
            adjustable: false,
            // The sentence the recorded listing states under this code, which names the
            // Region the handlers are configured in and what the service does with a message
            // once the timeout is exceeded.
            description: Some(
                "Timeout period in milliseconds for all your message review handlers in the \
                 current AWS Region. If this is exceeded, the message is allowed or denied \
                 depending on the value of the fallbackResult field you configured for the \
                 message review handler.",
            ),
            period: None,
            metric: None,
            context: None,
        },
        Row {
            service_code: "ivschat",
            quota_code: "L-2D7A45DA",
            quota_name: "Concurrent chat connections",
            value: Some(50_000.0),
            unit: "None",
            adjustable: true,
            description: Some(
                "The maximum number of concurrent chat connections per account, across all \
                 your rooms in the current AWS region.",
            ),
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(IVSCHAT_USAGE, "ConcurrentChatConnections")),
            context: None,
        },
    ]
}

/// Every catalog this suite covers, each indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// The members of `record` a pinned row states a published value for, as one comparable value.
fn facts(record: &Value, row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": record["QuotaName"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
        "QuotaContext": record.get("QuotaContext").cloned().unwrap_or(Value::Null),
    });
    if row.value.is_some() {
        facts["Value"] = record["Value"].clone();
    }
    if row.description.is_some() {
        facts["Description"] = record
            .get("Description")
            .cloned()
            .unwrap_or(Value::Null);
    }
    facts
}

/// What those members must read for `row`.
fn expected_facts(row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": row.quota_name,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        // Every quota of these catalogs is published per Region, never account-wide.
        "GlobalQuota": false,
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, |metric| metric.published()),
        "QuotaContext": row.context.as_ref().map_or(Value::Null, |context| json!({
            "ContextScope": context.scope,
            "ContextScopeType": context.scope_type,
            "AdjustableAtLevel": context.adjustable_at_level,
        })),
    });
    if let Some(value) = row.value {
        facts["Value"] = json!(value);
    }
    if let Some(description) = row.description {
        facts["Description"] = json!(description);
    }
    facts
}

/// A code the service publishes resolves to its OWN quota's row, in the listing and in the
/// single read alike, at every endpoint the catalog is published at.
#[tokio::test]
async fn a_published_code_resolves_to_its_own_quota() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region and only the ARN's Region
    // segment may differ between them.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let catalogs = catalogs(&caller).await;

        for row in &rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let wanted = expected_facts(row);

            let listed = catalogs[row.service_code]
                .get(row.quota_code)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalogs[row.service_code].keys().collect::<Vec<_>>()
                    )
                });
            assert_eq!(
                facts(listed, row),
                wanted,
                "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS default quota's ARN names the Region, the service code \
                 and the quota code, got {listed}"
            );

            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                facts(&single, row),
                wanted,
                "case {case} in GetAWSDefaultServiceQuota: expected {wanted}, got {single}"
            );
        }
    }
}

/// A quota published as a quota OF ONE RESOURCE is read and raised on the resource plane: a
/// `ContextId` selects one resource's record and an increase may be asked for it, while the
/// account plane it has none of answers neither. A row managed for the account is the other way
/// round.
#[tokio::test]
async fn a_per_resource_row_answers_on_the_plane_it_is_counted_on() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    // One delivery stream of this account, as a `ContextId` naming the resource the per-stream
    // capacities are counted on.
    let stream = format!("arn:aws:firehose:us-east-1:{ACCOUNT}:deliverystream/probe");

    for row in &rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let mut scoped = pair.clone();
        scoped["ContextId"] = json!(stream);

        if row.context.is_some() {
            let read = caller.ok("GetServiceQuota", scoped.clone()).await["Quota"].clone();
            assert_eq!(
                read["QuotaContext"]["ContextId"],
                json!(stream),
                "case {case}: the record must name the resource asked for, got {read}"
            );
            // No account-wide plane to read or to raise: the quota is published as one of a
            // resource.
            let (status, error) = caller.refused("GetServiceQuota", pair.clone()).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota of one resource has no account-wide record"
            );

            let mut increase = scoped;
            increase["DesiredValue"] = json!(row.value.unwrap_or(1.0) * 2.0);
            let requested = caller.ok("RequestServiceQuotaIncrease", increase).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    requested["QuotaCode"].clone(),
                    requested["QuotaContext"]["ContextId"].clone()
                ),
                (json!(row.quota_code), json!(stream)),
                "case {case}: a quota published as adjustable per resource records an increase \
                 for that resource, got {requested}"
            );
        } else {
            let read = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
            assert!(
                read.get("QuotaContext").is_none_or(Value::is_null),
                "case {case}: a quota managed for the account publishes no context, got {read}"
            );
            let (status, error) = caller.refused("GetServiceQuota", scoped).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota managed for the account has no resource plane"
            );
        }
    }
}

/// One code carries one quota and one quota is published under one code, over the WHOLE catalog
/// of each covered service rather than only the rows pinned above.
#[tokio::test]
async fn a_catalog_publishes_each_quota_under_one_code() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalogs = catalogs(&caller).await;

    for row in &rows() {
        let carriers = codes_publishing(&catalogs[row.service_code], row.quota_name);
        assert_eq!(
            carriers,
            vec![&row.quota_code.to_string()],
            "case {} {:?}: expected the quota under exactly its own code, got {carriers:?}",
            row.service_code,
            row.quota_name
        );
    }

    for service_code in SERVICE_CODES {
        for (code, quota) in &catalogs[service_code] {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            let carriers = codes_publishing(&catalogs[service_code], name);
            assert_eq!(
                carriers,
                vec![code],
                "case {service_code} {name:?}: one quota is published under one code, got \
                 {carriers:?}"
            );
        }
    }
}

/// A guard on the TABLE rather than on the emulator: it must span the class the rule is about,
/// or the assertions over it would be one shape of row repeated. It fails only if a later edit
/// narrows the table.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();

    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let units: BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 3,
        "expected the table to span the units a measured plane is published in, got {units:?}"
    );

    let windows: BTreeSet<Option<(i32, &str)>> = rows.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 3,
        "expected the table to span the one-second rate window, the five-minute count window \
         and no window at all, got {windows:?}"
    );

    let series: BTreeSet<&str> = rows
        .iter()
        .filter_map(|row| row.metric.as_ref().map(|metric| metric.metric_name))
        .collect();
    assert!(
        series.contains("CallCount")
            && series.contains("ResourceCount")
            && rows.iter().any(|row| row.metric.is_none()),
        "expected the table to span the series a row is metered by, got {series:?}"
    );

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        rows.iter().any(|row| row.context.is_some())
            && rows.iter().any(|row| row.context.is_none()),
        "expected the table to span both planes a quota is counted on"
    );
    assert!(
        rows.iter().any(|row| row.description.is_some())
            && rows.iter().any(|row| row.description.is_none()),
        "expected the table to span both sentence provenances"
    );

    let limits: BTreeSet<u64> = rows
        .iter()
        .filter_map(|row| row.value.map(|value| value as u64))
        .collect();
    assert!(
        limits.len() >= 10 && limits.contains(&5) && limits.contains(&1_000_000),
        "expected the table to span the magnitudes a published limit takes, got {limits:?}"
    );
}
