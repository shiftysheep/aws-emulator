// SPDX-License-Identifier: CC0-1.0

//! A PRIVATE instance's JOB writing objects, and the object event each of those writes
//! publishes to the Amazon SQS queue its bucket's notification configuration names — on the
//! whole assembled emulator a client talks to.
//!
//! RULE under test: a program a client ships to a managed node with Run Command RUNS in that
//! instance's guest whatever network the node stands in — a private subnet whose only way out
//! is the VPC endpoints of its own VPC — so each object the program writes is an object Amazon
//! S3 then holds; and every such mutation publishes exactly one record to each destination the
//! bucket's notification configuration names for it, carrying the eTag and the size the stored
//! object has and a `sequencer` that is strictly greater for a later mutation of the same key,
//! while a destination whose key filter the key does not pass is published nothing.
//!
//! This suite drives the ASSEMBLED router — every service mounted on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour is derived across five of those
//! services: a client builds the network, the endpoints and the instance through Amazon EC2, the
//! role the instance runs as through IAM, the bucket and its notification configuration through
//! Amazon S3, the queues through Amazon SQS, and ships the job through Systems Manager's Run
//! Command. Nothing reaches into a state struct: every fact is written and read through the
//! service that owns it, and the writes under test happen inside the guest, as the shipped
//! program's own calls. Assembling the whole router costs stack (see `boot_serve.rs`), so it is
//! built — and the requests driven — on a sized thread.
//!
//! Nothing here waits a fixed time: every span this suite crosses — Amazon EC2's move to
//! `running`, each endpoint's move to `available`, the node's registration, the invocation's
//! move off `Pending` and the arrival of a notification — is a stored due instant, so the suite
//! LOOKS AGAIN until the condition holds or [`DEADLINE`] passes, and no assertion is made about
//! elapsed time.
//!
//! What the cases span is what the rule generalises over: the program that makes the write (the
//! guest's inline `python3` program through its AWS SDK, and the guest's `aws s3api` command
//! line), the mutation class (a create, an overwrite of a key that already held an object, a
//! delete), the SIZE of what is written (a different length per derived object, and a shorter
//! body on the overwrite), and the key's own prefix, which is what decides WHICH of the two
//! configured destinations each mutation reaches — one destination's prefix, the other's, and a
//! prefix neither of them covers.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_agent_publishes_its_configured_guest_series::{
    ec2_ok, image_id, marker, ran_in_guest, when_managed, written, BOOT_STACK_SIZE, SUCCESS_STATUS,
};
use crate::query_wire::{blocks_of, element, elements};
use crate::s3_notification_routes_each_event_type_to_its_own_queue::{
    given_queue, s3_ok, sqs, TEST_EVENT,
};
use crate::sfn_task_target_authorization::iam;

/// The Region every request below is signed for, which is the Region the helpers this suite
/// shares with its neighbours address.
const REGION: &str = "us-east-1";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The bucket the job reads its source object from and writes its derived objects into.
const BUCKET: &str = "private-node-job-objects";

/// The object the client stores for the job to read, under the prefix the second destination
/// is scoped to.
const SOURCE_KEY: &str = "in/source";

/// The prefix the job's own objects are written under, and the one the first destination is
/// scoped to.
const DERIVED_PREFIX: &str = "out/";

/// The prefix the second destination is scoped to, which no object the job writes carries.
const INCOMING_PREFIX: &str = "in/";

/// A prefix NEITHER destination of the configuration is scoped to, which is where the guest's
/// last write goes: an object Amazon S3 holds that no destination is published a record of.
const UNWATCHED_KEY: &str = "other/ignored.bin";

/// How many derived objects the job writes — one work item each, which is the shape of a job a
/// client ships to an in-VPC machine.
const DERIVED_OBJECTS: usize = 20;

/// How many bytes of the source the first derived object carries; the one after it carries
/// twice as many, and so on, so no two of them are the same size.
const CHUNK_BYTES: usize = 2_048;

/// How many lines the source object the job reads holds, which puts it at about a mebibyte —
/// the order of magnitude a job that reduces an object reads, rather than a few bytes a bound
/// could not be reached with.
const SOURCE_LINES: usize = 20_972;

