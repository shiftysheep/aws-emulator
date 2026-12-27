// SPDX-License-Identifier: CC0-1.0

//! The REGION a flow log publishes in, read back out of the destination bucket.
//!
//! RULE: a flow log, the resource it monitors and the destination it publishes to are all in
//! ONE Region — the Region of the `CreateFlowLogs` that minted it — so every log file object it
//! delivers is written through that Region's object store, keyed under that Region's segment of
//! the delivered layout (`[<subfolder>/]AWSLogs/<account-id>/vpcflowlogs/<region>/…`, Amazon VPC
//! User Guide, "Flow log files"), named after it (`<account-id>_vpcflowlogs_<region>_<flow log
//! id>_…`) and carrying it in the `${region}` field of every record ("The Region that contains
//! the network interface for which traffic is recorded", same guide). That holds for every flow
//! log of the account at once: one account's flow logs are published on one clock, so a flow log
//! created in one Region is published in its own whatever Region any other call came from.
//!
//! The rows differ along the Region itself — the fact the rule generalises over — and over the
//! destination layout each flow log asks for (the bucket alone and a subfolder, plain and
//! Hive-compatible prefixes), so no row's Region is the one in force for the others.
//!
//! Nothing waits a fixed time for what the clock owes: the delivered objects are looked for
//! AGAIN until they are there, under a deadline far past this service's own spans. The windows
//! close whether or not an interface carried traffic — a window with no traffic in it still has
//! a record (`NODATA`) — so these rows need no machine at all; the records of real traffic are
//! the subject of the sibling suite `flow_log_s3_log_file_delivery`.

use std::io::Read as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use ec2::state::TRANSITION_DELAY;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{Param, param};

/// The key segment the delivery writes every log file under, and the service segment of that
/// layout (Amazon VPC User Guide, "Flow log files").
const DELIVERED_SEGMENT: &str = "AWSLogs";
const SERVICE_SEGMENT: &str = "vpcflowlogs";

/// What a delivered log file's name ends with.
const OBJECT_SUFFIX: &str = ".log.gz";

/// The `log-status` a window with no traffic in it is published as (same guide).
const STATUS_NODATA: &str = "NODATA";

/// How long this suite waits for what the clock owes, and how often it looks again. Generous on
/// purpose — many times the aggregation window a record is published on, so a loaded host cannot
/// decide the outcome; the deadline is only here so a failure is a failure rather than a hang,
/// and a passing run leaves it as soon as the objects are there.
fn deadline() -> Duration {
    Duration::from_secs(60)
}

/// How long one look waits before the next.
fn look_again() -> Duration {
    TRANSITION_DELAY / 2
}

/// EC2 and Amazon S3 over ONE shared engine, exactly as the assembled router mounts them.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about these services' behaviour.
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// One successful EC2 call in `region`, as its body.
async fn ok_body(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action} in {region}, got {status} with body {body}"
    );
    body
}

/// One Amazon S3 request in `region` over the same router, path style — answering the status and
/// the raw bytes, because a delivered log file is a gzip stream rather than text.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, Vec<u8>) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{region}/s3/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=00"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{region}.amazonaws.com"))
        .header("authorization", authorization)
        .body(Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body().to_vec())
}

/// A destination bucket of `region`, created through Amazon S3's own wire.
async fn given_bucket(router: &MultiServiceRouter, region: &str, bucket: &str) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}"),
        configuration.as_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "CreateBucket({bucket}) in {region} must succeed, got {status} with {}",
        String::from_utf8_lossy(&body)
    );
}

/// The keys `bucket` holds right now, read through `ListObjectsV2`.
async fn listed_keys(router: &MultiServiceRouter, region: &str, bucket: &str) -> Vec<String> {
    let (status, body) = s3(
        router,
        region,
        "GET",
        &format!("/{bucket}?list-type=2"),
        b"",
    )
    .await;
    let listing = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "ListObjectsV2({bucket}) must answer 200, got {status} with {listing}"
    );
    let mut keys: Vec<String> = Vec::new();
    let mut rest = listing.as_str();
    while let Some((_, opened)) = rest.split_once("<Key>") {
        let Some((key, tail)) = opened.split_once("</Key>") else {
            break;
        };
        keys.push(key.to_string());
        rest = tail;
    }
    keys
}

