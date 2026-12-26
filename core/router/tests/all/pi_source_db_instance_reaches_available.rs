// SPDX-License-Identifier: CC0-1.0

//! The Performance Insights SOURCE DB INSTANCE: the resource a client provisions before it
//! can read any Performance Insights answer, driven on the ASSEMBLED emulator the way a
//! client that places its database in a VPC drives it.
//!
//! RULE: an accepted `CreateDBInstance` is answered in the TRANSIENT `creating` status and
//! then converges to `available` in bounded time on the service's own clock — no further call
//! of the caller's performs the promotion, and a REPORT is what materialises it, so a client
//! that only ever reads (`DescribeDBInstances`) reaches the status it is owed, through
//! WHICHEVER report it polls with. That holds whatever the create carried: the storage type,
//! the Performance Insights retention period, the Database Insights mode, the initial
//! database, the engine, the DB subnet group the instance is placed in and the VPC security
//! groups it belongs to are all SETTINGS of the instance, none of them a gate on provisioning
//! finishing. Once the instance is available it keeps every value its create decided, a report
//! moves nothing that was not already due, and the `DbiResourceId` it published is the handle
//! Performance Insights addresses it by: the engine Amazon RDS recorded for that id decides
//! which `ServiceType` may read it — the owning one is served, the other is refused with the
//! modelled `InvalidArgumentException` naming that engine, and the refusal changes nothing the
//! owning `ServiceType` sees.
//!
//! The suite lives beside the router because the flow spans three services: Amazon EC2 owns
//! the VPC, the subnets and the security group the instance is placed in, Amazon RDS mints the
//! instance and its resource id, and Performance Insights answers for that id. A crate-local
//! RDS suite can see no EC2 answer at all, and the `pi` crate's own suites can only seed the
//! shared data-source directory by hand.
//!
//! ONE table spans every axis the rule generalises over, each row a different combination:
//!
//! * the CREATE SHAPE — the engine family, the storage type (`gp2`, `gp3`, none at all so the
//!   service picks), the retention period (the documented default asked for explicitly, a long
//!   one, none at all), the Database Insights mode (named `standard`, named `advanced`, left
//!   out) and the initial database (named, left out);
//! * the PLACEMENT — subnets the account's own network already carries against subnets the
//!   caller created in a VPC of its own, behind a security group that permits one inbound rule
//!   or none at all;
//! * the REPORT the wait is performed through — a describe addressed by identifier, one scoped
//!   by the `db-instance-id` or the `dbi-resource-id` filter, and the region-wide report, which
//!   names no instance at all.
//!
//! The recorded Performance Insights source shape — the account's own subnets, an ingress-less
//! group, `gp2` storage, a retention period of 7, no `DBName` and no `DatabaseInsightsMode`,
//! polled by identifier — is ONE row among them.
//!
//! The span a provisioning instance is owed is deliberately NON-ZERO — a caller reading
//! straight after the create still observes `creating`, exactly as it would against the real
//! service — so what is pinned here is CONVERGENCE in bounded time, never an instant answer:
//! every wait is a poll loop over a reporting call under a generous deadline, and nothing
//! asserts on how long the host took.
//!
//! Sources: `smithy_query(query="doc", shape="DBInstance", member="DBInstanceStatus")` on the
//! rds model ("Specifies the current state of this database"),
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="StorageType")` for the
//! storage types a create may ask for,
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DBSubnetGroupName")`
//! ("A DB subnet group to associate with this DB instance"),
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DBName")` ("RDS for
//! MySQL … If this parameter isn't specified, no database is created in the DB instance"),
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DatabaseInsightsMode")`
//! ("The mode of Database Insights to enable for the DB instance"),
//! `smithy_query(query="doc", shape="DescribeDBInstancesMessage", member="Filters")` for the
//! filter names a describe may be scoped by, and
//! `smithy_query(query="operation", operation="GetResourceMetrics,ListAvailableResourceMetrics,ListAvailableResourceDimensions")`
//! on the pi model for the members each read requires.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, blocks_of, element, elements, opt_element};
use crate::rds_cluster_lifecycle_calls::{
    authorization, build_router, query, served, DEADLINE, LOOK, REGION, STATUS_AVAILABLE,
};

