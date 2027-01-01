// SPDX-License-Identifier: CC0-1.0

//! `CreateFileCache` mints an Amazon File Cache in the subnet the ACCOUNT has, and refuses a
//! placement the account's network does not hold.
//!
//! `SubnetIds` is "a list of subnet IDs that the cache will be accessible from" and a subnet
//! is an Amazon EC2 resource a client creates with `ec2:CreateSubnet`, so the rule under test
//! is:
//!
//! * a subnet identifier a create names resolves against what EC2 holds for the account in
//!   the Region the request is signed for: the call answers HTTP 200 with `Lifecycle`
//!   `CREATING`, a `VpcId` read off the subnet's own record, and a cache a later
//!   `DescribeFileCaches` reports, which settles `AVAILABLE` when the clock owes it;
//! * an identifier that resolves to NO subnet of the account — one EC2 never minted, or one
//!   it minted and then deleted — is refused with the modelled `InvalidNetworkSettings`
//!   (HTTP 400) naming that identifier in `InvalidSubnetId` and in its `Message`, nothing is
//!   stored, and — because the operation CHANGES what the account holds — the refused attempt
//!   is still recorded in event history with that code and message.
//!
//! EC2 is mounted beside FSx on ONE engine (the lifecycle suite's harness) and every subnet a
//! case names was MINTED by EC2 or is deliberately absent, so no identifier this suite writes
//! can pass itself off as one the account holds. Nothing here reaches into the FSx store: a
//! cache exists only because `DescribeFileCaches` reported it, and the audit record is read
//! through the shared accessor CloudTrail's own reader serves `LookupEvents` from.
//!
//! The rows differ along what the rule generalises over: which of the account's subnets (and
//! so which Availability Zone and which VPC) the cache is placed in, its storage and metadata
//! capacity, its per-unit storage throughput at both published bounds, whether a maintenance
//! window, tags, a KMS key or the copy-tags flag are stated, and — for the refusals — whether
//! the identifier was never minted, was minted and deleted, and where in the published
//! `SubnetId` length range it sits.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use crate::create_file_system_resolves_ec2_subnets::{create_subnet, create_vpc, delete_subnet};
use crate::file_system_lifecycle::{call, emulator, ok, tag_pairs, Emulator, ACCOUNT, REGION};

/// The lifecycle a create answers with ("The CreateFileCache call returns while the cache's
/// lifecycle state is still CREATING") and the one the clock owes it. Spelled out here rather
/// than read from the production constants, so a change to them fails a test instead of
/// silently changing what this suite accepts.
const LIFECYCLE_CREATING: &str = "CREATING";
const LIFECYCLE_AVAILABLE: &str = "AVAILABLE";

/// The one modelled `FileCacheType` (`smithy_query(query="shape", shape="FileCacheType")`:
/// LUSTRE) and the version AWS documents for it ("Sets the Lustre version for the cache that
/// you're creating, which must be 2.12").
const FILE_CACHE_TYPE: &str = "LUSTRE";
const FILE_CACHE_TYPE_VERSION: &str = "2.12";

/// The one modelled `FileCacheLustreDeploymentType`
/// (`smithy_query(query="shape", shape="FileCacheLustreDeploymentType")`: CACHE_1).
const DEPLOYMENT_TYPE: &str = "CACHE_1";

/// Identifiers of the published `SubnetId` form (`length 15..24`, pattern
/// `^(subnet-[0-9a-f]{8,})$`) that EC2 mints no subnet for, so each passes the boundary
/// validator and reaches the handler's resolution. Both ends of the published length appear.
const ABSENT_SUBNET: &str = "subnet-00000000deadbeef";
const SHORT_ABSENT_SUBNET: &str = "subnet-0000beef";

/// A `FileCacheId` of the published form (`^(fc-[0-9a-f]{8,})$`, `length 11..21`) the account
/// holds no cache for.
const ABSENT_FILE_CACHE_ID: &str = "fc-00000000deadbeef";

