// SPDX-License-Identifier: CC0-1.0

//! The documented Managed Microsoft AD client path, driven against the emulator a customer
//! STARTS: create the directory, poll the directory read until its stage settles, then
//! configure it.
//!
//! RULE: `CreateMicrosoftAD` answers a `DirectoryId` and nothing else — the create carries no
//! status member — so the only readiness signal a client has is `DescribeDirectories` ->
//! `DirectoryDescriptions[].Stage`. A client that does nothing but poll that read therefore
//! reaches the settled `Active` of the modelled `DirectoryStage` walk
//! (`smithy_query(query="shape",shape="DirectoryStage")` answers
//! `["Requested", "Creating", "Created", "Active", …]`), every stage it reads belongs to that
//! walk, the walk only moves forwards and `StageLastUpdatedDateTime` moves forwards with it;
//! and from that settled stage every Active-gated call it makes is SERVED off the directory's
//! own state: `CreateConditionalForwarder` answers HTTP 200 with an empty result body,
//! `DescribeConditionalForwarders` gives the forwarder's `DnsIpAddrs` back element for element
//! in the SUBMITTED order (`DnsIpAddrs` is a plain `@list` with no `@uniqueItems`, so the order
//! and the repetitions of the caller's list are part of the stored representation),
//! `ResetUserPassword` refuses an account the directory does not hold with the modelled
//! `UserDoesNotExistException`, and `DeleteDirectory` takes the directory away again.
//!
//! Why this suite drives the STARTED binary rather than an in-process router: the service's own
//! suites already grade the walk and the forwarder representation in process
//! (`services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/managed_ad_client_path.rs`
//! and its neighbours). What no suite covered is the configuration a client really provisions a
//! directory in — the built emulator, over its HTTPS front door, with SigV4-signed calls, the
//! directory's servers placed in subnets the OWNER of subnets reports — so this is where a
//! regression that only showed up through the front door, or only once the create's hops into
//! Amazon EC2 ran against the assembled emulator, would be read. It needs two services (the
//! owner of subnets and the owner of directories) and the started binary, which is why it is a
//! suite of this target.
//!
//! The rows differ along what the representation rule generalises over: how many addresses the
//! forwarder's list carries, the order they are in, and whether one of them is repeated.
//!
//! Nothing here asserts how long anything took: every wait polls for its CONDITION inside a
//! deadline far above every span this service publishes, so a loaded or a faster host changes
//! no outcome.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;

/// The `X-Amz-Target` prefix of Directory Service's awsJson1_1 surface, its signing name, and
/// the content type that protocol is framed in.
const DS_TARGET_PREFIX: &str = "DirectoryService_20150416";
const DS_SIGNING_NAME: &str = "ds";
const JSON_1_1: &str = "application/x-amz-json-1.1";

/// The API version Amazon EC2's query wire is addressed with, and its signing name.
const EC2_VERSION: &str = "2016-11-15";
const EC2_SIGNING_NAME: &str = "ec2";

/// The stages of the modelled `DirectoryStage` walk a create goes through, in the order the
/// modelled enum declares them: the three a directory still being built may be reported in,
/// then the stage one in service carries.
const CREATE_WALK: [&str; 4] = ["Requested", "Creating", "Created", "Active"];

/// The settled stage of that walk — the one a client polling its own create waits for.
const STAGE_ACTIVE: &str = "Active";

/// How long the poll below may take to read the settled stage before the test fails. Generous:
/// far above every span this service publishes for the walk, so what is graded is that the
/// stage settles at all, never how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How often that poll looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The administrator password the create is called with: `@sensitive`, reported back by no
/// operation, and well inside the published password rule.
const PASSWORD: &str = "Sim2Real-Pw1!";

/// One Directory Service call over the started emulator's HTTPS front door, answered as its
/// status and its parsed document.
fn ds(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, answered) = emulator.rpc(
        DS_SIGNING_NAME,
        &format!("{DS_TARGET_PREFIX}.{operation}"),
        JSON_1_1,
        body,
    );
    let parsed = serde_json::from_str::<Value>(&answered).unwrap_or(Value::String(answered));
    (status, parsed)
}

/// The text one XML element of a query-wire answer carries, by tag name.
fn element<'a>(document: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = document.find(&open)? + open.len();
    let rest = &document[start..];
    let end = rest.find(&close)?;
    Some(&rest[..end])
}

/// One subnet of the account, as the owner of subnets reports it.
struct AccountSubnet {
    id: String,
    vpc: String,
    zone: String,
}