/// The RECORD lines of the log file object `key` holds: the object fetched through `GetObject`
/// and decompressed, which is what a reader of a bucket of flow logs does with one — without the
/// HEADER line it opens with, which names the columns of the records under it rather than being
/// one of them (`flow_log_s3_log_file_delivery` asserts that header).
async fn object_lines(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    key: &str,
) -> Vec<String> {
    let (status, body) = s3(router, region, "GET", &format!("/{bucket}/{key}"), b"").await;
    assert_eq!(
        status,
        200,
        "case {case:?}: GetObject({key}) must answer 200, got {status} with {}",
        String::from_utf8_lossy(&body)
    );
    let mut decoded = String::new();
    ::flate2::read::GzDecoder::new(body.as_slice())
        .read_to_string(&mut decoded)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the object {key} must be a gzip stream: {error}")
        });
    decoded.lines().skip(1).map(str::to_string).collect()
}

/// One row: a Region of the account, with the network and the destination its flow log lives in.
struct Row {
    case: &'static str,
    /// The Region every call of this row is signed for.
    region: &'static str,
    /// The Availability Zone of that Region its subnet sits in.
    zone: &'static str,
    /// The network its interface sits in.
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    /// The destination bucket, and the subfolder of the destination ARN (empty for the bucket
    /// alone).
    bucket: &'static str,
    subfolder: &'static str,
    /// "Indicates whether to use Hive-compatible prefixes for flow logs stored in Amazon S3"
    /// (`DestinationOptionsRequest$HiveCompatiblePartitions`).
    hive_compatible_partitions: bool,
}

/// The rows the rule is asserted over: two Regions of the partition, each with a destination
/// layout of its own.
const ROWS: &[Row] = &[
    Row {
        case: "a flow log of one Region, delivering to the bucket itself",
        region: "us-west-2",
        zone: "us-west-2a",
        vpc_cidr: "10.93.0.0/16",
        subnet_cidr: "10.93.1.0/24",
        bucket: "flow-logs-us-west-2",
        subfolder: "",
        hive_compatible_partitions: false,
    },
    Row {
        case: "a flow log of another Region, under a subfolder with Hive-compatible prefixes",
        region: "eu-west-1",
        zone: "eu-west-1a",
        vpc_cidr: "10.94.0.0/16",
        subnet_cidr: "10.94.1.0/24",
        bucket: "flow-logs-eu-west-1",
        subfolder: "vpc",
        hive_compatible_partitions: true,
    },
];

/// The `LogFormat` every row's flow log carries: the Region the records report, the interface
/// they are about and the status of the window — the fields this rule is read out of.
const LOG_FORMAT: &str = "${region} ${interface-id} ${log-status}";

/// The prefix one row's objects land under, built from the layout the guide documents rather
/// than from the implementation.
fn expected_prefix(row: &Row, account: &str) -> String {
    let subfolder = if row.subfolder.is_empty() {
        String::new()
    } else {
        format!("{subfolder}/", subfolder = row.subfolder)
    };
    if row.hive_compatible_partitions {
        format!(
            "{subfolder}{DELIVERED_SEGMENT}/aws-account-id={account}/\
             aws-service={SERVICE_SEGMENT}/aws-region={region}/year=",
            region = row.region
        )
    } else {
        format!(
            "{subfolder}{DELIVERED_SEGMENT}/{account}/{SERVICE_SEGMENT}/{region}/",
            region = row.region
        )
    }
}

/// The objects of the flow log `flow_log_id`, looked for AGAIN until its bucket holds at least
/// one: the keys, as the bucket reports them.
async fn await_objects(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    flow_log_id: &str,
) -> Vec<String> {
    let give_up = Instant::now() + deadline();
    loop {
        let keys: Vec<String> = listed_keys(router, region, bucket)
            .await
            .into_iter()
            .filter(|key| key.contains(flow_log_id))
            .collect();
        if !keys.is_empty() {
            return keys;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the flow log {flow_log_id} delivered no object to {bucket}"
        );
        tokio::time::sleep(look_again()).await;
    }
}

