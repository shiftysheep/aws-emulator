// SPDX-License-Identifier: CC0-1.0

//! What a task execution through a location whose data is the FILES of a file system does.
//!
//! An Amazon FSx for Lustre and an Amazon EFS location are transfer endpoints on a file
//! system, so a transfer into one has to leave the entries it reports having moved IN that
//! file system, and a transfer out of one has to deliver exactly the entries under the
//! directory the location is mounted at. There is no API that reads a file system's files, so
//! the read-back is the transfer the other way: what the destination bucket ends up holding
//! after the round trip is the evidence about what the file system holds.
//!
//! Every case goes through the same front door a client uses — `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body — against a router that
//! mounts DataSync beside this emulator's own Amazon S3, IAM, Amazon FSx, Amazon EFS and
//! Amazon EC2 on ONE engine ([`super::s3_transfer_execution::Aws::with_file_systems`]). The
//! file systems the cases name are file systems those services really minted, and the objects
//! are real objects of the object store: nothing here reaches into a state struct.

use serde_json::{json, Value};

use super::s3_transfer_execution::Aws;

/// The Region every request in this suite is signed for, and the one its SDK clients address.
const REGION: &str = "us-west-2";

/// The objects the source bucket is staged with: two under one prefix — one of them nested a
/// level deeper — and one under a sibling prefix, with three distinct sizes, so no byte
/// counter can be a file count in disguise and a scoped read has a subtree to leave behind.
const SOURCE_OBJECTS: &[(&str, &[u8])] = &[
    ("keep/a.txt", b"the first file"),
    ("keep/deep/b.txt", b"the nested file, which is longer"),
    ("skip/c.txt", b"skip"),
];

