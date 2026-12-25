// SPDX-License-Identifier: CC0-1.0

//! A file system is placed in a VPC that admits it: `CreateFileSystem` and
//! `CreateFileSystemFromBackup` refuse a placement whose subnets belong to a VPC running
//! DEDICATED instance tenancy.
//!
//! RULE: instance tenancy is an attribute of the VPC owning the subnets a create names, and
//! Amazon FSx does not host a file system on single-tenant hardware — a create (or a restore)
//! naming a subnet of a VPC the owner of VPCs reports `dedicated` for is refused with HTTP
//! 400 `BadRequest` and stores nothing, while the same placement in a VPC of default tenancy
//! is accepted and reaches `AVAILABLE`.
//!
//! Both VPCs are minted through `ec2:CreateVpc` and both tenancies are read back from
//! `ec2:DescribeVpcs`, so the tenancy under test is the one the service that OWNS VPCs holds,
//! never a value this suite asserts of itself. Nothing here reaches into either store: a
//! refusal is the wire answer, and "stored nothing" is what `DescribeFileSystems` reports.
//!
//! The rows differ along what the rule generalises over: the modelled `FileSystemType` and
//! its per-type configuration, the Availability Zone the subnet sits in, how many subnets the
//! placement names, whether one of them is also the configuration's `PreferredSubnetId`, and
//! — in the cases below the table — whether the VPC was dedicated from its creation or was
//! moved there and back with `ec2:ModifyVpcTenancy`, and whether the placement comes from a
//! create or from a restore of a backup.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::create_file_system_resolves_ec2_subnets::{create_subnet, create_vpc_with_tenancy};
use crate::file_system_lifecycle::{call, emulator, ok, with_client_request_token, Emulator};

/// What Amazon FSx answers a placement in a dedicated-tenancy VPC. Spelled out here rather
/// than read from the production constant, so a change to the wording fails a test instead of
/// silently changing what this suite accepts. Entirely fixed text: the refusal is about the
/// VPC's tenancy attribute and carries no value of the request.
const DEDICATED_TENANCY_MESSAGE: &str =
    "Cannot create file system with a subnet whose VPC has dedicated tenancy enabled. \
     Please use a VPC without dedicated tenancy to create your file system.";

/// The two `InstanceTenancy` values `ec2:CreateVpc` admits ("The host value cannot be used
/// with this parameter. Use the default or dedicated values only").
const TENANCY_DEDICATED: &str = "dedicated";
const TENANCY_DEFAULT: &str = "default";

/// The lifecycle a create answers with and the one the clock owes it.
const LIFECYCLE_CREATING: &str = "CREATING";
const LIFECYCLE_AVAILABLE: &str = "AVAILABLE";

/// How long a wait below gives a clock-owed transition to be materialised: far longer than
/// the service's own transition span, so what the wait is bounded by is the CONDITION and not
/// how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// How long a wait below pauses between two looks.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The Availability Zones each VPC below gets a subnet in, so a row can name a placement in
/// one zone or across two.
const ZONES: [&str; 2] = ["us-west-2a", "us-west-2b"];

/// One account's network: two VPCs EC2 minted, one of each tenancy, with one subnet per zone
/// of [`ZONES`] in each.
struct Network {
    account: Emulator,
    dedicated_vpc: String,
    dedicated_subnets: Vec<String>,
    default_vpc: String,
    default_subnets: Vec<String>,
}

/// Build that network, every id as EC2 minted it, and assert the tenancy EC2 reports for each
/// VPC — the fact the service under test reads, asked of its owner rather than assumed.
///
/// The blocks are RFC 1918 ranges that overlap nothing else; a /24 per subnet leaves room for
/// every subnet a row names.
async fn network(case: &str) -> Network {
    let account = emulator().await;
    let dedicated_vpc =
        create_vpc_with_tenancy(&account, case, "10.20.0.0/16", Some(TENANCY_DEDICATED)).await;
    let default_vpc =
        create_vpc_with_tenancy(&account, case, "10.21.0.0/16", Some(TENANCY_DEFAULT)).await;

    let mut dedicated_subnets = Vec::with_capacity(ZONES.len());
    let mut default_subnets = Vec::with_capacity(ZONES.len());
    for (index, zone) in ZONES.iter().enumerate() {
        dedicated_subnets.push(
            create_subnet(
                &account,
                case,
                &dedicated_vpc,
                &format!("10.20.{}.0/24", index + 1),
                zone,
            )
            .await,
        );
        default_subnets.push(
            create_subnet(
                &account,
                case,
                &default_vpc,
                &format!("10.21.{}.0/24", index + 1),
                zone,
            )
            .await,
        );
    }

    let network = Network {
        account,
        dedicated_vpc,
        dedicated_subnets,
        default_vpc,
        default_subnets,
    };
    assert_eq!(
        network.reported_tenancy(&network.dedicated_vpc).await,
        TENANCY_DEDICATED,
        "case {case:?}: EC2 must report the dedicated tenancy it was asked for"
    );
    assert_eq!(
        network.reported_tenancy(&network.default_vpc).await,
        TENANCY_DEFAULT,
        "case {case:?}: EC2 must report the default tenancy it was asked for"
    );
    network
}