/// The instance profile the node runs as, and the role it carries.
const PROFILE: &str = "private-node-job-profile";
const ROLE: &str = "private-node-job-role";

/// The queue the derived prefix is delivered to, and the one the incoming prefix is.
const DERIVED_QUEUE: &str = "private-node-job-derived-events";
const INCOMING_QUEUE: &str = "private-node-job-incoming-events";

/// The `Id` each destination of the configuration carries, which a delivered record reports as
/// its `configurationId`.
const DERIVED_CONFIGURATION: &str = "derived";
const INCOMING_CONFIGURATION: &str = "incoming";

/// The event values each destination asks for: every creation and every removal of an object,
/// in the `s3:<Type>:*` form that stands for every event of the type (`Event`).
const WATCHED_EVENTS: &[&str] = &["s3:ObjectCreated:*", "s3:ObjectRemoved:*"];

/// What the guest's command line overwrites one derived key with — shorter than the object that
/// key already held, so the record of the overwrite reports its own size.
const OVERWRITTEN: &str = "overwritten in the guest";

/// The service principal a role has to admit for Amazon EC2 to act as it on an instance's
/// behalf.
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The AWS-managed policy a client attaches to an instance profile's role so the agent in the
/// guest registers the node and takes the commands sent to it.
const SSM_CORE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore";

/// The interface endpoints a private subnet reaches Systems Manager through, as
/// `CreateVpcEndpoint` names one: `com.amazonaws.<region>.<service>`.
const INTERFACE_SERVICES: &[&str] = &["ssm", "ssmmessages", "ec2messages"];

/// The state a VPC endpoint serves traffic in.
const ENDPOINT_AVAILABLE: &str = "available";

/// The status an `aws` command line that carried its call out exits with: "0 -- Command was
/// successful" (AWS CLI return codes).
const CLI_SUCCEEDED: &str = "0";

/// How long this suite is given for a condition another component's clock owes.
///
/// Generous on purpose: each span is a stored due instant and nothing sleeps for one, so the
/// suite looks again until the condition holds. All this bound is for is that a move that never
/// comes fails instead of hanging; nothing asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before polling again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long the hold at the end keeps looking before concluding that nothing further came.
/// Every record the case owed has already arrived by then, so the window is read against a
/// pipeline known to be live.
const QUIET_WINDOW: Duration = Duration::from_secs(3);

/// The bytes the client stores under [`SOURCE_KEY`], which is what the job reads.
fn source_bytes() -> String {
    "the bytes the client stored for the job to reduce\n".repeat(SOURCE_LINES)
}

/// The key the derived object of `index` is written under.
fn derived_key(index: usize) -> String {
    format!("{DERIVED_PREFIX}part-{index}.bin")
}

/// How many bytes the derived object of `index` carries, which the client computes for itself
/// from the recipe the job runs.
fn derived_size(index: usize) -> usize {
    CHUNK_BYTES * (index + 1)
}

/// One IAM call that must be served, driven through the one IAM caller this test crate has.
fn iam_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    parameters: &[(&str, String)],
) {
    runtime.block_on(async { iam(router, action, parameters).await });
}

/// Build the instance profile the node runs as, the way a client building one for an in-VPC job
/// does: the managed-node policy, so the node registers and takes the commands sent to it, and
/// an inline document allowing the object calls the shipped program makes.
fn create_profile(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EC2_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam_ok(
        router,
        runtime,
        "CreateRole",
        &[
            ("RoleName", ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    );
    iam_ok(
        router,
        runtime,
        "AttachRolePolicy",
        &[
            ("RoleName", ROLE.to_string()),
            ("PolicyArn", SSM_CORE_POLICY.to_string()),
        ],
    );
    let objects = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["s3:GetObject", "s3:PutObject", "s3:DeleteObject"],
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
        }],
    })
    .to_string();
    iam_ok(
        router,
        runtime,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE.to_string()),
            ("PolicyName", "objects".to_string()),
            ("PolicyDocument", objects),
        ],
    );
    iam_ok(
        router,
        runtime,
        "CreateInstanceProfile",
        &[("InstanceProfileName", PROFILE.to_string())],
    );
    iam_ok(
        router,
        runtime,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", PROFILE.to_string()),
            ("RoleName", ROLE.to_string()),
        ],
    );
}

