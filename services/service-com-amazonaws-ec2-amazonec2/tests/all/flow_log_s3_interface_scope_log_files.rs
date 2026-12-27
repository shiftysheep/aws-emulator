// SPDX-License-Identifier: CC0-1.0

//! WHICH interface a flow log scoped to ONE elastic network interface reports the traffic of,
//! and at WHICH POSITION each field of its records sits, read back out of its destination bucket.
//!
//! RULE: "The ID of the network interface" (the `interface-id` field of a flow log record,
//! Amazon VPC User Guide, "Flow log records") is the interface the recorded traffic CROSSED, so a
//! flow log of one interface ("Creates one or more flow logs to capture information about IP
//! traffic for a specific network interface", `CreateFlowLogs`) reports the connections opened to
//! an address that interface answers at, each with the action the security groups there took, and
//! writes every field at the position its own `LogFormat` names it.
//!
//! The rows differ along the ORDER the format names the fields in (the same field set with two of
//! them exchanged) and along the destination layout (a subfolder with plain prefixes, and one with
//! Hive-compatible prefixes partitioned per hour), because those are what the rule generalises
//! over: a delivery writing a fixed layout would put a value of the wrong kind in both exchanged
//! slots. No row is the specification. Each row builds its own VPC in the SAME address space as
//! the others, because that is what an account does: a private address names a machine of the
//! network that holds it, so each row's traffic is its own row's.
//!
//! The traffic is this emulator's own: the client machine's OWN program opens a connection to an
//! admitted port of the server's interface and to one its security group does not admit, which is
//! what gives the window both an admitted and a denied flow. Nothing waits a fixed time for what
//! the clock owes: the guests' boots and the delivered objects are each looked for AGAIN until
//! they are there, under a deadline far past this service's own spans.

use std::io::Read as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{Param, param};

/// The Region every call of this suite is signed for, and the Region the destination bucket is
/// created in.
const REGION: &str = "us-west-2";

/// The destination bucket of every flow log here.
const BUCKET: &str = "vpc-flow-log-interface-files";

/// The port the server's own security group admits from the client's group, and one it does not.
const ADMITTED_PORT: u16 = 443;
const DENIED_PORT: u16 = 8080;

/// The `action` of a flow the groups admitted, and of one they did not (Amazon VPC User Guide,
/// "Flow log records" — the `action` field).
const ACCEPT: &str = "ACCEPT";
const REJECT: &str = "REJECT";

/// How long this suite waits for what the clock owes, and how often it looks again. Generous on
/// purpose — many times the aggregation window a record is published on, so a loaded host cannot
/// decide the outcome; the deadline is only here so a failure is a failure rather than a hang,
/// and a passing run leaves it as soon as the records are there.
fn deadline() -> Duration {
    Duration::from_secs(60)
}

/// How long one look waits before the next.
fn look_again() -> Duration {
    TRANSITION_DELAY / 2
}

/// EC2 and Amazon S3 over ONE shared engine, exactly as the assembled router mounts them.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about these services' behaviour.
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// One successful EC2 call, as its body.
async fn ok_body(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One Amazon S3 request over the same router, path style — answering the status and the raw
/// bytes, because a delivered log file is a gzip stream rather than text.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=00"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization)
        .body(Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body().to_vec())
}

/// The destination bucket, created through Amazon S3's own wire.
async fn given_bucket(router: &MultiServiceRouter) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = s3(router, "PUT", &format!("/{BUCKET}"), configuration.as_bytes()).await;
    assert_eq!(
        status,
        200,
        "CreateBucket({BUCKET}) must succeed, got {status} with {}",
        String::from_utf8_lossy(&body)
    );
}