impl Network {
    /// The `InstanceTenancy` the owner of VPCs reports for `vpc_id`.
    async fn reported_tenancy(&self, vpc_id: &str) -> String {
        self.account
            .ec2
            .describe_vpcs()
            .vpc_ids(vpc_id)
            .send()
            .await
            .unwrap_or_else(|error| panic!("EC2 must report the VPC {vpc_id}: {error:?}"))
            .vpcs()
            .iter()
            .find(|vpc| vpc.vpc_id() == Some(vpc_id))
            .and_then(::aws_sdk_ec2::types::Vpc::instance_tenancy)
            .map(|tenancy| tenancy.as_str().to_string())
            .unwrap_or_else(|| panic!("EC2 must report an InstanceTenancy for {vpc_id}"))
    }

    /// The identifiers of this row's placement, in the tenancy the leg is about.
    fn subnets(&self, zones: &[usize], dedicated: bool) -> Vec<String> {
        let held = if dedicated {
            &self.dedicated_subnets
        } else {
            &self.default_subnets
        };
        zones.iter().map(|zone| held[*zone].clone()).collect()
    }
}

/// How many file systems the store holds, read back through the implemented reader.
async fn stored_count(router: &MultiServiceRouter) -> usize {
    ok(router, "DescribeFileSystems", &json!({}))
        .await["FileSystems"]
        .as_array()
        .map_or(0, Vec::len)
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

/// Dispatch `operation` and require it to be refused exactly as a dedicated-tenancy placement
/// is: HTTP 400, the modelled `BadRequest`, and the documented sentence.
async fn assert_dedicated_tenancy_refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) {
    let (status, refused) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 for a placement in a dedicated-tenancy VPC, got \
         {status} with body {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "BadRequest",
        "case {case:?}: expected the modelled BadRequest, got {refused}"
    );
    assert_eq!(
        refused["Message"].as_str(),
        Some(DEDICATED_TENANCY_MESSAGE),
        "case {case:?}: expected the documented dedicated-tenancy message, got {:?}",
        refused["Message"]
    );
}