/// The subnet the node is launched into, and the security group it carries.
struct Network {
    subnet: String,
    group: String,
}

/// The PRIVATE network this suite's node runs in: a VPC with DNS resolution on, one subnet with
/// no way to the internet, a route table of its own, a group for the instance and a group for
/// the endpoint interfaces that admits HTTPS from it — then the interface endpoints the agent
/// reaches Systems Manager through and the gateway endpoint its object calls travel over, each
/// looked at again until Amazon EC2 reports it `available`.
fn private_network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
) -> Network {
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateVpc",
        &[("CidrBlock", "10.72.0.0/16")],
    );
    let vpc = element(&created, "vpcId");
    for attribute in ["EnableDnsSupport.Value", "EnableDnsHostnames.Value"] {
        ec2_ok(
            router,
            runtime,
            case,
            "ModifyVpcAttribute",
            &[("VpcId", &vpc), (attribute, "true")],
        );
    }
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSubnet",
        &[
            ("VpcId", &vpc),
            ("CidrBlock", "10.72.1.0/24"),
            ("AvailabilityZone", &format!("{REGION}a")),
        ],
    );
    let subnet = element(&created, "subnetId");
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateRouteTable",
        &[("VpcId", &vpc)],
    );
    let route_table = element(&created, "routeTableId");
    ec2_ok(
        router,
        runtime,
        case,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table), ("SubnetId", &subnet)],
    );
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSecurityGroup",
        &[
            ("GroupName", "private-node-job-instances"),
            ("GroupDescription", "the node this suite ships a job to"),
            ("VpcId", &vpc),
        ],
    );
    let group = element(&created, "groupId");
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSecurityGroup",
        &[
            ("GroupName", "private-node-job-endpoints"),
            ("GroupDescription", "the endpoint interfaces of the subnet"),
            ("VpcId", &vpc),
        ],
    );
    let endpoint_group = element(&created, "groupId");
    ec2_ok(
        router,
        runtime,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &endpoint_group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "443"),
            ("IpPermissions.1.ToPort", "443"),
            ("IpPermissions.1.Groups.1.GroupId", &group),
        ],
    );
    let mut endpoints: Vec<String> = Vec::new();
    for service in INTERFACE_SERVICES {
        let name = format!("com.amazonaws.{REGION}.{service}");
        let created = ec2_ok(
            router,
            runtime,
            case,
            "CreateVpcEndpoint",
            &[
                ("VpcId", &vpc),
                ("ServiceName", &name),
                ("VpcEndpointType", "Interface"),
                ("SubnetId.1", &subnet),
                ("SecurityGroupId.1", &endpoint_group),
                ("PrivateDnsEnabled", "true"),
            ],
        );
        endpoints.push(element(&created, "vpcEndpointId"));
    }
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateVpcEndpoint",
        &[
            ("VpcId", &vpc),
            ("ServiceName", &format!("com.amazonaws.{REGION}.s3")),
            ("VpcEndpointType", "Gateway"),
            ("RouteTableId.1", &route_table),
        ],
    );
    endpoints.push(element(&created, "vpcEndpointId"));
    for endpoint in &endpoints {
        let until = Instant::now() + DEADLINE;
        loop {
            let described = ec2_ok(
                router,
                runtime,
                case,
                "DescribeVpcEndpoints",
                &[("VpcEndpointId.1", endpoint)],
            );
            if elements(&described, "state")
                .iter()
                .any(|state| state == ENDPOINT_AVAILABLE)
            {
                break;
            }
            assert!(
                Instant::now() < until,
                "case {case:?}: expected {endpoint} to reach {ENDPOINT_AVAILABLE}, last read \
                 {described}"
            );
            std::thread::sleep(POLL_INTERVAL);
        }
    }
    Network { subnet, group }
}

/// Launch one instance into `network`, running as the instance profile above.
fn launch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    image: &str,
    network: &Network,
) -> String {
    let launched = ec2_ok(
        router,
        runtime,
        case,
        "RunInstances",
        &[
            ("ImageId", image),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceType", "t3.micro"),
            ("SubnetId", &network.subnet),
            ("SecurityGroupId.1", &network.group),
            ("IamInstanceProfile.Name", PROFILE),
        ],
    );
    element(&launched, "instanceId")
}