/// An Amazon FSx client over the emulator's own in-process seam.
fn fsx(aws: &Aws) -> ::aws_sdk_fsx::Client {
    let callback = aws.callback();
    let config = ::aws_sdk_fsx::Config::builder()
        .behavior_version(::aws_sdk_fsx::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_fsx::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://fsx.{REGION}.amazonaws.com"))
        .retry_config(::aws_sdk_fsx::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_fsx::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_fsx::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_fsx::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_fsx::Client::from_conf(config)
}

/// An Amazon EFS client over that same seam.
fn efs(aws: &Aws) -> ::aws_sdk_efs::Client {
    let callback = aws.callback();
    let config = ::aws_sdk_efs::Config::builder()
        .behavior_version(::aws_sdk_efs::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_efs::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://elasticfilesystem.{REGION}.amazonaws.com"))
        .retry_config(::aws_sdk_efs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_efs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_efs::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_efs::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_efs::Client::from_conf(config)
}

/// An Amazon EC2 client over that same seam.
fn ec2(aws: &Aws) -> ::aws_sdk_ec2::Client {
    let callback = aws.callback();
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// One subnet the account has and the VPC holding it, as the service that OWNS subnets
/// reports them. Nothing here mints an id.
async fn account_subnet(aws: &Aws) -> (String, String) {
    let described = ec2(aws)
        .describe_subnets()
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must report the subnets of {REGION}: {error:?}"));
    described
        .subnets()
        .iter()
        .filter_map(|subnet| {
            let zone = subnet.availability_zone()?;
            if !zone.starts_with(REGION) {
                return None;
            }
            Some((subnet.subnet_id()?.to_string(), subnet.vpc_id()?.to_string()))
        })
        .next()
        .unwrap_or_else(|| panic!("the account must have a default subnet in {REGION}"))
}

/// One security group Amazon EC2 mints in `vpc_id`, as the ARN of the group that service then
/// holds — the group a file-system location's `SecurityGroupArns` names.
async fn create_security_group(aws: &Aws, vpc_id: &str, name: &str) -> String {
    let created = ec2(aws)
        .create_security_group()
        .group_name(name)
        .description("the group a DataSync transfer location reaches its file system through")
        .vpc_id(vpc_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must create the security group {name}: {error:?}"));
    let group_id = created
        .group_id()
        .unwrap_or_else(|| panic!("EC2 must report the id of the security group {name}"));
    format!(
        "arn:aws:ec2:{REGION}:{}:security-group/{group_id}",
        engine::emulator_account_id()
    )
}

/// One FSx for Lustre file system Amazon FSx mints in `subnet`, as the ARN that service
/// answered with.
async fn create_lustre_file_system(aws: &Aws, subnet: &str, token: &str) -> String {
    let created = fsx(aws)
        .create_file_system()
        .client_request_token(token)
        .file_system_type(::aws_sdk_fsx::types::FileSystemType::Lustre)
        .storage_capacity(1200)
        .subnet_ids(subnet)
        .lustre_configuration(
            ::aws_sdk_fsx::types::CreateFileSystemLustreConfiguration::builder()
                .deployment_type(::aws_sdk_fsx::types::LustreDeploymentType::Scratch2)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon FSx must create the file system: {error:?}"));
    created
        .file_system()
        .and_then(::aws_sdk_fsx::types::FileSystem::resource_arn)
        .unwrap_or_else(|| panic!("Amazon FSx must report the ARN of the file system"))
        .to_string()
}

/// One file system Amazon EFS mints, as the ARN that service answered with.
async fn create_efs_file_system(aws: &Aws, token: &str) -> String {
    let created = efs(aws)
        .create_file_system()
        .creation_token(token)
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon EFS must create the file system: {error:?}"));
    created
        .file_system_arn()
        .unwrap_or_else(|| panic!("Amazon EFS must report the ARN of the file system"))
        .to_string()
}

/// An FSx for Lustre transfer location on `filesystem_arn`, reached through the security
/// group `security_group_arn` and mounted at `subdirectory` where the case names one.
async fn create_lustre_location(
    aws: &Aws,
    filesystem_arn: &str,
    security_group_arn: &str,
    subdirectory: Option<&str>,
    case: &str,
) -> String {
    let mut request = json!({
        "FsxFilesystemArn": filesystem_arn,
        "SecurityGroupArns": [security_group_arn],
    });
    if let Some(subdirectory) = subdirectory {
        request["Subdirectory"] = json!(subdirectory);
    }
    location_arn(aws.ok("CreateLocationFsxLustre", request, case).await, case)
}

/// An Amazon EFS transfer location on `filesystem_arn`, mounted at `subdirectory` where the
/// case names one.
async fn create_efs_location(
    aws: &Aws,
    filesystem_arn: &str,
    subdirectory: Option<&str>,
    case: &str,
) -> String {
    let account = engine::emulator_account_id();
    let mut request = json!({
        "EfsFilesystemArn": filesystem_arn,
        "Ec2Config": {
            "SubnetArn": format!("arn:aws:ec2:{REGION}:{account}:subnet/subnet-0123456789abcdef0"),
            "SecurityGroupArns": [format!(
                "arn:aws:ec2:{REGION}:{account}:security-group/sg-0123456789abcdef0"
            )],
        },
    });
    if let Some(subdirectory) = subdirectory {
        request["Subdirectory"] = json!(subdirectory);
    }
    location_arn(aws.ok("CreateLocationEfs", request, case).await, case)
}

/// The `LocationArn` a create answered with.
fn location_arn(created: Value, case: &str) -> String {
    created["LocationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a LocationArn, got {created}"))
        .to_string()
}

/// One transfer task from `source` to `destination`, as the ARN DataSync answered with.
///
/// `VerifyMode: ONLY_FILES_TRANSFERRED` and `LogLevel: OFF`, so what a row varies is the two
/// locations and nothing else.
async fn create_task(aws: &Aws, source: &str, destination: &str, case: &str) -> String {
    let created = aws
        .ok(
            "CreateTask",
            json!({
                "SourceLocationArn": source,
                "DestinationLocationArn": destination,
                "Options": { "VerifyMode": "ONLY_FILES_TRANSFERRED", "LogLevel": "OFF" },
            }),
            case,
        )
        .await;
    created["TaskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a TaskArn, got {created}"))
        .to_string()
}

/// Run one transfer from `source` to `destination` to its terminal status, and return what
/// `DescribeTaskExecution` reports about it.
async fn run_transfer(aws: &Aws, source: &str, destination: &str, case: &str) -> Value {
    let task_arn = create_task(aws, source, destination, case).await;
    let execution_arn = aws.start_execution(&task_arn, case).await;
    aws.await_terminal(&execution_arn, case).await
}

/// Assert that an execution ended `SUCCESS` having moved `files` entries.
fn assert_moved(described: &Value, files: i64, bytes: i64, case: &str) {
    assert_eq!(
        described["Status"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: expected the execution to end SUCCESS, got {described}"
    );
    assert_eq!(
        described["FilesTransferred"].as_i64().unwrap_or_default(),
        files,
        "case {case:?}: expected {files} files transferred, got {described}"
    );
    assert_eq!(
        described["BytesTransferred"].as_i64().unwrap_or_default(),
        bytes,
        "case {case:?}: expected {bytes} bytes transferred, got {described}"
    );
}

/// The source bytes of the object whose key is `key`.
fn source_bytes(key: &str) -> &'static [u8] {
    SOURCE_OBJECTS
        .iter()
        .find(|(held, _)| *held == key)
        .map(|(_, body)| *body)
        .unwrap_or_else(|| panic!("the suite stages the object {key}"))
}

/// How many bytes a set of source keys holds.
fn total_bytes(keys: &[&str]) -> i64 {
    keys.iter().map(|key| source_bytes(key).len() as i64).sum()
}

/// What a transfer out of a location mounted at one subdirectory must deliver: the entries of
/// that subtree, relativized to the directory the location is mounted at.
struct ScopeRow {
    case: &'static str,
    /// The `Subdirectory` the reading location is created with, or `None` for a location that
    /// names none at all — which mounts the file system's root directory.
    subdirectory: Option<&'static str>,
    /// The destination bucket of this row's outbound transfer.
    bucket: &'static str,
    /// The keys the destination must hold afterwards, with the SOURCE key whose bytes each
    /// one carries.
    delivered: &'static [(&'static str, &'static str)],
}

/// RULE: a transfer whose source or destination is a location backed by a file system this
/// emulator holds moves the file data itself — a transfer INTO such a location persists every
/// entry it reports having transferred as a file under the directory that location is mounted
/// at, and a transfer OUT of one enumerates exactly the files under that directory,
/// relativized to it, and writes them to the destination — so a round trip through two
/// locations on one file system delivers the subtree the reading location is mounted at, with
/// the original bytes, and nothing from a sibling subtree.
///
/// The rows differ along what the rule generalises over: the mount path a reading location is
/// created with — the file system's root (both by naming it and by naming nothing at all), a
/// one-level subdirectory, a subdirectory a level deeper, a sibling subtree, and a directory
/// the file system does not hold — and so along the number of entries, their nesting and the
/// bytes each delivery carries.
#[tokio::test]
async fn an_fsx_lustre_location_carries_the_file_data_of_its_own_subdirectory() {
    let rows: &[ScopeRow] = &[
        ScopeRow {
            case: "the file system root, named",
            subdirectory: Some("/"),
            bucket: "lustre-read-root",
            delivered: &[
                ("keep/a.txt", "keep/a.txt"),
                ("keep/deep/b.txt", "keep/deep/b.txt"),
                ("skip/c.txt", "skip/c.txt"),
            ],
        },
        ScopeRow {
            case: "no subdirectory at all, which is the root",
            subdirectory: None,
            bucket: "lustre-read-default",
            delivered: &[
                ("keep/a.txt", "keep/a.txt"),
                ("keep/deep/b.txt", "keep/deep/b.txt"),
                ("skip/c.txt", "skip/c.txt"),
            ],
        },
        ScopeRow {
            case: "one subdirectory",
            subdirectory: Some("/keep/"),
            bucket: "lustre-read-keep",
            delivered: &[("a.txt", "keep/a.txt"), ("deep/b.txt", "keep/deep/b.txt")],
        },
        ScopeRow {
            case: "a subdirectory a level deeper",
            subdirectory: Some("/keep/deep/"),
            bucket: "lustre-read-deep",
            delivered: &[("b.txt", "keep/deep/b.txt")],
        },
        ScopeRow {
            case: "the sibling subtree",
            subdirectory: Some("/skip/"),
            bucket: "lustre-read-skip",
            delivered: &[("c.txt", "skip/c.txt")],
        },
        ScopeRow {
            case: "a directory the file system does not hold",
            subdirectory: Some("/absent/"),
            bucket: "lustre-read-absent",
            delivered: &[],
        },
    ];

    let aws = Aws::with_file_systems();
    let source_bucket = "lustre-transfer-source";
    let mut buckets = vec![source_bucket];
    buckets.extend(rows.iter().map(|row| row.bucket));
    let role_arn = aws.create_role(&buckets).await;
    aws.seed_bucket(source_bucket, SOURCE_OBJECTS, "setup").await;

    // The file system the whole round trip goes through: one Amazon FSx really minted, in a
    // subnet the account really has, reached through a security group Amazon EC2 really
    // holds.
    let (subnet, vpc) = account_subnet(&aws).await;
    let security_group = create_security_group(&aws, &vpc, "lustre-transfer").await;
    let filesystem_arn = create_lustre_file_system(&aws, &subnet, "lustre-transfer").await;

    // INBOUND: the whole source bucket into a Lustre location mounted at the file system's
    // root, which is where the objects land as files.
    let inbound_case = "writing a whole bucket into a Lustre location at the root";
    let source_location = aws
        .create_location(source_bucket, None, &role_arn, inbound_case)
        .await;
    let root_location = create_lustre_location(
        &aws,
        &filesystem_arn,
        &security_group,
        None,
        inbound_case,
    )
    .await;
    let inbound = run_transfer(&aws, &source_location, &root_location, inbound_case).await;
    let staged: Vec<&str> = SOURCE_OBJECTS.iter().map(|(key, _)| *key).collect();
    assert_moved(
        &inbound,
        staged.len() as i64,
        total_bytes(&staged),
        inbound_case,
    );

    // OUTBOUND: one transfer per row, out of a location mounted at that row's subdirectory.
    for row in rows {
        let case = row.case;
        let reading_location = create_lustre_location(
            &aws,
            &filesystem_arn,
            &security_group,
            row.subdirectory,
            case,
        )
        .await;
        aws.seed_bucket(row.bucket, &[], case).await;
        let destination_location = aws
            .create_location(row.bucket, None, &role_arn, case)
            .await;
        let outbound = run_transfer(&aws, &reading_location, &destination_location, case).await;
        let keys: Vec<&str> = row.delivered.iter().map(|(_, source)| *source).collect();
        assert_moved(
            &outbound,
            row.delivered.len() as i64,
            total_bytes(&keys),
            case,
        );

        let held = aws.bucket_contents(row.bucket).await;
        let expected: Vec<(String, Vec<u8>)> = row
            .delivered
            .iter()
            .map(|(key, source)| ((*key).to_string(), source_bytes(source).to_vec()))
            .collect();
        let rendered: Vec<(String, String)> = held
            .iter()
            .map(|(key, body)| (key.clone(), String::from_utf8_lossy(body).into_owned()))
            .collect();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the destination to hold {:?}, got {rendered:?}",
            row.delivered
        );
    }
}

/// RULE: the same rule over the OTHER owner of file systems — an Amazon EFS location is an
/// endpoint on an Amazon EFS file system, so a round trip through two locations on one EFS
/// file system delivers the subtree the reading location is mounted at with the original
/// bytes.
#[tokio::test]
async fn an_amazon_efs_location_carries_the_file_data_of_its_own_subdirectory() {
    let aws = Aws::with_file_systems();
    let source_bucket = "efs-transfer-source";
    let destination_bucket = "efs-transfer-destination";
    let role_arn = aws
        .create_role(&[source_bucket, destination_bucket])
        .await;
    aws.seed_bucket(source_bucket, SOURCE_OBJECTS, "setup").await;
    aws.seed_bucket(destination_bucket, &[], "setup").await;

    let filesystem_arn = create_efs_file_system(&aws, "efs-transfer").await;

    let inbound_case = "writing a whole bucket into an Amazon EFS location at the root";
    let source_location = aws
        .create_location(source_bucket, None, &role_arn, inbound_case)
        .await;
    let root_location = create_efs_location(&aws, &filesystem_arn, None, inbound_case).await;
    let inbound = run_transfer(&aws, &source_location, &root_location, inbound_case).await;
    let staged: Vec<&str> = SOURCE_OBJECTS.iter().map(|(key, _)| *key).collect();
    assert_moved(
        &inbound,
        staged.len() as i64,
        total_bytes(&staged),
        inbound_case,
    );

    let outbound_case = "reading one subdirectory of that Amazon EFS file system back out";
    let reading_location =
        create_efs_location(&aws, &filesystem_arn, Some("/keep/"), outbound_case).await;
    let destination_location = aws
        .create_location(destination_bucket, None, &role_arn, outbound_case)
        .await;
    let outbound = run_transfer(
        &aws,
        &reading_location,
        &destination_location,
        outbound_case,
    )
    .await;
    assert_moved(
        &outbound,
        2,
        total_bytes(&["keep/a.txt", "keep/deep/b.txt"]),
        outbound_case,
    );

    let held = aws.bucket_contents(destination_bucket).await;
    let expected: Vec<(String, Vec<u8>)> = vec![
        ("a.txt".to_string(), source_bytes("keep/a.txt").to_vec()),
        (
            "deep/b.txt".to_string(),
            source_bytes("keep/deep/b.txt").to_vec(),
        ),
    ];
    assert_eq!(
        held, expected,
        "case {outbound_case:?}: expected the keep/ subtree relativized to the mounted \
         directory, got {held:?}"
    );
}

/// RULE: what a file system holds is the file system's own state, so a second transfer out of
/// the same location reads what the first transfer INTO it wrote — the files are there
/// between executions, not a value one execution made up — and a transfer into a location
/// whose subdirectory lies under another's lands inside that one's subtree.
#[tokio::test]
async fn a_file_system_keeps_what_a_transfer_wrote_into_it() {
    let case = "a second read of a file system written once";
    let aws = Aws::with_file_systems();
    let source_bucket = "lustre-kept-source";
    let first_bucket = "lustre-kept-first";
    let second_bucket = "lustre-kept-second";
    let role_arn = aws
        .create_role(&[source_bucket, first_bucket, second_bucket])
        .await;
    aws.seed_bucket(source_bucket, SOURCE_OBJECTS, case).await;
    aws.seed_bucket(first_bucket, &[], case).await;
    aws.seed_bucket(second_bucket, &[], case).await;
    let (subnet, vpc) = account_subnet(&aws).await;
    let security_group = create_security_group(&aws, &vpc, "lustre-kept").await;

    let filesystem_arn = create_lustre_file_system(&aws, &subnet, "lustre-kept").await;
    // The writing location is mounted a directory DOWN, so what it writes lands under that
    // directory and a reader of the root sees it there.
    let writing_location = create_lustre_location(
        &aws,
        &filesystem_arn,
        &security_group,
        Some("/staged/"),
        case,
    )
    .await;
    let source_location = aws
        .create_location(source_bucket, None, &role_arn, case)
        .await;
    run_transfer(&aws, &source_location, &writing_location, case).await;

    let root_location = create_lustre_location(
        &aws,
        &filesystem_arn,
        &security_group,
        Some("/"),
        case,
    )
    .await;
    for bucket in [first_bucket, second_bucket] {
        let destination_location = aws.create_location(bucket, None, &role_arn, case).await;
        let read = run_transfer(&aws, &root_location, &destination_location, case).await;
        assert_eq!(
            read["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: expected the read of {bucket} to end SUCCESS, got {read}"
        );
        let held: Vec<String> = aws
            .bucket_contents(bucket)
            .await
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let expected = vec![
            "staged/keep/a.txt".to_string(),
            "staged/keep/deep/b.txt".to_string(),
            "staged/skip/c.txt".to_string(),
        ];
        assert_eq!(
            held, expected,
            "case {case:?}: expected {bucket} to hold the staged subtree {expected:?}, got \
             {held:?}"
        );
    }
}

/// The interfaces Amazon EC2 holds under `interface_arns`, as `(id, subnet, groups)`.
async fn held_interfaces(aws: &Aws, interface_arns: &[String]) -> Vec<(String, String, Vec<String>)> {
    let ids: Vec<String> = interface_arns
        .iter()
        .filter_map(|arn| arn.rsplit('/').next().map(ToString::to_string))
        .collect();
    if ids.is_empty() {
        return Vec::new();
    }
    let described = ec2(aws)
        .describe_network_interfaces()
        .set_network_interface_ids(Some(ids))
        .send()
        .await;
    let Ok(described) = described else {
        return Vec::new();
    };
    described
        .network_interfaces()
        .iter()
        .map(|interface| {
            (
                interface.network_interface_id().unwrap_or_default().to_string(),
                interface.subnet_id().unwrap_or_default().to_string(),
                interface
                    .groups()
                    .iter()
                    .filter_map(|group| group.group_id().map(ToString::to_string))
                    .collect(),
            )
        })
        .collect()
}

/// The `DescribeTask` member naming the interfaces of one side.
fn reported_interfaces(described: &Value, member: &str, case: &str) -> Vec<String> {
    described[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list {member}, got {described}"))
        .iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected ARNs in {member}, got {described}"))
                .to_string()
        })
        .collect()
}

/// RULE: DataSync reaches a location backed by a file system through the account's own
/// network, so a task naming one has network interfaces of its own: `DescribeTask` reports,
/// for that side, the ARNs of interfaces Amazon EC2 really holds, each sitting in a subnet the
/// file system is placed in and carrying the location's own security group — while the side
/// DataSync reaches over the Amazon Web Services network (an Amazon S3 bucket) reports an
/// empty list. Deleting the task takes those interfaces away again.
///
/// The rows differ along which SIDE of the task the file-system location is: the destination
/// of one task and the source of another, over the same file system.
#[tokio::test]
async fn a_task_reports_the_interfaces_datasync_created_for_a_file_system_location() {
    let aws = Aws::with_file_systems();
    let bucket = "lustre-interfaces-bucket";
    let role_arn = aws.create_role(&[bucket]).await;
    aws.seed_bucket(bucket, &[], "setup").await;
    let (subnet, vpc) = account_subnet(&aws).await;
    let security_group = create_security_group(&aws, &vpc, "lustre-interfaces").await;
    let group_id = security_group
        .rsplit('/')
        .next()
        .expect("the group ARN names a group id")
        .to_string();
    let filesystem_arn = create_lustre_file_system(&aws, &subnet, "lustre-interfaces").await;
    let bucket_location = aws.create_location(bucket, None, &role_arn, "setup").await;

    // Which member reports the file-system side, and which the Amazon S3 side.
    let rows = [
        (
            "the file system as the destination",
            "DestinationNetworkInterfaceArns",
            "SourceNetworkInterfaceArns",
            true,
        ),
        (
            "the file system as the source",
            "SourceNetworkInterfaceArns",
            "DestinationNetworkInterfaceArns",
            false,
        ),
    ];
    for (case, file_system_member, bucket_member, file_system_is_destination) in rows {
        let file_system_location =
            create_lustre_location(&aws, &filesystem_arn, &security_group, None, case).await;
        let task_arn = if file_system_is_destination {
            create_task(&aws, &bucket_location, &file_system_location, case).await
        } else {
            create_task(&aws, &file_system_location, &bucket_location, case).await
        };

        let described = aws
            .ok("DescribeTask", json!({ "TaskArn": task_arn }), case)
            .await;
        let file_system_interfaces = reported_interfaces(&described, file_system_member, case);
        assert!(
            !file_system_interfaces.is_empty(),
            "case {case:?}: expected {file_system_member} to name the interfaces DataSync \
             created, got {described}"
        );
        assert!(
            reported_interfaces(&described, bucket_member, case).is_empty(),
            "case {case:?}: expected {bucket_member} to be empty for an Amazon S3 location, \
             got {described}"
        );

        // Every ARN names an interface Amazon EC2 holds, in the file system's own subnet,
        // carrying the location's own security group.
        let held = held_interfaces(&aws, &file_system_interfaces).await;
        assert_eq!(
            held.len(),
            file_system_interfaces.len(),
            "case {case:?}: expected Amazon EC2 to hold every interface the task reports \
             ({file_system_interfaces:?}), got {held:?}"
        );
        for (id, interface_subnet, groups) in &held {
            assert_eq!(
                interface_subnet, &subnet,
                "case {case:?}: expected the interface {id} in the file system's subnet \
                 {subnet}, got {interface_subnet}"
            );
            assert!(
                groups.contains(&group_id),
                "case {case:?}: expected the interface {id} to carry the location's group \
                 {group_id}, got {groups:?}"
            );
        }

        // A deleted task leaves none of them behind.
        aws.ok("DeleteTask", json!({ "TaskArn": task_arn }), case)
            .await;
        let after = held_interfaces(&aws, &file_system_interfaces).await;
        assert!(
            after.is_empty(),
            "case {case:?}: expected the deleted task's interfaces to be gone from Amazon \
             EC2, got {after:?}"
        );
    }
}