/// How long a wait below gives a clock-owed transition to be materialised: far longer than the
/// service's own transition span, so what the wait is bounded by is the CONDITION and not how
/// fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// How long a wait below pauses between two looks.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// One create that must be ACCEPTED.
#[derive(Debug, Clone, Copy)]
struct Accepted {
    case: &'static str,
    /// Which of the account's own subnets the cache is placed in, by index.
    subnet: usize,
    storage_capacity: i64,
    /// `FileCacheLustreMetadataConfiguration$StorageCapacity`.
    metadata_capacity: i64,
    /// `CreateFileCacheLustreConfiguration$PerUnitStorageThroughput`, whose modelled range is
    /// 12..1000.
    per_unit_storage_throughput: i64,
    weekly_maintenance_start_time: Option<&'static str>,
    tags: &'static [(&'static str, &'static str)],
    copy_tags: Option<bool>,
    kms_key_id: Option<&'static str>,
}

const ACCEPTED: &[Accepted] = &[
    Accepted {
        case: "1200 GiB in the first zone's subnet, no optional member stated",
        subnet: 0,
        storage_capacity: 1200,
        metadata_capacity: 2400,
        per_unit_storage_throughput: 1000,
        weekly_maintenance_start_time: None,
        tags: &[],
        copy_tags: None,
        kms_key_id: None,
    },
    Accepted {
        case: "2400 GiB in the second zone's subnet, tagged and with a maintenance window",
        subnet: 1,
        storage_capacity: 2400,
        metadata_capacity: 4800,
        per_unit_storage_throughput: 1000,
        weekly_maintenance_start_time: Some("2:03:00"),
        tags: &[("sim2real", "cache"), ("team", "storage")],
        copy_tags: Some(true),
        kms_key_id: None,
    },
    Accepted {
        case: "the published minimum throughput, a KMS key and copy-tags off",
        subnet: 0,
        storage_capacity: 1200,
        metadata_capacity: 1200,
        per_unit_storage_throughput: 12,
        weekly_maintenance_start_time: Some("7:23:59"),
        tags: &[("only", "one")],
        copy_tags: Some(false),
        kms_key_id: Some("alias/aws/fsx"),
    },
    Accepted {
        // "Valid values are 1200 GiB, 2400 GiB, and increments of 2400 GiB": a capacity two
        // increments up is one of them.
        case: "4800 GiB, the second increment above the base capacity",
        subnet: 1,
        storage_capacity: 4800,
        metadata_capacity: 2400,
        per_unit_storage_throughput: 1000,
        weekly_maintenance_start_time: None,
        tags: &[],
        copy_tags: None,
        kms_key_id: None,
    },
];

/// The request body one accepted row sends, placed in `subnet_id`.
fn request(row: &Accepted, subnet_id: &str, token: &str) -> Value {
    let mut lustre = json!({
        "PerUnitStorageThroughput": row.per_unit_storage_throughput,
        "DeploymentType": DEPLOYMENT_TYPE,
        "MetadataConfiguration": { "StorageCapacity": row.metadata_capacity },
    });
    if let Some(window) = row.weekly_maintenance_start_time {
        lustre["WeeklyMaintenanceStartTime"] = json!(window);
    }
    let mut body = json!({
        "ClientRequestToken": token,
        "FileCacheType": FILE_CACHE_TYPE,
        "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
        "StorageCapacity": row.storage_capacity,
        "SubnetIds": [subnet_id],
        "LustreConfiguration": lustre,
    });
    if !row.tags.is_empty() {
        body["Tags"] = json!(row
            .tags
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect::<Vec<Value>>());
    }
    if let Some(copy_tags) = row.copy_tags {
        body["CopyTagsToDataRepositoryAssociations"] = json!(copy_tags);
    }
    if let Some(kms_key_id) = row.kms_key_id {
        body["KmsKeyId"] = json!(kms_key_id);
    }
    body
}

/// A create that names one subnet and states the one modelled configuration, for a case whose
/// subject is not the configuration itself.
fn minimal_request(subnet_id: &str, token: &str) -> Value {
    request(&ACCEPTED[0], subnet_id, token)
}