/// `PUT /<bucket>?notification` with one queue destination per prefix: the derived objects to
/// the first queue, the incoming ones to the second. The elements are the ones S3's own model
/// binds the container to (`smithy_query(query="shape",shape="NotificationConfiguration")`:
/// `QueueConfigurations` -> `QueueConfiguration`, whose `QueueArn` is `Queue`, whose `Events` is
/// `Event` and whose `Filter` carries an `S3Key` of `FilterRule` pairs).
async fn put_notification(
    router: &MultiServiceRouter,
    case: &str,
    derived_arn: &str,
    incoming_arn: &str,
) {
    let mut body = format!("<NotificationConfiguration xmlns=\"{S3_XMLNS}\">");
    for (id, arn, prefix) in [
        (DERIVED_CONFIGURATION, derived_arn, DERIVED_PREFIX),
        (INCOMING_CONFIGURATION, incoming_arn, INCOMING_PREFIX),
    ] {
        body.push_str("<QueueConfiguration>");
        body.push_str(&format!("<Id>{id}</Id><Queue>{arn}</Queue>"));
        for event in WATCHED_EVENTS {
            body.push_str(&format!("<Event>{event}</Event>"));
        }
        body.push_str(&format!(
            "<Filter><S3Key><FilterRule><Name>prefix</Name><Value>{prefix}</Value>\
             </FilterRule></S3Key></Filter>"
        ));
        body.push_str("</QueueConfiguration>");
    }
    body.push_str("</NotificationConfiguration>");
    s3_ok(
        router,
        case,
        "PUT",
        &format!("/{BUCKET}?notification"),
        &[],
        &body,
        200,
    )
    .await;
}

/// The script the client ships to the node: the universal in-guest shape — a command line that
/// brings the source object onto the machine, with its standard error collected into a file of
/// the machine's own storage and read back the way a job reports what a command could not do,
/// then an inline `python3` program that reduces it with the AWS SDK and prints ONE line for the
/// client to parse. The command line names no Region, so the one its environment holds is the
/// one its call is addressed to.
fn job_script() -> Vec<String> {
    let mut lines = vec![
        "set -uo pipefail".to_string(),
        format!("aws s3api get-object --bucket {BUCKET} --key {SOURCE_KEY} /tmp/src 2> /tmp/get.err"),
        "echo GETRC:$?".to_string(),
        "echo GETERR:$(cat /tmp/get.err)".to_string(),
        "python3 - <<'PY'".to_string(),
        "import json".to_string(),
        "import boto3".to_string(),
        "data = open('/tmp/src', 'rb').read()".to_string(),
        "client = boto3.client('s3')".to_string(),
        "written = []".to_string(),
        format!("for index in range({DERIVED_OBJECTS}):"),
        format!("    body = data[: {CHUNK_BYTES} * (index + 1)]"),
        format!("    key = '{DERIVED_PREFIX}part-' + str(index) + '.bin'"),
        format!("    client.put_object(Bucket='{BUCKET}', Key=key, Body=body)"),
        "    written.append({'key': key, 'size': len(body)})".to_string(),
    ];
    lines.push(
        "print('MANIFEST ' + json.dumps({'source': len(data), 'written': written}))".to_string(),
    );
    lines.push("PY".to_string());
    lines
}

/// The script that mutates two of the objects the job wrote, through the OTHER program a guest
/// makes object calls with: the command line overwrites one key with a shorter body, deletes
/// another and writes one under a prefix no destination of the configuration covers, and
/// reports the status each invocation exited with.
fn mutation_script(overwritten: &str, deleted: &str) -> Vec<String> {
    vec![
        "set +e".to_string(),
        format!("printf '%s' '{OVERWRITTEN}' > /tmp/over"),
        format!(
            "aws s3api put-object --bucket {BUCKET} --key {overwritten} --body /tmp/over \
             --region {REGION}"
        ),
        "echo PUTRC:$?".to_string(),
        format!("aws s3api delete-object --bucket {BUCKET} --key {deleted} --region {REGION}"),
        "echo DELRC:$?".to_string(),
        format!(
            "aws s3api put-object --bucket {BUCKET} --key {UNWATCHED_KEY} --body /tmp/over \
             --region {REGION}"
        ),
        "echo OTHERRC:$?".to_string(),
    ]
}