/// The `X-Amz-Target` prefix the Performance Insights model answers.
const PI_TARGET_PREFIX: &str = "PerformanceInsightsv20180227";

/// The TRANSIENT status a create of a DB instance is answered in.
const CREATING: &str = "creating";

/// The class and the allocation every instance below is ordered in — the shape a Performance
/// Insights client provisions its source instance with.
const CLASS: &str = "db.t3.medium";
const STORAGE_GIB: &str = "20";

/// The master user every instance below is created with, and its password: test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The documented default `PerformanceInsightsRetentionPeriod` — "7 … the default" — which an
/// instance that collects Performance Insights and names no period is retained for.
const DEFAULT_RETENTION: &str = "7";

/// The Database Insights mode an instance whose create names none runs in
/// (`DatabaseInsightsMode`: `standard | advanced`).
const DEFAULT_INSIGHTS_MODE: &str = "standard";

/// Where the subnets of a row's DB subnet group come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subnets {
    /// Every default subnet the account's own network already carries — what a client that
    /// discovers its network places its database in.
    Discovered,
    /// Subnets the caller created in a VPC of its own.
    CallerCreated,
}

/// The reporting call a client polls the provisioning instance through.
#[derive(Debug, Clone, Copy)]
enum PollBy {
    /// `DescribeDBInstances(DBInstanceIdentifier=…)` — the recorded flow.
    Identifier,
    /// `DescribeDBInstances` scoped by the `db-instance-id` filter.
    InstanceIdFilter,
    /// `DescribeDBInstances` scoped by the `dbi-resource-id` filter, i.e. by the very handle
    /// Performance Insights addresses the data source by.
    ResourceIdFilter,
    /// The region-wide `DescribeDBInstances`, which names no instance at all.
    RegionReport,
}

/// One row of the convergence table: the shape of the create, where the instance is placed,
/// and which report the wait is performed through.
struct SourceCase {
    case: &'static str,
    identifier: &'static str,
    /// The engine the instance runs, which is also the engine the ownership refusal names.
    engine: &'static str,
    /// The `StorageType` the create asks for, or `None` to leave it to the service.
    storage_type: Option<&'static str>,
    /// The `PerformanceInsightsRetentionPeriod` the create asks for, or `None` to leave it to
    /// the documented default.
    retention: Option<&'static str>,
    /// `DBName`, or `None` for a create that names no initial database.
    db_name: Option<&'static str>,
    /// `DatabaseInsightsMode`, or `None` for a create that names none.
    insights_mode: Option<&'static str>,
    /// Where the subnets of the instance's DB subnet group come from.
    subnets: Subnets,
    /// The TCP port the instance's security group permits inbound, or `None` for a group with
    /// no inbound rule at all.
    ingress_port: Option<&'static str>,
    /// The report the wait for `available` is performed through.
    poll_by: PollBy,
}