/// The `__type` of an error body, with the namespace an `awsJson` client strips.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Every cache the store holds, read back through the implemented reader.
async fn stored_caches(router: &MultiServiceRouter) -> Vec<Value> {
    ok(router, "DescribeFileCaches", &json!({})).await["FileCaches"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The one cache `file_cache_id` names, as `DescribeFileCaches` reports it.
async fn described(router: &MultiServiceRouter, file_cache_id: &str) -> Value {
    ok(
        router,
        "DescribeFileCaches",
        &json!({ "FileCacheIds": [file_cache_id] }),
    )
    .await["FileCaches"][0]
        .clone()
}

/// Look again until the cache's `Lifecycle` is [`LIFECYCLE_AVAILABLE`], or
/// [`SETTLE_DEADLINE`] passes. A transition this service owes the clock is never slept for:
/// the condition is polled, so the case is bounded by what the store reports and not by how
/// fast the host runs.
async fn await_available(router: &MultiServiceRouter, case: &str, file_cache_id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = described(router, file_cache_id).await["Lifecycle"].clone();
        if reported == json!(LIFECYCLE_AVAILABLE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {file_cache_id} to settle {LIFECYCLE_AVAILABLE}, got \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// RULE: a create naming a subnet the account's own Amazon EC2 minted for it is accepted —
/// answered with `Lifecycle` `CREATING` and the VPC EC2 put that subnet in — and the stored
/// record is what a later read reports, settling into `AVAILABLE` when the clock owes it.
#[tokio::test]
async fn a_create_is_accepted_in_the_subnet_ec2_minted_for_the_account() {
    for (serial, row) in ACCEPTED.iter().enumerate() {
        // A fresh emulator per row, so the caches the store holds are exactly this row's.
        let account = emulator().await;
        let subnet_id = account.account_subnets()[row.subnet].clone();
        let expected_vpc = account.subnet_vpc(&subnet_id).await;

        let created = ok(
            &account.router,
            "CreateFileCache",
            &request(row, &subnet_id, &format!("accepted-{serial}")),
        )
        .await["FileCache"]
            .clone();

        let file_cache_id = created["FileCacheId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no FileCacheId in {created:?}", row.case))
            .to_string();
        // The modelled `FileCacheId` pattern `^(fc-[0-9a-f]{8,})$`, `length 11..21`.
        assert!(
            file_cache_id.starts_with("fc-")
                && (11..=21).contains(&file_cache_id.len())
                && file_cache_id[3..]
                    .chars()
                    .all(|character| character.is_ascii_hexdigit()
                        && !character.is_ascii_uppercase()),
            "case {:?}: expected a minted FileCacheId of the modelled form, got \
             {file_cache_id:?}",
            row.case
        );
        assert_eq!(
            created["SubnetIds"],
            json!([subnet_id]),
            "case {:?}: expected the requested SubnetIds on the created cache, got {:?}",
            row.case,
            created["SubnetIds"]
        );
        assert_eq!(
            created["VpcId"].as_str(),
            Some(expected_vpc.as_str()),
            "case {:?}: expected VpcId {expected_vpc} (the VPC EC2 minted this subnet in), got \
             {:?}",
            row.case,
            created["VpcId"]
        );
        // The span is never zero: a caller acting straight after the call still sees the
        // cache being created.
        assert_eq!(
            created["Lifecycle"].as_str(),
            Some(LIFECYCLE_CREATING),
            "case {:?}: expected Lifecycle {LIFECYCLE_CREATING:?}, got {:?}",
            row.case,
            created["Lifecycle"]
        );
        assert_eq!(
            (
                created["StorageCapacity"].as_i64(),
                created["FileCacheType"].as_str(),
                created["FileCacheTypeVersion"].as_str(),
                created["OwnerId"].as_str(),
            ),
            (
                Some(row.storage_capacity),
                Some(FILE_CACHE_TYPE),
                Some(FILE_CACHE_TYPE_VERSION),
                Some(ACCOUNT),
            ),
            "case {:?}: expected the created cache to report what the request stated, got \
             {created:?}",
            row.case
        );
        assert_eq!(
            created["ResourceARN"].as_str(),
            Some(format!("arn:aws:fsx:{REGION}:{ACCOUNT}:file-cache/{file_cache_id}").as_str()),
            "case {:?}: expected the cache's ARN to name it in the signed Region, got {:?}",
            row.case,
            created["ResourceARN"]
        );
        assert_eq!(
            created["DNSName"].as_str(),
            Some(format!("{file_cache_id}.fsx.{REGION}.amazonaws.com").as_str()),
            "case {:?}: expected a DNS name naming the cache in the signed Region, got {:?}",
            row.case,
            created["DNSName"]
        );
        assert_eq!(
            tag_pairs(created.get("Tags")),
            row.tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<Vec<(String, String)>>(),
            "case {:?}: expected the cache to carry the requested tags, got {:?}",
            row.case,
            created["Tags"]
        );
        assert_eq!(
            created["CopyTagsToDataRepositoryAssociations"].as_bool(),
            // "This value defaults to false."
            Some(row.copy_tags.unwrap_or(false)),
            "case {:?}: expected the documented default when the request states none, got {:?}",
            row.case,
            created["CopyTagsToDataRepositoryAssociations"]
        );
        assert_eq!(
            created["KmsKeyId"].as_str(),
            row.kms_key_id,
            "case {:?}: expected the stated KmsKeyId to be reported, got {:?}",
            row.case,
            created["KmsKeyId"]
        );
        let configuration = created["LustreConfiguration"].clone();
        assert_eq!(
            (
                configuration["PerUnitStorageThroughput"].as_i64(),
                configuration["DeploymentType"].as_str(),
                configuration["MetadataConfiguration"]["StorageCapacity"].as_i64(),
                configuration["WeeklyMaintenanceStartTime"].as_str(),
            ),
            (
                Some(row.per_unit_storage_throughput),
                Some(DEPLOYMENT_TYPE),
                Some(row.metadata_capacity),
                row.weekly_maintenance_start_time,
            ),
            "case {:?}: expected the cache's configuration to be the one stated, got \
             {configuration:?}",
            row.case
        );

        // Read back through the implemented reader: the response was the stored record.
        let reported = described(&account.router, &file_cache_id).await;
        for member in [
            "FileCacheId",
            "SubnetIds",
            "VpcId",
            "StorageCapacity",
            "ResourceARN",
            "DNSName",
            "LustreConfiguration",
            "FileCacheTypeVersion",
            "OwnerId",
            "CreationTime",
        ] {
            assert_eq!(
                reported[member], created[member],
                "case {:?}: DescribeFileCaches must report the stored {member}; the create said \
                 {:?} and the describe said {:?}",
                row.case, created[member], reported[member]
            );
        }

        // And the transition the clock owes it is the one AWS documents a create as being on
        // its way to.
        await_available(&account.router, row.case, &file_cache_id).await;
    }
}

/// Which subnet a refused row names, and where it came from.
#[derive(Debug, Clone, Copy)]
enum Subnet {
    /// A well-formed identifier EC2 minted no subnet for.
    Absent(&'static str),
    /// A subnet EC2 minted in a VPC of this account and then deleted.
    Deleted,
}

/// One create that must be REFUSED because the identifier it names resolves to no subnet.
#[derive(Debug, Clone, Copy)]
struct Refused {
    case: &'static str,
    subnet: Subnet,
}

const REFUSED: &[Refused] = &[
    Refused {
        case: "an identifier EC2 minted no subnet for",
        subnet: Subnet::Absent(ABSENT_SUBNET),
    },
    Refused {
        case: "the shortest published form, which EC2 minted no subnet for",
        subnet: Subnet::Absent(SHORT_ABSENT_SUBNET),
    },
    Refused {
        case: "a subnet EC2 minted and then deleted",
        subnet: Subnet::Deleted,
    },
];

/// The records the account's event-history log holds for the call answered under
/// `request_id` — the very log CloudTrail's `LookupEvents` reports from.
fn records_of(engine: &Arc<engine::InMemoryEngine>, request_id: &str) -> Vec<ManagementEvent> {
    let log: ::engine::ServiceState<ManagementEventLog> =
        service_common::on_behalf_of_calls::management_event_log(&**engine)
            .expect("the shared engine carries the account's management-event log");
    let held = log.lock();
    held.iter()
        .filter(|event| event.request_id == request_id)
        .cloned()
        .collect()
}

/// Dispatch one call and hand back `(status, body, request id)`: the id a response names its
/// request by is what joins the answer to its own audit record.
async fn answered(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value, String) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://fsx.us-west-2.amazonaws.com/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSSimbaAPIService_v20180301.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240102/{REGION}/fsx/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(::bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let request_id = response
        .headers()
        .get("x-amzn-requestid")
        .map(|value| value.to_str().expect("a textual header").to_string())
        .unwrap_or_default();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed, request_id)
}

/// The subnet a refused row names: one EC2 never minted, or one it minted and deleted again.
async fn refused_subnet(account: &Emulator, case: &str, named: Subnet) -> String {
    match named {
        Subnet::Absent(id) => id.to_string(),
        Subnet::Deleted => {
            let vpc = create_vpc(account, case, "10.7.0.0/16").await;
            let subnet = create_subnet(account, case, &vpc, "10.7.1.0/24", "us-west-2a").await;
            delete_subnet(account, case, &subnet).await;
            subnet
        }
    }
}

/// RULE: an identifier that resolves to no subnet of the account is refused with the modelled
/// `InvalidNetworkSettings` (HTTP 400) naming that identifier, the create stores nothing, and
/// the refused attempt is recorded in event history as a mutating call carrying the code and
/// the message it was refused with.
#[tokio::test]
async fn a_create_is_refused_for_a_subnet_ec2_does_not_hold_and_is_audited() {
    for (serial, row) in REFUSED.iter().enumerate() {
        // A fresh emulator per row, so "stores nothing" is about this row's call alone.
        let account = emulator().await;
        let subnet_id = refused_subnet(&account, row.case, row.subnet).await;
        let body = minimal_request(&subnet_id, &format!("refused-{serial}"));

        let (status, refused, request_id) = answered(&account.router, "CreateFileCache", &body).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400 for a subnet the account does not have, got {status} \
             with body {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            "InvalidNetworkSettings",
            "case {:?}: expected the modelled InvalidNetworkSettings, got {refused}",
            row.case
        );
        assert_eq!(
            refused["InvalidSubnetId"].as_str(),
            Some(subnet_id.as_str()),
            "case {:?}: expected InvalidSubnetId {subnet_id}, got {:?}",
            row.case,
            refused["InvalidSubnetId"]
        );
        // The template AWS words this refusal with, filled from the request's own identifier.
        let expected_message = format!("The subnet ID '{subnet_id}' does not exist");
        assert_eq!(
            refused["Message"].as_str(),
            Some(expected_message.as_str()),
            "case {:?}: expected the Message {expected_message:?}, got {:?}",
            row.case,
            refused["Message"]
        );
        assert!(
            stored_caches(&account.router).await.is_empty(),
            "case {:?}: a refused create must store nothing",
            row.case
        );

        // The audit half: a refused MUTATION is still a call the account's APIs served.
        let records = records_of(&account.engine, &request_id);
        assert_eq!(
            records.len(),
            1,
            "case {:?}: expected exactly one record of the call answered under {request_id}, \
             got {records:?}",
            row.case
        );
        let recorded = &records[0].call;
        assert_eq!(
            (
                recorded.event_name.as_str(),
                recorded.event_source.as_str(),
                recorded.read_only,
                recorded.error_code.as_deref(),
                recorded.error_message.as_deref(),
                recorded.account_id.as_str(),
            ),
            (
                "CreateFileCache",
                "fsx.amazonaws.com",
                false,
                Some("InvalidNetworkSettings"),
                Some(expected_message.as_str()),
                ACCOUNT,
            ),
            "case {:?}: expected the record to report the refused mutation, got {recorded:?}",
            row.case
        );
        assert_eq!(
            (
                recorded.request_parameters.get("fileCacheType"),
                recorded.request_parameters.get("subnetIds"),
            ),
            (
                Some(&json!(FILE_CACHE_TYPE)),
                Some(&json!([subnet_id.clone()])),
            ),
            "case {:?}: expected the record's requestParameters to carry the submitted cache \
             type and subnets, got {}",
            row.case,
            recorded.request_parameters
        );

        // And the same request succeeds once it names a subnet EC2 did mint, so the refusal
        // was about that identifier and nothing else.
        let repaired = ok(
            &account.router,
            "CreateFileCache",
            &minimal_request(account.subnet_a(), &format!("repaired-{serial}")),
        )
        .await;
        assert_eq!(
            repaired["FileCache"]["Lifecycle"].as_str(),
            Some(LIFECYCLE_CREATING),
            "case {:?}: the repaired create must mint a cache, got {repaired}",
            row.case
        );
    }
}

/// RULE's placement half: the cache is reachable from exactly one subnet of the account, so a
/// create naming none and one naming two are both refused with the modelled network error and
/// store nothing — a create stating no cache configuration is refused with the modelled
/// `MissingFileCacheConfiguration`, because the cache's deployment type, throughput and
/// metadata capacity are stated there and reported on every read of it — and a create stating
/// a capacity no cache has ("Valid values are 1200 GiB, 2400 GiB, and increments of 2400
/// GiB") is refused with the modelled `BadRequest`.
#[tokio::test]
async fn a_create_that_describes_no_cache_the_account_can_have_is_refused() {
    let account = emulator().await;
    let subnet_a = account.subnet_a().to_string();
    let subnet_b = account.subnet_b().to_string();
    let configuration = json!({
        "PerUnitStorageThroughput": 1000,
        "DeploymentType": DEPLOYMENT_TYPE,
        "MetadataConfiguration": { "StorageCapacity": 2400 },
    });

    // (case, the body, the expected error code)
    let cases: [(&str, Value, &str); 6] = [
        (
            "no subnet at all, which the modelled length 0..50 admits",
            json!({
                "ClientRequestToken": "no-subnet",
                "FileCacheType": FILE_CACHE_TYPE,
                "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
                "StorageCapacity": 1200,
                "SubnetIds": [],
                "LustreConfiguration": configuration.clone(),
            }),
            "InvalidNetworkSettings",
        ),
        (
            "two subnets of the account, where AWS admits only one",
            json!({
                "ClientRequestToken": "two-subnets",
                "FileCacheType": FILE_CACHE_TYPE,
                "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
                "StorageCapacity": 1200,
                "SubnetIds": [subnet_a.clone(), subnet_b.clone()],
                "LustreConfiguration": configuration.clone(),
            }),
            "InvalidNetworkSettings",
        ),
        (
            "a placement the account has, but no cache configuration",
            json!({
                "ClientRequestToken": "no-configuration",
                "FileCacheType": FILE_CACHE_TYPE,
                "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
                "StorageCapacity": 1200,
                "SubnetIds": [subnet_a.clone()],
            }),
            "MissingFileCacheConfiguration",
        ),
        (
            "a capacity between the valid values, inside the modelled range",
            json!({
                "ClientRequestToken": "capacity-1201",
                "FileCacheType": FILE_CACHE_TYPE,
                "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
                "StorageCapacity": 1201,
                "SubnetIds": [subnet_a.clone()],
                "LustreConfiguration": configuration.clone(),
            }),
            "BadRequest",
        ),
        (
            "the modelled range's own minimum, which is no cache at all",
            json!({
                "ClientRequestToken": "capacity-zero",
                "FileCacheType": FILE_CACHE_TYPE,
                "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
                "StorageCapacity": 0,
                "SubnetIds": [subnet_a.clone()],
                "LustreConfiguration": configuration.clone(),
            }),
            "BadRequest",
        ),
        (
            "a capacity above the base one that is not a whole increment",
            json!({
                "ClientRequestToken": "capacity-3600",
                "FileCacheType": FILE_CACHE_TYPE,
                "FileCacheTypeVersion": FILE_CACHE_TYPE_VERSION,
                "StorageCapacity": 3600,
                "SubnetIds": [subnet_a.clone()],
                "LustreConfiguration": configuration.clone(),
            }),
            "BadRequest",
        ),
    ];

    for (case, body, expected) in cases {
        let (status, refused) = call(&account.router, "CreateFileCache", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {refused}"
        );
        assert_eq!(
            error_code(&refused),
            expected,
            "case {case:?}: expected the modelled {expected}, got {refused}"
        );
        assert!(
            !refused["Message"].as_str().unwrap_or_default().is_empty(),
            "case {case:?}: a refusal must carry the modelled Message, got {refused}"
        );
    }

    assert!(
        stored_caches(&account.router).await.is_empty(),
        "no refused create may store a cache, got {:?}",
        stored_caches(&account.router).await
    );
}

/// RULE: `ClientRequestToken` makes the create idempotent — "If a cache with the specified
/// client request token exists and the parameters match, CreateFileCache returns the
/// description of the existing cache. If a cache with the specified client request token
/// exists and the parameters don't match, this call returns IncompatibleParameterError."
#[tokio::test]
async fn a_retried_create_replays_the_cache_its_token_minted() {
    let account = emulator().await;
    let subnet_id = account.subnet_a().to_string();
    let token = "retried-create";

    let first = ok(
        &account.router,
        "CreateFileCache",
        &minimal_request(&subnet_id, token),
    )
    .await["FileCache"]
        .clone();
    let replayed = ok(
        &account.router,
        "CreateFileCache",
        &minimal_request(&subnet_id, token),
    )
    .await["FileCache"]
        .clone();
    assert_eq!(
        replayed["FileCacheId"], first["FileCacheId"],
        "case \"same token, same parameters\": expected the retry to replay the cache the \
         first call minted, got {replayed:?} after {first:?}"
    );
    assert_eq!(
        stored_caches(&account.router).await.len(),
        1,
        "case \"same token, same parameters\": expected one cache to have been created, got {:?}",
        stored_caches(&account.router).await
    );

    // The same token with different parameters is the modelled refusal.
    let mut different = minimal_request(&subnet_id, token);
    different["StorageCapacity"] = json!(2400);
    let (status, refused) = call(&account.router, "CreateFileCache", &different).await;
    assert_eq!(
        status, 400,
        "case \"same token, other parameters\": expected HTTP 400, got {status} with body \
         {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "IncompatibleParameterError",
        "case \"same token, other parameters\": expected the modelled \
         IncompatibleParameterError, got {refused}"
    );
    assert_eq!(
        refused["Parameter"].as_str(),
        Some("ClientRequestToken"),
        "case \"same token, other parameters\": expected the refusal to name the parameter, got \
         {refused}"
    );
    assert_eq!(
        stored_caches(&account.router).await.len(),
        1,
        "case \"same token, other parameters\": a refused retry must store nothing, got {:?}",
        stored_caches(&account.router).await
    );
}

/// RULE for the reader: `DescribeFileCaches` reports the caches the account holds, and a
/// requested id it holds no cache for is the modelled `FileCacheNotFound` rather than a
/// shorter page.
#[tokio::test]
async fn describe_reports_the_caches_the_account_holds() {
    let account = emulator().await;
    assert!(
        stored_caches(&account.router).await.is_empty(),
        "an account that created no cache holds none"
    );

    let created = ok(
        &account.router,
        "CreateFileCache",
        &minimal_request(account.subnet_a(), "described"),
    )
    .await["FileCache"]
        .clone();
    let file_cache_id = created["FileCacheId"]
        .as_str()
        .expect("the created cache names itself")
        .to_string();

    let every = stored_caches(&account.router).await;
    assert_eq!(
        every.len(),
        1,
        "case \"no ids named\": expected the account's one cache, got {every:?}"
    );
    assert_eq!(
        every[0]["FileCacheId"].as_str(),
        Some(file_cache_id.as_str()),
        "case \"no ids named\": expected the created cache to be the one reported, got {every:?}"
    );

    let (status, refused) = call(
        &account.router,
        "DescribeFileCaches",
        &json!({ "FileCacheIds": [file_cache_id, ABSENT_FILE_CACHE_ID] }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an id the account holds no cache for\": expected HTTP 400, got {status} with \
         body {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "FileCacheNotFound",
        "case \"an id the account holds no cache for\": expected the modelled FileCacheNotFound, \
         got {refused}"
    );
}