/// What the line labelled `label` of a command-line script reported, read off what the
/// invocation wrote to standard output — the status one of its commands exited with, or what
/// that command wrote on its standard error.
fn labelled(case: &str, report: &Value, label: &str) -> String {
    let output = written(report);
    output
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{label}:")))
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the script to report a {label} line, got {report}")
        })
}

/// What Amazon S3 holds under one key, as its own listing reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    size: u64,
    /// The entity tag, as the listing carries it, with the quotes a record does not carry taken
    /// off.
    etag: String,
}

/// Every object of `prefix` the bucket holds, by key — the service's own answer about what the
/// job's writes came to.
async fn listed(router: &MultiServiceRouter, case: &str, prefix: &str) -> BTreeMap<String, Held> {
    let body = s3_ok(
        router,
        case,
        "GET",
        &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
        &[],
        "",
        200,
    )
    .await;
    blocks_of(&body, "Contents")
        .into_iter()
        .map(|entry| {
            let key = element(entry, "Key");
            let size = element(entry, "Size").parse::<u64>().unwrap_or_else(|error| {
                panic!("case {case:?}: the listing of {key} carries no size ({error}): {entry}")
            });
            let etag = elements(entry, "ETag")
                .first()
                .map(|tag| tag.trim_matches('"').to_string())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the listing of {key} carries no entity tag: {entry}")
                });
            (key, Held { size, etag })
        })
        .collect()
}

/// One record a queue was published, reduced to what a consumer branches on.
#[derive(Debug, Clone)]
struct Record {
    event_name: String,
    configuration_id: String,
    key: String,
    /// The size the record reports, and `None` for a record of a removal, which carries none.
    size: Option<u64>,
    /// The entity tag the record reports, empty for a record of a removal.
    etag: String,
    sequencer: String,
}

/// The records of one delivered message body.
fn records_of(case: &str, body: &Value) -> Vec<Record> {
    body["Records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            let object = &record["s3"]["object"];
            assert_eq!(
                record["s3"]["bucket"]["name"].as_str(),
                Some(BUCKET),
                "case {case:?}: a record must name the bucket the change was made in, got {record}"
            );
            Record {
                event_name: record["eventName"].as_str().unwrap_or_default().to_string(),
                configuration_id: record["s3"]["configurationId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                key: object["key"].as_str().unwrap_or_default().to_string(),
                size: object["size"].as_u64(),
                etag: object["eTag"].as_str().unwrap_or_default().to_string(),
                sequencer: object["sequencer"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            }
        })
        .collect()
}

/// Take every message waiting on the queue at `url` off it, deleting each as it is handed over
/// so one delivery is read once, and keep the object records it carried.
async fn drain(router: &MultiServiceRouter, case: &str, url: &str, into: &mut Vec<Record>) {
    loop {
        let answered = sqs(
            router,
            case,
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        let messages = answered["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            return;
        }
        for message in messages {
            let text = message["Body"].as_str().unwrap_or_default();
            let body: Value = serde_json::from_str(text).unwrap_or_else(|error| {
                panic!("case {case:?}: a delivered body is not JSON ({error}): {text}")
            });
            if body.get("Records").is_none() {
                assert_eq!(
                    body["Event"].as_str(),
                    Some(TEST_EVENT),
                    "case {case:?}: a message carrying no Records must be the destination \
                     handshake, got {body}"
                );
            }
            into.extend(records_of(case, &body));
            if let Some(receipt) = message["ReceiptHandle"].as_str() {
                sqs(
                    router,
                    case,
                    "DeleteMessage",
                    &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
                )
                .await;
            }
        }
    }
}

/// Look again at the queue at `url` until it has handed over `want` records, which is the
/// barrier every assertion below is read against.
async fn records_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    want: usize,
    held: &mut Vec<Record>,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        drain(router, case, url, held).await;
        // Read AFTER the look, so a look that finally finds the record is not reported as a
        // missing one because the clock passed the deadline during it.
        if held.len() >= want {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {want} object event record(s) on {url}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The one record the queue holds for `key`, panicking when it holds none or several.
fn one_record<'a>(case: &str, held: &'a [Record], key: &str) -> &'a Record {
    let found: Vec<&Record> = held.iter().filter(|record| record.key == key).collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record for {key}, got {found:?}"
    );
    found[0]
}