/// The rows span what the rule generalises over — the create shape, the placement and the
/// report — with every value of every axis present at least once, and no two rows alike in any
/// of them. The first row is the recorded Performance Insights source flow.
const SOURCE_CASES: &[SourceCase] = &[
    SourceCase {
        case: "the recorded flow: gp2 storage, the default retention asked for, the account's \
               own subnets, an ingress-less group, polled by identifier",
        identifier: "emu-pi-source-gp2",
        engine: "mysql",
        storage_type: Some("gp2"),
        retention: Some(DEFAULT_RETENTION),
        db_name: None,
        insights_mode: None,
        subnets: Subnets::Discovered,
        ingress_port: None,
        poll_by: PollBy::Identifier,
    },
    SourceCase {
        case: "gp3 storage, a long retention period and the advanced mode, caller-created \
               subnets behind one inbound rule, polled through the db-instance-id filter",
        identifier: "emu-pi-source-gp3",
        engine: "postgres",
        storage_type: Some("gp3"),
        // "If you set this value to advanced, you must also set the
        // PerformanceInsightsRetentionPeriod parameter to 465."
        retention: Some("465"),
        db_name: Some("piapp"),
        insights_mode: Some("advanced"),
        subnets: Subnets::CallerCreated,
        ingress_port: Some("5432"),
        poll_by: PollBy::InstanceIdFilter,
    },
    SourceCase {
        case: "gp3 storage with no retention period named and the standard mode, \
               caller-created subnets behind an ingress-less group, polled through the \
               dbi-resource-id filter",
        identifier: "emu-pi-source-default-retention",
        engine: "postgres",
        storage_type: Some("gp3"),
        retention: None,
        db_name: Some("piapp"),
        insights_mode: Some(DEFAULT_INSIGHTS_MODE),
        subnets: Subnets::CallerCreated,
        ingress_port: None,
        poll_by: PollBy::ResourceIdFilter,
    },
    SourceCase {
        case: "no storage type named so the service picks one, a month of retention, the \
               account's own subnets behind one inbound rule, polled through the region-wide \
               report",
        identifier: "emu-pi-source-default-storage",
        engine: "mariadb",
        storage_type: None,
        retention: Some("31"),
        db_name: None,
        insights_mode: None,
        subnets: Subnets::Discovered,
        ingress_port: Some("3306"),
        poll_by: PollBy::RegionReport,
    },
    SourceCase {
        case: "gp2 storage with an initial database and the standard mode, the account's own \
               subnets behind one inbound rule, polled by identifier",
        identifier: "emu-pi-source-ingress",
        engine: "mysql",
        storage_type: Some("gp2"),
        retention: Some(DEFAULT_RETENTION),
        db_name: Some("piapp"),
        insights_mode: Some(DEFAULT_INSIGHTS_MODE),
        subnets: Subnets::Discovered,
        ingress_port: Some("3306"),
        poll_by: PollBy::Identifier,
    },
    SourceCase {
        case: "neither a storage type nor a retention period named, caller-created subnets \
               behind one inbound rule, polled through the db-instance-id filter",
        identifier: "emu-pi-source-own-vpc-ingress",
        engine: "mariadb",
        storage_type: None,
        retention: None,
        db_name: None,
        insights_mode: None,
        subnets: Subnets::CallerCreated,
        ingress_port: Some("3306"),
        poll_by: PollBy::InstanceIdFilter,
    },
];

/// One Amazon EC2 call that must be served, answered with its XML body.
async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "ec2", "2016-11-15", action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EC2 {action} must be served, got {status} with {body}"
    );
    body
}

/// One Performance Insights call, answered with the HTTP status and the parsed body.
pub(crate) async fn pi(
    router: &MultiServiceRouter,
    operation: &str,
    input: Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("pi.{REGION}.amazonaws.com"))
        .header("authorization", authorization("pi"))
        .header("x-amz-target", format!("{PI_TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(Bytes::from(input.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let rendered = String::from_utf8_lossy(response.body()).to_string();
    let parsed: Value = serde_json::from_str(&rendered).unwrap_or(Value::String(rendered));
    (status, parsed)
}

/// The wire error code of an awsJson answer, without its namespace prefix.
fn error_code(body: &Value) -> String {
    let raw = body.get("__type").and_then(Value::as_str).unwrap_or_default();
    raw.rsplit(['#', ':']).next().unwrap_or(raw).to_string()
}

/// The error message of an awsJson answer.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Where a source instance is placed: the VPC its subnets lie in, the DB subnet group over
/// those subnets, and the security group the instance belongs to.
struct Placement {
    vpc_id: String,
    subnet_group: String,
    security_group: String,
}

/// The account's DEFAULT VPC as Amazon EC2 reports it: `(vpc id, CIDR block)`. Asked of the
/// owner of networks rather than assumed, because the inbound rule a row authorises is sourced
/// from that block.
async fn default_vpc(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let body = ec2(
        router,
        case,
        "DescribeVpcs",
        &[("Filter.1.Name", "isDefault"), ("Filter.1.Value.1", "true")],
    )
    .await;
    let vpc = element(&body, "vpcId");
    let cidr = element(&body, "cidrBlock");
    assert!(
        !vpc.is_empty() && !cidr.is_empty(),
        "case {case:?}: EC2 must report the account's default VPC and its CIDR, got {body}"
    );
    (vpc, cidr)
}

/// Every DEFAULT subnet of `vpc`, as Amazon EC2 reports them: the whole subnet set a client
/// that discovers its own network hands to `CreateDBSubnetGroup`.
async fn discovered_subnets(router: &MultiServiceRouter, case: &str, vpc: &str) -> Vec<String> {
    let body = ec2(
        router,
        case,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", vpc),
            ("Filter.2.Name", "default-for-az"),
            ("Filter.2.Value.1", "true"),
        ],
    )
    .await;
    let subnets = elements(&body, "subnetId");
    assert!(
        subnets.len() >= 2,
        "case {case:?}: the account's network must carry a default subnet in at least two \
         Availability Zones, got {subnets:?}"
    );
    subnets
}