/// Two subnets of ONE VPC in two DIFFERENT Availability Zones, read from the owner of subnets:
/// the placement a Managed Microsoft AD's servers are documented to need (its domain
/// controllers sit one per zone), taken from the account's own default VPC rather than written
/// here, so the directory's servers really sit in subnets EC2 reports.
fn two_zone_placement(emulator: &Started) -> Vec<AccountSubnet> {
    let (status, described) =
        emulator.form_call(EC2_SIGNING_NAME, EC2_VERSION, "DescribeSubnets", &[]);
    assert_eq!(
        status, 200,
        "the owner of subnets must report the account's subnets, got {status} {described}"
    );
    let mut placement: Vec<AccountSubnet> = Vec::new();
    for entry in described.split("<item>").skip(1) {
        let (Some(id), Some(vpc), Some(zone)) = (
            element(entry, "subnetId"),
            element(entry, "vpcId"),
            element(entry, "availabilityZone"),
        ) else {
            continue;
        };
        let fits = placement
            .first()
            .is_none_or(|held: &AccountSubnet| held.vpc == vpc);
        let new_zone = placement.iter().all(|subnet| subnet.zone != zone);
        if fits && new_zone {
            placement.push(AccountSubnet {
                id: id.to_string(),
                vpc: vpc.to_string(),
                zone: zone.to_string(),
            });
        }
        if placement.len() == 2 {
            break;
        }
    }
    assert_eq!(
        placement.len(),
        2,
        "expected the account to hold one subnet in each of two Availability Zones of one VPC, \
         got {described}"
    );
    placement
}

/// What one probe of the directory read observed.
#[derive(Debug, Clone, PartialEq)]
struct Observed {
    stage: String,
    stage_last_updated: f64,
}

/// The one description of `directory_id`, read the way a client's waiter reads it: the
/// directory read, filtered by the id its own create answered.
fn described(emulator: &Started, directory_id: &str) -> Value {
    let (status, answered) = ds(
        emulator,
        "DescribeDirectories",
        &json!({ "DirectoryIds": [directory_id] }),
    );
    assert_eq!(
        status, 200,
        "the directory read must be served, got {status} {answered}"
    );
    answered["DirectoryDescriptions"]
        .as_array()
        .and_then(|page| page.first().cloned())
        .unwrap_or_else(|| panic!("expected one description of {directory_id}, got {answered}"))
}