/// RULE: a job shipped to a private managed node RUNS in its guest, so the objects it writes are
/// objects Amazon S3 holds — and each of those mutations publishes exactly one record to the
/// destination whose filter the key passes, carrying that object's own eTag and size and a
/// sequencer that rises for a later mutation of the same key, with nothing published to the
/// destination the key does not match.
#[test]
fn a_private_nodes_job_writes_objects_whose_events_reach_their_queue() {
    std::thread::Builder::new()
        .name("private-node-job-events".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");
            let case = "a private node's job and the events its writes publish";
            let source = source_bytes();

            // The bucket, the two destinations and the configuration that routes each prefix to
            // its own queue — then the source object the job reads, stored by the client.
            let (derived_url, incoming_url) = runtime.block_on(async {
                s3_ok(&router, case, "PUT", &format!("/{BUCKET}"), &[], "", 200).await;
                let (derived_url, derived_arn) =
                    given_queue(&router, case, DERIVED_QUEUE, BUCKET).await;
                let (incoming_url, incoming_arn) =
                    given_queue(&router, case, INCOMING_QUEUE, BUCKET).await;
                put_notification(&router, case, &derived_arn, &incoming_arn).await;
                s3_ok(
                    &router,
                    case,
                    "PUT",
                    &format!("/{BUCKET}/{SOURCE_KEY}"),
                    &[],
                    &source,
                    200,
                )
                .await;
                (derived_url, incoming_url)
            });

            // The node: a private subnet reached only through the VPC endpoints of its own VPC.
            create_profile(&router, &runtime);
            let image = image_id(&router, &runtime);
            let network = private_network(&router, &runtime, case);
            let instance = launch(&router, &runtime, case, &image, &network);
            when_managed(&router, &runtime, case, &instance);

            // The job itself, shipped the way a client drives an in-VPC machine.
            let report = ran_in_guest(&router, &runtime, case, &instance, &job_script());
            assert_eq!(
                report["Status"].as_str(),
                Some(SUCCESS_STATUS),
                "case {case:?}: the shipped job must run to success, got {report}"
            );
            assert_eq!(
                report["ResponseCode"].as_i64(),
                Some(0),
                "case {case:?}: a job that ran to success reports exit 0, got {report}"
            );
            assert_eq!(
                labelled(case, &report, "GETRC"),
                CLI_SUCCEEDED,
                "case {case:?}: the command line that brings the source object onto the machine \
                 must carry its call out, got {report}"
            );
            assert_eq!(
                labelled(case, &report, "GETERR"),
                String::new(),
                "case {case:?}: a command line that carried its call out reports no diagnostic, \
                 got {report}"
            );
            let output = written(&report);
            let line = marker(&output, "MANIFEST").unwrap_or_else(|| {
                panic!("case {case:?}: the job must print its manifest line, got {report}")
            });
            let manifest: Value = serde_json::from_str(&line).unwrap_or_else(|error| {
                panic!("case {case:?}: the manifest line is not JSON ({error}): {line}")
            });
            assert_eq!(
                manifest["source"].as_u64(),
                Some(source.len() as u64),
                "case {case:?}: the job must read the whole source object the client stored, got \
                 {manifest}"
            );
            let reported = manifest["written"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                reported.len(),
                DERIVED_OBJECTS,
                "case {case:?}: the job must report one written key per work item, got {manifest}"
            );

            // What Amazon S3 holds afterwards: the objects the guest's program wrote, each of
            // the size the recipe gives it.
            let stored = runtime.block_on(async { listed(&router, case, DERIVED_PREFIX).await });
            for index in 0..DERIVED_OBJECTS {
                let key = derived_key(index);
                let held = stored.get(&key).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: Amazon S3 must hold {key}, which the job wrote; the \
                         listing holds {stored:?}"
                    )
                });
                assert_eq!(
                    held.size,
                    derived_size(index) as u64,
                    "case {case:?}: expected {key} to hold {} bytes, got {held:?}",
                    derived_size(index)
                );
                assert_eq!(
                    reported[index]["size"].as_u64(),
                    Some(derived_size(index) as u64),
                    "case {case:?}: the job must report the size it wrote for {key}, got {:?}",
                    reported[index]
                );
                // ... and the BYTES are the ones the recipe derives from the source the client
                // stored, so what the object holds is the job's own work over the object it
                // read and not a filler of the right length.
                let read = runtime.block_on(async {
                    s3_ok(&router, case, "GET", &format!("/{BUCKET}/{key}"), &[], "", 200).await
                });
                let expected = &source[..derived_size(index)];
                assert_eq!(
                    read.len(),
                    expected.len(),
                    "case {case:?}: expected {key} to answer {} bytes, got {}",
                    expected.len(),
                    read.len()
                );
                assert!(
                    read == expected,
                    "case {case:?}: expected {key} to hold the bytes the recipe derives from the \
                     source object, got a body that differs at byte {:?}",
                    read.bytes()
                        .zip(expected.bytes())
                        .position(|(held, owed)| held != owed)
                );
            }

            // One record per written key, on the destination the derived prefix is routed to,
            // each carrying the eTag and the size the stored object has.
            let mut derived_records: Vec<Record> = Vec::new();
            crate::sized_thread::driving(&runtime, async {
                records_until(
                    &router,
                    case,
                    &derived_url,
                    DERIVED_OBJECTS,
                    &mut derived_records,
                )
                .await;
            });
            let mut first_sequencers: BTreeMap<String, String> = BTreeMap::new();
            for index in 0..DERIVED_OBJECTS {
                let key = derived_key(index);
                let record = one_record(case, &derived_records, &key);
                let held = &stored[&key];
                assert!(
                    record.event_name.starts_with("ObjectCreated:"),
                    "case {case:?}: a write of {key} is an ObjectCreated event, got {record:?}"
                );
                assert_eq!(
                    record.configuration_id, DERIVED_CONFIGURATION,
                    "case {case:?}: the record of {key} belongs to the destination its prefix \
                     names, got {record:?}"
                );
                assert_eq!(
                    record.size,
                    Some(held.size),
                    "case {case:?}: the record of {key} must carry the stored object's size \
                     {held:?}, got {record:?}"
                );
                assert_eq!(
                    record.etag, held.etag,
                    "case {case:?}: the record of {key} must carry the stored object's entity \
                     tag {held:?}, got {record:?}"
                );
                assert!(
                    !record.sequencer.is_empty(),
                    "case {case:?}: the record of {key} must carry a sequencer, got {record:?}"
                );
                first_sequencers.insert(key, record.sequencer.clone());
            }

            // The other destination holds the one write its own prefix covers — the client's
            // source object — and nothing the job wrote.
            let mut incoming_records: Vec<Record> = Vec::new();
            crate::sized_thread::driving(&runtime, async {
                records_until(&router, case, &incoming_url, 1, &mut incoming_records).await;
            });
            let incoming = one_record(case, &incoming_records, SOURCE_KEY);
            assert_eq!(
                incoming.configuration_id, INCOMING_CONFIGURATION,
                "case {case:?}: the record of {SOURCE_KEY} belongs to the destination its prefix \
                 names, got {incoming:?}"
            );

            // The SAME keys mutated again, through the other program a guest makes object calls
            // with: an overwrite of one and a delete of another.
            let overwritten = derived_key(0);
            let deleted = derived_key(1);
            let report = ran_in_guest(
                &router,
                &runtime,
                case,
                &instance,
                &mutation_script(&overwritten, &deleted),
            );
            for label in ["PUTRC", "DELRC", "OTHERRC"] {
                assert_eq!(
                    labelled(case, &report, label),
                    CLI_SUCCEEDED,
                    "case {case:?}: the guest's {label} command line must carry its call out, \
                     got {report}"
                );
            }

            // Each of those mutations publishes its own record, with a strictly greater
            // sequencer for that key: the overwrite carries the new object's size and tag, the
            // delete is a removal.
            let mut later: Vec<Record> = Vec::new();
            crate::sized_thread::driving(&runtime, async {
                records_until(&router, case, &derived_url, 2, &mut later).await;
            });
            let after = runtime.block_on(async { listed(&router, case, DERIVED_PREFIX).await });
            let rewritten = one_record(case, &later, &overwritten);
            assert!(
                rewritten.event_name.starts_with("ObjectCreated:"),
                "case {case:?}: an overwrite of {overwritten} is an ObjectCreated event, got \
                 {rewritten:?}"
            );
            let held = after.get(&overwritten).unwrap_or_else(|| {
                panic!("case {case:?}: {overwritten} must still be held, got {after:?}")
            });
            assert_eq!(
                held.size,
                OVERWRITTEN.len() as u64,
                "case {case:?}: the overwrite must leave the bytes the guest wrote, got {held:?}"
            );
            assert_eq!(
                rewritten.size,
                Some(held.size),
                "case {case:?}: the record of the overwrite carries the new size {held:?}, got \
                 {rewritten:?}"
            );
            assert_eq!(
                rewritten.etag, held.etag,
                "case {case:?}: the record of the overwrite carries the new entity tag {held:?}, \
                 got {rewritten:?}"
            );
            assert!(
                rewritten.sequencer > first_sequencers[&overwritten],
                "case {case:?}: expected the overwrite of {overwritten} to carry a sequencer \
                 above {:?}, got {:?}",
                first_sequencers[&overwritten],
                rewritten.sequencer
            );
            let removed = one_record(case, &later, &deleted);
            assert!(
                removed.event_name.starts_with("ObjectRemoved:"),
                "case {case:?}: a delete of {deleted} is an ObjectRemoved event, got {removed:?}"
            );
            assert!(
                !after.contains_key(&deleted),
                "case {case:?}: {deleted} must be gone from the bucket, got {after:?}"
            );
            assert!(
                removed.sequencer > first_sequencers[&deleted],
                "case {case:?}: expected the delete of {deleted} to carry a sequencer above \
                 {:?}, got {:?}",
                first_sequencers[&deleted],
                removed.sequencer
            );
            // A removal names the key and its sequencer and nothing of an object that is no
            // longer there, which is the record form a consumer branches on.
            assert_eq!(
                removed.size, None,
                "case {case:?}: a removal carries no size, got {removed:?}"
            );
            assert_eq!(
                removed.etag,
                String::new(),
                "case {case:?}: a removal carries no entity tag, got {removed:?}"
            );

            // The guest's last write went under a prefix NEITHER destination covers: Amazon S3
            // holds that object, so the absence of a record for it below is the filters'
            // decision and not a write that never happened.
            let unwatched = runtime.block_on(async { listed(&router, case, "other/").await });
            assert!(
                unwatched.contains_key(UNWATCHED_KEY),
                "case {case:?}: Amazon S3 must hold {UNWATCHED_KEY}, which the guest wrote; the \
                 listing holds {unwatched:?}"
            );

            // And NOTHING else, over a hold read against those barriers: no second copy of any
            // record, nothing of the job's own writes on the destination scoped to the other
            // prefix, and nothing anywhere for the key no destination's filter covers.
            crate::sized_thread::driving(&runtime, async {
                let until = Instant::now() + QUIET_WINDOW;
                while Instant::now() < until {
                    drain(&router, case, &derived_url, &mut later).await;
                    drain(&router, case, &incoming_url, &mut incoming_records).await;
                    tokio::time::sleep(POLL_INTERVAL).await;
                }
            });
            assert_eq!(
                later.len(),
                2,
                "case {case:?}: the overwrite and the delete publish one record each, got {later:?}"
            );
            assert_eq!(
                incoming_records.len(),
                1,
                "case {case:?}: the destination scoped to {INCOMING_PREFIX} is published nothing \
                 of what the job wrote under {DERIVED_PREFIX}, got {incoming_records:?}"
            );
            for (url, held) in [(&derived_url, &later), (&incoming_url, &incoming_records)] {
                assert!(
                    held.iter().all(|record| record.key != UNWATCHED_KEY),
                    "case {case:?}: no destination of the configuration covers {UNWATCHED_KEY}, \
                     so {url} is published no record of it, got {held:?}"
                );
            }
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}