/// One row's network and the interface its flow log monitors, as the ids the account holds.
async fn given_interface(row: &Row, router: &MultiServiceRouter) -> String {
    let body = ok_body(
        row.case,
        router,
        row.region,
        "CreateVpc",
        &[param("CidrBlock", row.vpc_cidr)],
    )
    .await;
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc answered none: {body}", case = row.case));
    let body = ok_body(
        row.case,
        router,
        row.region,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", row.subnet_cidr),
            param("AvailabilityZone", row.zone),
        ],
    )
    .await;
    let subnet_id = element(&body, "subnetId").unwrap_or_else(|| {
        panic!("case {case:?}: CreateSubnet answered none: {body}", case = row.case)
    });
    let body = ok_body(
        row.case,
        router,
        row.region,
        "CreateNetworkInterface",
        &[param("SubnetId", &subnet_id)],
    )
    .await;
    element(&body, "networkInterfaceId").unwrap_or_else(|| {
        panic!(
            "case {case:?}: CreateNetworkInterface answered none: {body}",
            case = row.case
        )
    })
}

/// RULE: every flow log of the account publishes in ITS OWN Region — the objects of a flow log
/// created in one Region land in that Region's bucket under that Region's key layout and carry
/// it in their records, whichever Region any other flow log of the same account was created in.
#[tokio::test]
async fn a_flow_log_publishes_in_the_region_it_was_created_in() {
    let (router, _engine) = emulator();
    let account = ::engine::emulator_account_id().to_string();
    for row in ROWS {
        given_bucket(&router, row.region, row.bucket).await;
    }

    // Every flow log is minted BEFORE any of them is read, so the one delivery clock of this
    // account is running with every Region's flow log in hand: a clock that published with the
    // Region of whichever call started it would write the rows after the first into the first
    // one's layout.
    let mut minted: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let interface_id = given_interface(row, &router).await;
        let destination = if row.subfolder.is_empty() {
            format!("arn:aws:s3:::{bucket}", bucket = row.bucket)
        } else {
            format!(
                "arn:aws:s3:::{bucket}/{subfolder}/",
                bucket = row.bucket,
                subfolder = row.subfolder
            )
        };
        let body = ok_body(
            row.case,
            &router,
            row.region,
            "CreateFlowLogs",
            &[
                param("ResourceType", "NetworkInterface"),
                param("ResourceId.1", &interface_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", &destination),
                param("LogFormat", LOG_FORMAT),
                // "Valid Values: 60 | 600" (`FlowLog$MaxAggregationInterval`), at the shorter of
                // the two, which is what a client watching its own flow logs asks for.
                param("MaxAggregationInterval", "60"),
                param("DestinationOptions.FileFormat", "plain-text"),
                param(
                    "DestinationOptions.HiveCompatiblePartitions",
                    if row.hive_compatible_partitions { "true" } else { "false" },
                ),
                param("DestinationOptions.PerHourPartition", "false"),
            ],
        )
        .await;
        let flow_log_id = element(&body, "item").unwrap_or_else(|| {
            panic!(
                "case {case:?}: CreateFlowLogs must mint a flow log: {body}",
                case = row.case
            )
        });
        minted.push((row, flow_log_id));
    }

    for (row, flow_log_id) in &minted {
        let case = row.case;
        let keys = await_objects(case, &router, row.region, row.bucket, flow_log_id).await;
        let prefix = expected_prefix(row, &account);
        for key in &keys {
            assert!(
                key.starts_with(&prefix),
                "case {case:?}: expected the object {key:?} under {prefix:?}"
            );
            let name = key.rsplit('/').next().unwrap_or_default();
            let expected_name = format!(
                "{account}_{SERVICE_SEGMENT}_{region}_{flow_log_id}_",
                region = row.region
            );
            assert!(
                name.starts_with(&expected_name) && name.ends_with(OBJECT_SUFFIX),
                "case {case:?}: expected a file named {expected_name:?}…{OBJECT_SUFFIX}, got \
                 {name:?}"
            );
        }
        // ... and the records themselves name that Region, at the position the format gives the
        // field: "The Region that contains the network interface for which traffic is recorded".
        let mut lines: Vec<String> = Vec::new();
        for key in &keys {
            lines.extend(object_lines(case, &router, row.region, row.bucket, key).await);
        }
        assert!(
            !lines.is_empty(),
            "case {case:?}: expected the records of the delivered objects {keys:?}, got none"
        );
        for line in &lines {
            let values: Vec<&str> = line.split(' ').collect();
            assert_eq!(
                values.first(),
                Some(&row.region),
                "case {case:?}: expected the record of {LOG_FORMAT:?} to name {region:?}, got \
                 {line:?}",
                region = row.region
            );
            assert_eq!(
                values.get(2),
                Some(&STATUS_NODATA),
                "case {case:?}: expected a window with no traffic in it to report \
                 {STATUS_NODATA}, got {line:?}"
            );
        }
    }
}