/// Look again until the file system's `Lifecycle` is [`LIFECYCLE_AVAILABLE`], or
/// [`SETTLE_DEADLINE`] passes. A transition this service owes the clock is never slept for:
/// the condition is polled, so the case is bounded by what the store reports and not by how
/// fast the host runs.
async fn await_available(router: &MultiServiceRouter, case: &str, file_system_id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = ok(
            router,
            "DescribeFileSystems",
            &json!({ "FileSystemIds": [file_system_id] }),
        )
        .await["FileSystems"][0]["Lifecycle"]
            .clone();
        if reported == json!(LIFECYCLE_AVAILABLE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {file_system_id} to settle {LIFECYCLE_AVAILABLE}, got \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Look again until the backup's `Lifecycle` is `AVAILABLE`, or [`SETTLE_DEADLINE`] passes: a
/// restore is of a backup that is in service.
async fn await_backup_available(router: &MultiServiceRouter, case: &str, backup_id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = ok(router, "DescribeBackups", &json!({ "BackupIds": [backup_id] })).await
            ["Backups"][0]["Lifecycle"]
            .clone();
        if reported == json!(LIFECYCLE_AVAILABLE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the backup {backup_id} to settle {LIFECYCLE_AVAILABLE}, got \
             {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The per-type configuration bodies the rows carry. Each names only members the model
/// declares for that type (`smithy_query(query="operation",operation="CreateFileSystem")`),
/// with the required ones filled in.
fn open_zfs() -> Value {
    json!({
        "DeploymentType": "SINGLE_AZ_1",
        "ThroughputCapacity": 64,
        "AutomaticBackupRetentionDays": 0,
    })
}

fn lustre() -> Value {
    json!({ "DeploymentType": "SCRATCH_2" })
}

fn windows() -> Value {
    json!({ "ThroughputCapacity": 32, "DeploymentType": "MULTI_AZ_1" })
}

fn ontap() -> Value {
    json!({ "DeploymentType": "MULTI_AZ_1", "ThroughputCapacity": 128 })
}

/// One per-type configuration a row carries: the request member it goes under, and the body
/// it carries.
type Configuration = (&'static str, fn() -> Value);

/// One create, stated once and sent twice: into the dedicated-tenancy VPC, where it must be
/// refused, and into the default-tenancy one, where the identical placement must be accepted.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    file_system_type: &'static str,
    storage_capacity: i64,
    /// The per-type configuration member and the body it carries, with `"PreferredSubnetId"`
    /// filled in from `preferred` when that is `Some`.
    configuration: Option<Configuration>,
    /// Which of the row's own subnets is also named as the configuration's
    /// `PreferredSubnetId`.
    preferred: Option<usize>,
    /// The Availability Zones of [`ZONES`] the placement names, in order.
    zones: &'static [usize],
}

const ROWS: &[Row] = &[
    Row {
        case: "OpenZFS SINGLE_AZ_1 in the first zone",
        file_system_type: "OPENZFS",
        storage_capacity: 64,
        configuration: Some(("OpenZFSConfiguration", open_zfs)),
        preferred: None,
        zones: &[0],
    },
    Row {
        case: "Lustre SCRATCH_2 in the second zone",
        file_system_type: "LUSTRE",
        storage_capacity: 1200,
        configuration: Some(("LustreConfiguration", lustre)),
        preferred: None,
        zones: &[1],
    },
    Row {
        case: "Windows MULTI_AZ_1 across both zones, the first preferred",
        file_system_type: "WINDOWS",
        storage_capacity: 32,
        configuration: Some(("WindowsConfiguration", windows)),
        preferred: Some(0),
        zones: &[0, 1],
    },
    Row {
        case: "ONTAP MULTI_AZ_1 across both zones, the second preferred",
        file_system_type: "ONTAP",
        storage_capacity: 1024,
        configuration: Some(("OntapConfiguration", ontap)),
        preferred: Some(1),
        zones: &[0, 1],
    },
    Row {
        case: "a type carrying no per-type configuration at all",
        file_system_type: "WINDOWS",
        storage_capacity: 32,
        configuration: None,
        preferred: None,
        zones: &[1],
    },
];

/// The request body one row sends for the subnets `named`.
fn request(row: &Row, named: &[String]) -> Value {
    let mut body = json!({
        "FileSystemType": row.file_system_type,
        "StorageCapacity": row.storage_capacity,
        "SubnetIds": named,
    });
    if let Some((member, configuration)) = row.configuration {
        let mut configuration = configuration();
        if let Some(preferred) = row.preferred {
            configuration["PreferredSubnetId"] = json!(named[preferred]);
        }
        body[member] = configuration;
    }
    with_client_request_token(&body)
}

/// RULE: a create whose subnets belong to a VPC of DEDICATED instance tenancy is refused with
/// HTTP 400 `BadRequest` and the documented sentence, and stores nothing; the identical
/// placement in a VPC of default tenancy is accepted.
#[tokio::test]
async fn a_create_in_a_dedicated_tenancy_vpc_is_refused_and_stores_nothing() {
    for row in ROWS {
        // A fresh emulator per row, so the network EC2 minted is exactly this row's and the
        // store starts empty.
        let net = network(row.case).await;

        assert_dedicated_tenancy_refusal(
            &net.account.router,
            row.case,
            "CreateFileSystem",
            &request(row, &net.subnets(row.zones, true)),
        )
        .await;
        assert_eq!(
            stored_count(&net.account.router).await,
            0,
            "case {:?}: a refused create must store nothing",
            row.case
        );

        // The same request, placed in the VPC of default tenancy: the refusal above was about
        // the tenancy of the VPC and nothing else in the request.
        let accepted = ok(
            &net.account.router,
            "CreateFileSystem",
            &request(row, &net.subnets(row.zones, false)),
        )
        .await["FileSystem"]
            .clone();
        assert_eq!(
            accepted["VpcId"].as_str(),
            Some(net.default_vpc.as_str()),
            "case {:?}: expected the file system in the default-tenancy VPC, got {:?}",
            row.case,
            accepted["VpcId"]
        );
        assert_eq!(
            accepted["Lifecycle"].as_str(),
            Some(LIFECYCLE_CREATING),
            "case {:?}: expected Lifecycle {LIFECYCLE_CREATING:?}, got {:?}",
            row.case,
            accepted["Lifecycle"]
        );
        assert_eq!(
            stored_count(&net.account.router).await,
            1,
            "case {:?}: the accepted create must be the only stored file system",
            row.case
        );
    }
}

/// RULE: the tenancy is read from the VPC at the time of the call, so once
/// `ec2:ModifyVpcTenancy` moves the VPC to default tenancy the identical create is accepted
/// and reaches `AVAILABLE`.
#[tokio::test]
async fn the_same_create_is_accepted_once_the_vpc_leaves_dedicated_tenancy() {
    let case = "a VPC moved off dedicated tenancy";
    let net = network(case).await;
    let named = net.subnets(&[0], true);
    let asked = request(&ROWS[0], &named);

    assert_dedicated_tenancy_refusal(&net.account.router, case, "CreateFileSystem", &asked).await;

    // "You can change the instance tenancy attribute of a VPC to default only."
    net.account
        .ec2
        .modify_vpc_tenancy()
        .vpc_id(&net.dedicated_vpc)
        .instance_tenancy(TENANCY_DEFAULT.into())
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must move the VPC's tenancy: {error:?}"));
    assert_eq!(
        net.reported_tenancy(&net.dedicated_vpc).await,
        TENANCY_DEFAULT,
        "case {case:?}: EC2 must report the tenancy it was moved to"
    );

    let accepted = ok(&net.account.router, "CreateFileSystem", &asked).await["FileSystem"].clone();
    assert_eq!(
        accepted["VpcId"].as_str(),
        Some(net.dedicated_vpc.as_str()),
        "case {case:?}: expected the file system in the VPC the subnet belongs to, got {:?}",
        accepted["VpcId"]
    );
    let id = accepted["FileSystemId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FileSystemId in {accepted}"))
        .to_string();
    await_available(&net.account.router, case, &id).await;
}

/// RULE: a restore is placed on the same terms a create is, so
/// `CreateFileSystemFromBackup` refuses the dedicated-tenancy placement with the same
/// `BadRequest` and stores no second file system, while the restore into the default-tenancy
/// VPC is accepted.
#[tokio::test]
async fn a_restore_into_a_dedicated_tenancy_vpc_is_refused() {
    let case = "a restore into a dedicated-tenancy VPC";
    let net = network(case).await;

    // The source: one file system in the VPC that admits it, backed up once it is in service.
    let source = ok(
        &net.account.router,
        "CreateFileSystem",
        &request(&ROWS[0], &net.subnets(&[0], false)),
    )
    .await["FileSystem"]
        .clone();
    let source_id = source["FileSystemId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FileSystemId in {source}"))
        .to_string();
    await_available(&net.account.router, case, &source_id).await;
    let backup = ok(
        &net.account.router,
        "CreateBackup",
        &with_client_request_token(&json!({ "FileSystemId": source_id })),
    )
    .await["Backup"]
        .clone();
    let backup_id = backup["BackupId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no BackupId in {backup}"))
        .to_string();
    await_backup_available(&net.account.router, case, &backup_id).await;

    assert_dedicated_tenancy_refusal(
        &net.account.router,
        case,
        "CreateFileSystemFromBackup",
        &with_client_request_token(&json!({
            "BackupId": backup_id,
            "SubnetIds": net.subnets(&[0], true),
        })),
    )
    .await;
    assert_eq!(
        stored_count(&net.account.router).await,
        1,
        "case {case:?}: a refused restore must store no second file system"
    );

    // The same restore, placed in the VPC of default tenancy.
    let restored = ok(
        &net.account.router,
        "CreateFileSystemFromBackup",
        &with_client_request_token(&json!({
            "BackupId": backup_id,
            "SubnetIds": net.subnets(&[1], false),
        })),
    )
    .await["FileSystem"]
        .clone();
    assert_eq!(
        restored["VpcId"].as_str(),
        Some(net.default_vpc.as_str()),
        "case {case:?}: expected the restored file system in the default-tenancy VPC, got {:?}",
        restored["VpcId"]
    );
    assert_eq!(
        stored_count(&net.account.router).await,
        2,
        "case {case:?}: the accepted restore must be stored beside its source"
    );
}