/// Poll the directory read until the stage it reports is the settled one, and answer every
/// CHANGE of stage it observed. The CONDITION is what is waited for, never a span of time.
fn polled_until_settled(emulator: &Started, directory_id: &str) -> Vec<Observed> {
    let mut observed: Vec<Observed> = Vec::new();
    let started = Instant::now();
    loop {
        let description = described(emulator, directory_id);
        let stage = description["Stage"]
            .as_str()
            .unwrap_or_else(|| panic!("expected a Stage, got {description}"))
            .to_string();
        let stage_last_updated = description["StageLastUpdatedDateTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("expected a StageLastUpdatedDateTime, got {description}"));
        if observed.last().map(|last| last.stage.as_str()) != Some(stage.as_str()) {
            observed.push(Observed {
                stage: stage.clone(),
                stage_last_updated,
            });
        }
        if stage == STAGE_ACTIVE {
            return observed;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "expected a client that only polls the directory read to reach {STAGE_ACTIVE} \
             within {SETTLE_DEADLINE:?}, observed {observed:?}"
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// One row of the address table: what the forwarder's list was submitted as.
struct AddressRow {
    case: &'static str,
    addrs: Vec<&'static str>,
}

/// RULE: the documented client path settles on the started emulator — create, poll the
/// directory read through the modelled walk to `Active` — and every Active-gated call it then
/// makes is served off the directory's own state, with the forwarder's addresses round-tripping
/// element for element in the submitted order.
#[test]
fn the_documented_client_path_settles_and_serves_its_gated_calls() {
    let emulator = Started::start();
    let placement = two_zone_placement(&emulator);

    let (status, created) = ds(
        &emulator,
        "CreateMicrosoftAD",
        &json!({
            "Name": "started.client.path.example.com",
            "Password": PASSWORD,
            "Edition": "Standard",
            "VpcSettings": {
                "VpcId": placement[0].vpc,
                "SubnetIds": placement
                    .iter()
                    .map(|subnet| subnet.id.clone())
                    .collect::<Vec<String>>(),
            },
        }),
    );
    assert_eq!(
        status, 200,
        "the create must be answered, got {status} {created}"
    );
    let directory_id = created["DirectoryId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a DirectoryId, got {created}"))
        .to_string();
    assert!(
        directory_id.len() == 12
            && directory_id.starts_with("d-")
            && directory_id[2..].bytes().all(|byte| byte.is_ascii_hexdigit()),
        "expected a DirectoryId of the modelled shape ^d-[0-9a-f]{{10}}$, got {directory_id:?}"
    );

    let observed = polled_until_settled(&emulator, &directory_id);
    let mut reached = 0usize;
    for look in &observed {
        let position = CREATE_WALK
            .iter()
            .position(|stage| *stage == look.stage)
            .unwrap_or_else(|| {
                panic!(
                    "expected every stage a poll reads to belong to the walk {CREATE_WALK:?}, \
                     observed {observed:?}"
                )
            });
        assert!(
            position >= reached,
            "expected the walk to move forwards through {CREATE_WALK:?}, observed {observed:?}"
        );
        reached = position;
    }
    assert_eq!(
        observed.last().map(|look| look.stage.as_str()),
        Some(STAGE_ACTIVE),
        "expected the walk to settle on {STAGE_ACTIVE}, observed {observed:?}"
    );
    for pair in observed.windows(2) {
        assert!(
            pair[1].stage_last_updated >= pair[0].stage_last_updated,
            "expected StageLastUpdatedDateTime to move forwards with the walk, observed \
             {observed:?}"
        );
    }

    // The rows differ along how many addresses the list carries (one, three, four), the order
    // they are in (out of sorted order, descending) and whether one of them is repeated —
    // which `DnsIpAddrs` admits, carrying no `@uniqueItems`.
    let rows: [AddressRow; 4] = [
        AddressRow {
            case: "three addresses out of sorted order",
            addrs: vec!["198.51.100.11", "198.51.100.5", "198.51.100.200"],
        },
        AddressRow {
            case: "a single address",
            addrs: vec!["203.0.113.7"],
        },
        AddressRow {
            case: "three addresses in descending order",
            addrs: vec!["10.0.0.9", "10.0.0.8", "10.0.0.7"],
        },
        AddressRow {
            case: "a list that repeats one of its addresses",
            addrs: vec!["192.0.2.5", "192.0.2.1", "192.0.2.5", "192.0.2.1"],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let domain = format!("remote{index}.example.com");
        let (status, answered) = ds(
            &emulator,
            "CreateConditionalForwarder",
            &json!({
                "DirectoryId": &directory_id,
                "RemoteDomainName": &domain,
                "DnsIpAddrs": row.addrs,
            }),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected the Active-gated write to be served, got {status} {answered}"
        );
        assert_eq!(
            answered,
            json!({}),
            "case {case:?}: expected an empty result body, got {answered}"
        );

        let (status, reported) = ds(
            &emulator,
            "DescribeConditionalForwarders",
            &json!({ "DirectoryId": &directory_id, "RemoteDomainNames": [&domain] }),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected the forwarder read to be served, got {status} {reported}"
        );
        let forwarders = reported["ConditionalForwarders"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected ConditionalForwarders, got {reported}")
            })
            .clone();
        assert_eq!(
            forwarders.len(),
            1,
            "case {case:?}: expected exactly one forwarder for {domain}, got {forwarders:?}"
        );
        assert_eq!(
            forwarders[0]["RemoteDomainName"],
            json!(domain),
            "case {case:?}: expected the submitted remote domain, got {:?}",
            forwarders[0]
        );
        assert_eq!(
            forwarders[0]["DnsIpAddrs"],
            json!(row.addrs),
            "case {case:?}: expected {:?} element for element in the submitted order, got {:?}",
            row.addrs,
            forwarders[0]["DnsIpAddrs"]
        );
    }

    // An account the settled directory does not hold is REFUSED rather than served, with the
    // modelled error for it, and the name the request sent is what the sentence names.
    let unknown = "no-such-account";
    let (status, refused) = ds(
        &emulator,
        "ResetUserPassword",
        &json!({
            "DirectoryId": &directory_id,
            "UserName": unknown,
            "NewPassword": "Sim2Real-Pw2!",
        }),
    );
    assert_eq!(
        status, 400,
        "expected an account the directory does not hold to be refused, got {status} {refused}"
    );
    assert!(
        refused["__type"]
            .as_str()
            .is_some_and(|kind| kind.ends_with("UserDoesNotExistException")),
        "expected the modelled UserDoesNotExistException, got {refused}"
    );
    assert!(
        refused["Message"]
            .as_str()
            .is_some_and(|message| message.contains(unknown)),
        "expected the refusal to name the account the request asked for, got {refused}"
    );

    // And the directory a client provisioned is one it can take away again.
    let (status, deleted) = ds(
        &emulator,
        "DeleteDirectory",
        &json!({ "DirectoryId": &directory_id }),
    );
    assert_eq!(
        status, 200,
        "expected the delete to be accepted, got {status} {deleted}\n\nthe emulator's log:\n{}",
        emulator.log()
    );
    assert_eq!(
        deleted["DirectoryId"],
        json!(directory_id),
        "expected the delete to name the directory it was asked for, got {deleted}"
    );
}