/// A VPC of the caller's own with one subnet per Availability Zone of [`REGION`] this suite
/// uses: `(vpc id, CIDR block, subnet ids)`.
async fn own_network(
    router: &MultiServiceRouter,
    case: &str,
    index: usize,
) -> (String, String, Vec<String>) {
    let cidr = format!("10.{}.0.0/16", 60 + index);
    let vpc_id = element(
        &ec2(router, case, "CreateVpc", &[("CidrBlock", cidr.as_str())]).await,
        "vpcId",
    );
    let mut subnets: Vec<String> = Vec::new();
    for (position, zone) in [format!("{REGION}a"), format!("{REGION}b")]
        .iter()
        .enumerate()
    {
        let subnet_cidr = format!("10.{}.{position}.0/24", 60 + index);
        subnets.push(element(
            &ec2(
                router,
                case,
                "CreateSubnet",
                &[
                    ("VpcId", vpc_id.as_str()),
                    ("CidrBlock", subnet_cidr.as_str()),
                    ("AvailabilityZone", zone.as_str()),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    (vpc_id, cidr, subnets)
}

/// Allocate the row's placement: the network its subnets come from, a security group — with
/// the one inbound rule the row asks for, or none at all — and a DB subnet group over those
/// subnets, which are the prerequisites the recorded flow creates before the instance.
///
/// What the group permits is READ BACK from Amazon EC2, so a row that means to place its
/// instance behind a group with no inbound rule at all is asserted to have done so rather than
/// assumed to have.
async fn allocate_placement(
    router: &MultiServiceRouter,
    row: &SourceCase,
    index: usize,
) -> Placement {
    let (vpc_id, cidr, subnets) = match row.subnets {
        Subnets::Discovered => {
            let (vpc_id, cidr) = default_vpc(router, row.case).await;
            let subnets = discovered_subnets(router, row.case, &vpc_id).await;
            (vpc_id, cidr, subnets)
        }
        Subnets::CallerCreated => own_network(router, row.case, index).await,
    };
    let security_group = element(
        &ec2(
            router,
            row.case,
            "CreateSecurityGroup",
            &[
                ("GroupName", &format!("emu-pi-source-{index}")),
                ("GroupDescription", "the group the source instance belongs to"),
                ("VpcId", vpc_id.as_str()),
            ],
        )
        .await,
        "groupId",
    );
    if let Some(port) = row.ingress_port {
        ec2(
            router,
            row.case,
            "AuthorizeSecurityGroupIngress",
            &[
                ("GroupId", security_group.as_str()),
                ("IpProtocol", "tcp"),
                ("FromPort", port),
                ("ToPort", port),
                ("CidrIp", cidr.as_str()),
            ],
        )
        .await;
    }
    let described = ec2(
        router,
        row.case,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "group-id"),
            ("Filter.1.Value.1", security_group.as_str()),
        ],
    )
    .await;
    let permissions = block_of(&described, "ipPermissions").unwrap_or_default();
    match row.ingress_port {
        None => assert!(
            !permissions.contains("fromPort"),
            "case {:?}: the group must permit no inbound rule at all, got {described}",
            row.case
        ),
        Some(port) => assert!(
            permissions.contains(port),
            "case {:?}: the group must permit the inbound rule on {port}, got {described}",
            row.case
        ),
    }
    let subnet_group = format!("emu-pi-source-{index}-subnets");
    let mut members: Vec<(String, String)> = vec![
        ("DBSubnetGroupName".to_string(), subnet_group.clone()),
        (
            "DBSubnetGroupDescription".to_string(),
            "the source instance's subnets".to_string(),
        ),
    ];
    for (position, subnet) in subnets.iter().enumerate() {
        members.push((
            format!("SubnetIds.SubnetIdentifier.{}", position + 1),
            subnet.clone(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = members
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let created = served(router, row.case, "CreateDBSubnetGroup", &borrowed).await;
    let reported = elements(&created, "SubnetIdentifier");
    assert_eq!(
        reported.len(),
        subnets.len(),
        "case {:?}: the group must hold every subnet the request named, got {created}",
        row.case
    );
    Placement {
        vpc_id,
        subnet_group,
        security_group,
    }
}

/// `CreateDBInstance` for one row, answered with its XML body.
async fn create_source_instance(
    router: &MultiServiceRouter,
    row: &SourceCase,
    placement: &Placement,
) -> String {
    let mut members: Vec<(&str, &str)> = vec![
        ("DBInstanceIdentifier", row.identifier),
        ("Engine", row.engine),
        ("DBInstanceClass", CLASS),
        ("AllocatedStorage", STORAGE_GIB),
        ("MasterUsername", MASTER_USER),
        ("MasterUserPassword", MASTER_PASSWORD),
        ("BackupRetentionPeriod", "0"),
        ("MultiAZ", "false"),
        ("PubliclyAccessible", "false"),
        ("EnablePerformanceInsights", "true"),
        ("DBSubnetGroupName", placement.subnet_group.as_str()),
        (
            "VpcSecurityGroupIds.VpcSecurityGroupId.1",
            placement.security_group.as_str(),
        ),
    ];
    if let Some(storage_type) = row.storage_type {
        members.push(("StorageType", storage_type));
    }
    if let Some(retention) = row.retention {
        members.push(("PerformanceInsightsRetentionPeriod", retention));
    }
    if let Some(db_name) = row.db_name {
        members.push(("DBName", db_name));
    }
    if let Some(mode) = row.insights_mode {
        members.push(("DatabaseInsightsMode", mode));
    }
    served(router, row.case, "CreateDBInstance", &members).await
}

/// Read the instance through the row's reporting call, answered with the whole XML body.
async fn report(
    router: &MultiServiceRouter,
    case: &str,
    poll_by: PollBy,
    identifier: &str,
    resource_id: &str,
) -> String {
    match poll_by {
        PollBy::Identifier => {
            served(
                router,
                case,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier)],
            )
            .await
        }
        PollBy::InstanceIdFilter => {
            served(
                router,
                case,
                "DescribeDBInstances",
                &[
                    ("Filters.Filter.1.Name", "db-instance-id"),
                    ("Filters.Filter.1.Values.Value.1", identifier),
                ],
            )
            .await
        }
        PollBy::ResourceIdFilter => {
            served(
                router,
                case,
                "DescribeDBInstances",
                &[
                    ("Filters.Filter.1.Name", "dbi-resource-id"),
                    ("Filters.Filter.1.Values.Value.1", resource_id),
                ],
            )
            .await
        }
        PollBy::RegionReport => served(router, case, "DescribeDBInstances", &[]).await,
    }
}

/// The `DBInstance` block of a report that names `identifier`, or `None` when the report
/// carries no such instance.
pub(crate) fn instance_block(body: &str, identifier: &str) -> Option<String> {
    blocks_of(body, "DBInstance")
        .into_iter()
        .find(|block| opt_element(block, "DBInstanceIdentifier").as_deref() == Some(identifier))
        .map(str::to_string)
}

/// Poll the row's reporting call until the instance it reports is `available`, answering the
/// `DBInstance` block it then carries.
///
/// A poll loop on a REPORTING call under a generous deadline: what ends the wait is the
/// CONDITION, never a fixed sleep, and the elapsed time is asserted on nowhere.
async fn await_available_through(
    router: &MultiServiceRouter,
    row: &SourceCase,
    resource_id: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = report(router, row.case, row.poll_by, row.identifier, resource_id).await;
        let block = instance_block(&body, row.identifier);
        let reported = block
            .as_deref()
            .and_then(|block| opt_element(block, "DBInstanceStatus"))
            .unwrap_or_default();
        if reported == STATUS_AVAILABLE {
            return block.expect("the block the settled status was read from");
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the instance {:?} must reach {STATUS_AVAILABLE:?} through {:?}, last \
             reported {reported:?} in {body}",
            row.case,
            row.identifier,
            row.poll_by,
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Seconds since the Unix epoch, for the Performance Insights time window below.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after the epoch")
        .as_secs()
}

/// The Performance Insights reads a client scopes by a settled instance's `DbiResourceId`:
/// each must be served for it, and each must answer about the resource the request named.
///
/// `engine` is the engine Amazon RDS recorded for that id, which the ownership refusal of the
/// OTHER `ServiceType` names.
async fn pi_reads_the_settled_source(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
    engine: &str,
) {
    let now = unix_now();
    let (status, metrics) = pi(
        router,
        "GetResourceMetrics",
        json!({
            "ServiceType": "RDS",
            "Identifier": resource_id,
            "MetricQueries": [{"Metric": "db.load.avg"}],
            "StartTime": now - 300,
            "EndTime": now,
            "PeriodInSeconds": 60,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetResourceMetrics must be served for the settled source, got {status} \
         with {metrics}"
    );
    assert_eq!(
        metrics.get("Identifier").and_then(Value::as_str),
        Some(resource_id),
        "case {case:?}: expected GetResourceMetrics to answer about {resource_id:?}, got {metrics}"
    );
    let series: Vec<&str> = metrics
        .get("MetricList")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    entry
                        .get("Key")
                        .and_then(|key| key.get("Metric"))
                        .and_then(Value::as_str)
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        series,
        vec!["db.load.avg"],
        "case {case:?}: expected one series for the queried metric, got {metrics}"
    );

    let (status, published) = pi(
        router,
        "ListAvailableResourceMetrics",
        json!({
            "ServiceType": "RDS",
            "Identifier": resource_id,
            "MetricTypes": ["db"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAvailableResourceMetrics must be served for the settled source, got \
         {status} with {published}"
    );
    // The `db` metric type is "DB load metrics": the engine's own counters, each named
    // `db.<category>.<variable>` and described with its unit. The Active Session History load
    // series (`db.load`, `db.sampledload`) is the DIMENSIONAL metric, which
    // `ListAvailableResourceDimensions` enumerates, so it is in no counter catalog — a
    // decision, not mere presence, and the same one whatever engine the settled source runs.
    let published_metrics: Vec<Value> = published
        .get("Metrics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !published_metrics.is_empty(),
        "case {case:?}: expected the published db metrics of the settled source, got {published}"
    );
    for entry in &published_metrics {
        let metric = entry
            .get("Metric")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            metric.starts_with("db.")
                && metric != "db.load"
                && metric != "db.sampledload"
                && entry.get("Description").and_then(Value::as_str).is_some()
                && entry.get("Unit").and_then(Value::as_str).is_some(),
            "case {case:?}: expected a described db counter with a unit, and not the dimensional \
             load series, got {entry}"
        );
    }

    // The data source is readable through the dimension catalog under the ServiceType that
    // OWNS it, by the id Amazon RDS minted …
    let (status, served_answer) = pi(
        router,
        "ListAvailableResourceDimensions",
        json!({
            "ServiceType": "RDS",
            "Identifier": resource_id,
            "Metrics": ["db.load"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the owning ServiceType must be served, got {status} with {served_answer}"
    );
    let groups: Vec<String> = served_answer
        .get("MetricDimensions")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("Groups").and_then(Value::as_array))
                .flatten()
                .filter_map(|group| group.get("Group").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        groups.contains(&"db.sql".to_string()) && !groups.contains(&"db.query".to_string()),
        "case {case:?}: expected the dimension groups of a non-DocumentDB engine, got {groups:?}"
    );

    // … and refused under the other one, which names the engine the addressed resource runs
    // rather than serving that engine's vocabulary for it.
    let (status, refused) = pi(
        router,
        "ListAvailableResourceDimensions",
        json!({
            "ServiceType": "DOCDB",
            "Identifier": resource_id,
            "Metrics": ["db.load"],
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidArgumentException"),
        "case {case:?}: expected the modelled argument refusal under DOCDB, got {status} with \
         {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!("The specified ServiceType is invalid for engine {engine}."),
        "case {case:?}: expected the refusal to name the engine the instance runs, got {refused}"
    );
    assert!(
        refused.get("MetricDimensions").is_none(),
        "case {case:?}: expected no catalog in a refusal, got {refused}"
    );

    // The refusal changed nothing the owning ServiceType sees.
    let (status, after) = pi(
        router,
        "ListAvailableResourceDimensions",
        json!({
            "ServiceType": "RDS",
            "Identifier": resource_id,
            "Metrics": ["db.load"],
        }),
    )
    .await;
    assert_eq!(
        (status, &after),
        (200, &served_answer),
        "case {case:?}: expected the same catalog after the refusal, got {status} with {after}"
    );
}

#[tokio::test]
async fn a_performance_insights_source_instance_converges_to_available_with_nothing_but_reports() {
    let router = build_router();
    // The id of the first row's settled instance, which the refusal rows at the end are
    // addressed by: the sentences a client of a REAL data source meets are asserted against an
    // id this emulator minted rather than one this suite chose.
    let mut first_resource_id = String::new();

    for (index, row) in SOURCE_CASES.iter().enumerate() {
        let placement = allocate_placement(&router, row, index).await;
        let created = create_source_instance(&router, row, &placement).await;
        let answered = element(&created, "DBInstanceStatus");
        assert_eq!(
            answered, CREATING,
            "case {:?}: expected the create to be answered in {CREATING:?} — the span a \
             provisioning instance is owed is not zero — got {answered:?} in {created}",
            row.case
        );
        // The handle Performance Insights addresses the data source by, minted by the create.
        let minted_resource_id = element(&created, "DbiResourceId");
        assert!(
            minted_resource_id.starts_with("db-"),
            "case {:?}: expected a minted DbiResourceId on the create, got {created}",
            row.case
        );

        // The wait a client performs before it uses the instance, through THIS row's report:
        // a reporting call, looked at again until the status the clock owes it is there.
        let settled = await_available_through(&router, row, &minted_resource_id).await;
        // A report does not move a settled status: the next read — through the one report
        // every row shares — answers the same thing.
        let again = served(
            &router,
            row.case,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", row.identifier)],
        )
        .await;
        assert_eq!(
            element(&again, "DBInstanceStatus"),
            STATUS_AVAILABLE,
            "case {:?}: an available instance must stay available, got {again}",
            row.case
        );

        // The settled record reports the PLACEMENT the create named — the group it was put in,
        // that group's own VPC, and the security-group membership — so the network the row
        // varied is the network the instance really came up in.
        for (member, expected) in [
            ("DBSubnetGroupName", placement.subnet_group.as_str()),
            ("VpcId", placement.vpc_id.as_str()),
            ("DbiResourceId", minted_resource_id.as_str()),
            ("Engine", row.engine),
            ("AllocatedStorage", STORAGE_GIB),
        ] {
            let reported = element(&settled, member);
            assert_eq!(
                reported, expected,
                "case {:?}: expected {member} {expected:?} on the settled instance, got \
                 {reported:?} in {settled}",
                row.case
            );
        }
        let membership = block_of(&settled, "VpcSecurityGroups").unwrap_or_default();
        assert_eq!(
            (
                element(membership, "VpcSecurityGroupId"),
                element(membership, "Status")
            ),
            (placement.security_group.clone(), "active".to_string()),
            "case {:?}: expected the instance to report the membership of {:?} in place, got \
             {settled}",
            row.case,
            placement.security_group
        );
        if let Some(storage_type) = row.storage_type {
            let reported = element(&settled, "StorageType");
            assert_eq!(
                reported, storage_type,
                "case {:?}: expected the StorageType the create asked for, got {reported:?} in \
                 {settled}",
                row.case
            );
        }

        // And the monitoring the create asked for, with the documented default where it named
        // none — none of which the omitted members changed.
        for (member, expected) in [
            ("PerformanceInsightsEnabled", "true"),
            (
                "PerformanceInsightsRetentionPeriod",
                row.retention.unwrap_or(DEFAULT_RETENTION),
            ),
            (
                "DatabaseInsightsMode",
                row.insights_mode.unwrap_or(DEFAULT_INSIGHTS_MODE),
            ),
        ] {
            let reported = element(&settled, member);
            assert_eq!(
                reported, expected,
                "case {:?}: expected {member} {expected:?} on the settled instance, got \
                 {reported:?} in {settled}",
                row.case
            );
        }
        // `DBName`: the database the create asked for, and — "if this parameter isn't
        // specified, no database is created in the DB instance" — no name at all for a create
        // that named none.
        assert_eq!(
            opt_element(&settled, "DBName").as_deref(),
            row.db_name,
            "case {:?}: expected the DBName the create carried, got {settled}",
            row.case
        );

        // The settled instance is a Performance Insights data source, under the ServiceType
        // that owns it and under no other.
        pi_reads_the_settled_source(&router, row.case, &minted_resource_id, row.engine).await;
        if index == 0 {
            first_resource_id = minted_resource_id;
        }
    }

    refusal_sentences_of(&router, &first_resource_id).await;
}

/// RULE: the sentences this service refuses a request about a data source with are its own,
/// and fixed where it takes nothing from the request — asserted here against the
/// `DbiResourceId` Amazon RDS minted above, so they are the refusals a client of a real data
/// source meets.
async fn refusal_sentences_of(router: &MultiServiceRouter, resource_id: &str) {
    assert!(
        resource_id.starts_with("db-"),
        "the refusal rows need the minted DbiResourceId of a settled instance, got \
         {resource_id:?}"
    );

    // The metric-type vocabulary `ListAvailableResourceMetrics` publishes, as that member's
    // own documentation lists it: "os (OS counter metrics)", "db (DB load metrics)",
    // "db.sql.stats (per-SQL metrics)", "db.sql_tokenized.stats (per-SQL digest metrics)".
    let published_types = "os, db, db.sql.stats, db.sql_tokenized.stats";
    // The whole sentence `ListAvailableResourceDimensions` refuses an unsupported metric
    // with: fixed text, with no part taken from the request.
    let only_db_load = concat!(
        "The specified isn't supported. ",
        "ListAvailableResourceDimensions supports only the db.load metric. ",
        "Set Metrics to [\"db.load\"], and try again.",
    );
    // And the whole sentence a `NextToken` this service never issued is refused with. Every
    // sentence here is written out rather than read off the handler, so a reworded refusal
    // fails this suite.
    let invalid_token = "Specify a valid token.";

    // Each row: what the request gets wrong, the operation, the input, and the whole sentence
    // the service refuses it with. The rows span the three refusals a client of a settled
    // data source meets — an unknown metric TYPE (alone and beside a published one), a metric
    // this operation does not retrieve dimensions for (alone and beside the one it does), and
    // a pagination token this service never issued (two forms).
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an unknown metric type",
            "ListAvailableResourceMetrics",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "MetricTypes": ["osx"],
            }),
            format!("osx type is unknown. Valid values are: {published_types}"),
        ),
        (
            "an unknown metric type beside a published one",
            "ListAvailableResourceMetrics",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "MetricTypes": ["db", "osx"],
            }),
            format!("osx type is unknown. Valid values are: {published_types}"),
        ),
        (
            "another unknown metric type",
            "ListAvailableResourceMetrics",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "MetricTypes": ["db.load"],
            }),
            format!("db.load type is unknown. Valid values are: {published_types}"),
        ),
        (
            "a metric this operation retrieves no dimensions for",
            "ListAvailableResourceDimensions",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "Metrics": ["db.load.avg"],
            }),
            only_db_load.to_string(),
        ),
        (
            "the supported metric beside an unsupported one",
            "ListAvailableResourceDimensions",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "Metrics": ["db.load", "os.cpuUtilization.user.avg"],
            }),
            only_db_load.to_string(),
        ),
        (
            "the raw per-session load type",
            "ListAvailableResourceDimensions",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "Metrics": ["db.sampledload"],
            }),
            only_db_load.to_string(),
        ),
        (
            "a pagination token this service never issued",
            "ListPerformanceAnalysisReports",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "NextToken": "c2ltMnJlYWwtbmV2ZXItaXNzdWVkLXRva2Vu",
            }),
            invalid_token.to_string(),
        ),
        (
            "another token form this service never issued",
            "ListPerformanceAnalysisReports",
            json!({
                "ServiceType": "RDS",
                "Identifier": resource_id,
                "NextToken": "AAAA_1234==",
            }),
            invalid_token.to_string(),
        ),
    ];

    for (label, operation, input, expected) in rows {
        let (status, answer) = pi(router, operation, input).await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "InvalidArgumentException"),
            "case {label}: expected the modelled argument refusal from {operation}, got {status} \
             with {answer}"
        );
        assert_eq!(
            error_message(&answer),
            expected,
            "case {label}: expected the service's own sentence from {operation}, got {answer}"
        );
    }
}