/// The keys the destination bucket holds under `prefix`, read through `ListObjectsV2`.
async fn listed_keys(router: &MultiServiceRouter, prefix: &str) -> Vec<String> {
    let (status, body) = s3(
        router,
        "GET",
        &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
        b"",
    )
    .await;
    let listing = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "ListObjectsV2({BUCKET}) must answer 200, got {status} with {listing}"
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
async fn object_lines(case: &str, router: &MultiServiceRouter, key: &str) -> Vec<String> {
    let (status, body) = s3(router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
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

/// Look at the instance through the API until its guest has BOOTED, so its own program has run
/// in a machine that is really up.
async fn await_boot(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    instance_id: &str,
) {
    let give_up = Instant::now() + deadline();
    loop {
        ok_body(
            case,
            router,
            "DescribeInstances",
            &[param("InstanceId.1", instance_id)],
        )
        .await;
        let booted = engine
            .state::<Ec2State>()
            .lock()
            .instances
            .get(instance_id)
            .is_some_and(|instance| !instance.boots.is_empty());
        if booted {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(look_again()).await;
    }
}

/// The network ONE row's machines sit in: the VPC and subnet of its own address space, and the
/// client's and server's own security groups, the server's admitting ONE port from the client's.
async fn given_network(row: &Row, router: &MultiServiceRouter) -> (String, String, String) {
    let case = row.case;
    let body = ok_body(case, router, "CreateVpc", &[param("CidrBlock", row.vpc_cidr)]).await;
    let vpc_id = element(&body, "vpcId").expect("CreateVpc answers a vpc");
    let body = ok_body(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", row.subnet_cidr),
            param("AvailabilityZone", "us-west-2a"),
        ],
    )
    .await;
    let subnet_id = element(&body, "subnetId").expect("CreateSubnet answers a subnet");
    let mut groups: Vec<String> = Vec::new();
    for name in ["flow-log-eni-client", "flow-log-eni-server"] {
        let name = format!("{name}-{subfolder}", subfolder = row.subfolder);
        let body = ok_body(
            case,
            router,
            "CreateSecurityGroup",
            &[
                param("VpcId", &vpc_id),
                param("GroupName", &name),
                param("GroupDescription", "a group of the interface-scope suite"),
            ],
        )
        .await;
        groups.push(element(&body, "groupId").expect("CreateSecurityGroup answers a group"));
    }
    let (client_group, server_group) = (groups[0].clone(), groups[1].clone());
    // The source of the rule is the CLIENT's own group, which is how one tier admits another.
    ok_body(
        case,
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            param("GroupId", &server_group),
            param("IpPermissions.1.IpProtocol", "tcp"),
            param("IpPermissions.1.FromPort", &ADMITTED_PORT.to_string()),
            param("IpPermissions.1.ToPort", &ADMITTED_PORT.to_string()),
            param("IpPermissions.1.Groups.1.GroupId", &client_group),
        ],
    )
    .await;
    (subnet_id, client_group, server_group)
}

/// One interface of the account, created in `subnet_id` under `group_id` — answered as its id
/// and the private address it holds.
async fn given_interface(
    case: &str,
    router: &MultiServiceRouter,
    subnet_id: &str,
    group_id: &str,
) -> (String, String) {
    let body = ok_body(
        case,
        router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", subnet_id),
            param("SecurityGroupId.1", group_id),
        ],
    )
    .await;
    let interface_id =
        element(&body, "networkInterfaceId").expect("the create answers an interface");
    let address = element(&body, "privateIpAddress").expect("the interface holds an address");
    (interface_id, address)
}

/// One row: the destination layout and the record format this flow log publishes with — each
/// scoped to ONE interface of the account, which its machine was launched on.
struct Row {
    case: &'static str,
    /// The network this row's machines sit in. The rows deliberately share one address space:
    /// "the IPv4 CIDR block" of a VPC (`CreateVpcRequest$CidrBlock`) is the account's to choose,
    /// so two VPCs of one account may hold the same private addresses and a program must still
    /// reach the machine of its OWN network.
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    /// The subfolder of the destination ARN.
    subfolder: &'static str,
    /// "Indicates whether to use Hive-compatible prefixes for flow logs stored in Amazon S3"
    /// (`DestinationOptionsRequest$HiveCompatiblePartitions`), and per-hour partitioning.
    hive_compatible_partitions: bool,
    /// "The fields to include in the flow log record" (`CreateFlowLogsRequest$LogFormat`), whose
    /// field ORDER each row writes differently.
    log_format: &'static str,
}

/// The rows the rule is asserted over: the same field SET in two different orders, under two
/// different destination layouts.
const ROWS: &[Row] = &[
    Row {
        case: "a flow log naming its fields in one order",
        vpc_cidr: "10.82.0.0/16",
        subnet_cidr: "10.82.1.0/24",
        subfolder: "fmt-a",
        hive_compatible_partitions: false,
        log_format: "${interface-id} ${srcaddr} ${dstaddr} ${srcport} ${dstport} ${protocol} \
                     ${action} ${packets} ${bytes} ${start} ${end} ${log-status}",
    },
    Row {
        case: "a flow log naming the same fields with two of them exchanged",
        vpc_cidr: "10.82.0.0/16",
        subnet_cidr: "10.82.1.0/24",
        subfolder: "fmt-b",
        hive_compatible_partitions: true,
        log_format: "${interface-id} ${dstport} ${dstaddr} ${srcport} ${srcaddr} ${protocol} \
                     ${action} ${packets} ${bytes} ${start} ${end} ${log-status}",
    },
];

/// The fields `log_format` names, in the order it names them.
fn format_fields(log_format: &str) -> Vec<&str> {
    let mut fields: Vec<&str> = Vec::new();
    let mut rest = log_format;
    while let Some((_, opened)) = rest.split_once("${") {
        let Some((field, tail)) = opened.split_once('}') else {
            break;
        };
        fields.push(field);
        rest = tail;
    }
    fields
}

/// RULE, over every row: the records of a flow log scoped to ONE interface report the traffic
/// that crossed THAT interface — the connection the client's program opened to an address that
/// interface answers at — with the action the groups there took, at the position the flow log's
/// own format names each field.
#[tokio::test]
async fn an_interface_scoped_flow_log_reports_the_traffic_of_that_interface() {
    let (router, engine, image_id) = emulator();
    given_bucket(&router).await;
    for row in ROWS {
        let case = row.case;
        let (subnet_id, client_group, server_group) = given_network(row, &router).await;
        // The interface this row's flow log is scoped to, created before the machine and
        // attached by the launch itself at the primary device index.
        let (flow_logged_interface, server_address) =
            given_interface(case, &router, &subnet_id, &server_group).await;
        let body = ok_body(
            case,
            &router,
            "RunInstances",
            &[
                param("ImageId", &image_id),
                param("InstanceType", "t3.micro"),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("NetworkInterface.1.DeviceIndex", "0"),
                param("NetworkInterface.1.NetworkInterfaceId", &flow_logged_interface),
            ],
        )
        .await;
        let server_id = element(&body, "instanceId").expect("the launch answers an instance");
        await_boot(case, &router, &engine, &server_id).await;

        // The flow log is created BEFORE the traffic: a flow log captures from the moment it
        // exists, which is what a client reading its own records relies on.
        let destination = format!(
            "arn:aws:s3:::{BUCKET}/{subfolder}",
            subfolder = row.subfolder
        );
        let partitions = if row.hive_compatible_partitions {
            "true"
        } else {
            "false"
        };
        let body = ok_body(
            case,
            &router,
            "CreateFlowLogs",
            &[
                param("ResourceType", "NetworkInterface"),
                param("ResourceId.1", &flow_logged_interface),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", &destination),
                param("LogFormat", row.log_format),
                // "Valid Values: 60 | 600" (`FlowLog$MaxAggregationInterval`).
                param("MaxAggregationInterval", "60"),
                param("DestinationOptions.FileFormat", "plain-text"),
                param("DestinationOptions.HiveCompatiblePartitions", partitions),
                param("DestinationOptions.PerHourPartition", partitions),
            ],
        )
        .await;
        let flow_log_id = element(&body, "item")
            .unwrap_or_else(|| panic!("case {case:?}: CreateFlowLogs must mint a flow log: {body}"));

        // The traffic: the CLIENT machine's own program opens a connection to the admitted port
        // of the flow-logged interface's address and to one the server's group does not admit.
        let program = format!(
            "#!/bin/bash\nnc -z {server_address} {ADMITTED_PORT}\nnc -z {server_address} \
             {DENIED_PORT}\n"
        );
        let body = ok_body(
            case,
            &router,
            "RunInstances",
            &[
                param("ImageId", &image_id),
                param("InstanceType", "t3.micro"),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", &subnet_id),
                param("SecurityGroupId.1", &client_group),
                param(
                    "UserData",
                    &::base64::Engine::encode(
                        &::base64::engine::general_purpose::STANDARD,
                        program.as_bytes(),
                    ),
                ),
            ],
        )
        .await;
        let client_id = element(&body, "instanceId").expect("the launch answers an instance");
        await_boot(case, &router, &engine, &client_id).await;

        // The records of that interface, looked for again until the window carrying both flows
        // has been published.
        let give_up = Instant::now() + deadline();
        let lines = loop {
            let mut lines: Vec<String> = Vec::new();
            for key in listed_keys(&router, row.subfolder).await {
                lines.extend(object_lines(case, &router, &key).await);
            }
            let carried = [ACCEPT, REJECT].iter().all(|action| {
                lines
                    .iter()
                    .any(|line| line.split(' ').any(|field| field == *action))
            });
            if carried {
                break lines;
            }
            assert!(
                Instant::now() < give_up,
                "case {case:?}: expected the flow log {flow_log_id} of {flow_logged_interface} \
                 to deliver an {ACCEPT} and a {REJECT} record under {subfolder:?}, got {lines:?}",
                subfolder = row.subfolder
            );
            tokio::time::sleep(look_again()).await;
        };

        // Every record is about the interface the flow log is scoped to ...
        let fields = format_fields(row.log_format);
        for line in &lines {
            let values: Vec<&str> = line.split(' ').collect();
            assert_eq!(
                values.len(),
                fields.len(),
                "case {case:?}: expected the {} fields of {format:?}, got {line:?}",
                fields.len(),
                format = row.log_format
            );
            assert_eq!(
                values.first(),
                Some(&flow_logged_interface.as_str()),
                "case {case:?}: expected every record to name {flow_logged_interface}, got \
                 {line:?}"
            );
        }
        // ... and the flows it reports are the two the client opened, each field read at the
        // position THIS row's format names it: the destination port of the denied flow is the
        // port the server's group does not admit, and the destination address is the address of
        // the interface the packets arrived at.
        let at = |field: &str| {
            fields
                .iter()
                .position(|named| *named == field)
                .unwrap_or_else(|| panic!("case {case:?}: the row's format names {field}"))
        };
        let (action_at, port_at, address_at) = (at("action"), at("dstport"), at("dstaddr"));
        let denied: Vec<&String> = lines
            .iter()
            .filter(|line| line.split(' ').nth(action_at) == Some(REJECT))
            .collect();
        assert!(
            denied.iter().any(|line| {
                let values: Vec<&str> = line.split(' ').collect();
                values.get(port_at) == Some(&DENIED_PORT.to_string().as_str())
                    && values.get(address_at) == Some(&server_address.as_str())
            }),
            "case {case:?}: expected the denied flow to {server_address}:{DENIED_PORT} at the \
             positions of {format:?}, got {denied:?}",
            format = row.log_format
        );
        let admitted: Vec<&String> = lines
            .iter()
            .filter(|line| line.split(' ').nth(action_at) == Some(ACCEPT))
            .collect();
        assert!(
            admitted.iter().any(|line| {
                let values: Vec<&str> = line.split(' ').collect();
                values.get(port_at) == Some(&ADMITTED_PORT.to_string().as_str())
                    && values.get(address_at) == Some(&server_address.as_str())
            }),
            "case {case:?}: expected the admitted flow to {server_address}:{ADMITTED_PORT} at \
             the positions of {format:?}, got {admitted:?}",
            format = row.log_format
        );
    }
}
