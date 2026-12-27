// SPDX-License-Identifier: CC0-1.0

//! What DataSync proves about the FILE SYSTEM before it stores an Amazon FSx for Lustre
//! location.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router. The file systems the cases name are file systems Amazon FSx really
//! minted — over the same in-process callback the handler resolves a reference through — so
//! nothing here derives an id or an ARN of its own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The region every DataSync request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// A second Region, so the rule is exercised where the file system does NOT live in the
/// Region the call was signed for: the ARN names the Region holding it.
const OTHER_REGION: &str = "eu-west-1";

/// An account that is not this emulator's, for a reference no Amazon FSx of this emulator is
/// asked about.
const FOREIGN_ACCOUNT: &str = "123456789012";

/// The class discriminator both code members of a refused file system reference carry.
const FSX_FILESYSTEM_INVALID: &str = "FsxFilesystemInvalid";

/// How long a case waits for a condition the clock owes (a deletion settling), and how often
/// it looks again. Generous: the test waits for the CONDITION, never for a fixed time.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// A router with just this service mounted on a fresh engine — no Amazon FSx to ask.
pub(crate) fn datasync_only() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` DataSync call, returning the HTTP status and the parsed response body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_slice(&payload).unwrap_or_else(|_| {
            serde_json::json!({ "__unparsed": String::from_utf8_lossy(&payload) })
        })
    };
    (status, parsed)
}

/// A DataSync call that must succeed, returning its body.
pub(crate) async fn ok(
    router: &MultiServiceRouter,
    operation: &str,
    body: serde_json::Value,
    case: &str,
) -> serde_json::Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
pub(crate) fn string(body: &serde_json::Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// The modelled `LocationArn` shape: `…:location/loc-[0-9a-z]{17}`.
pub(crate) fn assert_location_arn(arn: &str, case: &str) {
    let prefix = format!(
        "arn:aws:datasync:{SIGNED_REGION}:{}:location/loc-",
        engine::emulator_account_id()
    );
    let id = arn.strip_prefix(&prefix).unwrap_or_default();
    assert!(
        id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()),
        "case {case:?}: expected a {prefix}<17 lowercase alphanumerics> ARN, got {arn:?}"
    );
}

/// An `FsxFilesystemArn` of `account` in `region` for `file_system_id`, for the references no
/// file system was ever created under. The form is the member's own `@pattern`
/// (`^arn:(aws|aws-cn|…):fsx:[a-z\-0-9]+:[0-9]{12}:file-system/fs-[0-9a-f]+$`).
fn filesystem_arn_of(region: &str, account: &str, file_system_id: &str) -> String {
    format!("arn:aws:fsx:{region}:{account}:file-system/{file_system_id}")
}

/// The `CreateLocationFsxLustre` body for `arn`, reached through the security group
/// `security_group_arn` — which every case carries unchanged, so the only thing a row varies
/// is the file system reference.
pub(crate) fn create_request(arn: &str, security_group_arn: &str) -> serde_json::Value {
    serde_json::json!({
        "FsxFilesystemArn": arn,
        "SecurityGroupArns": [security_group_arn],
    })
}

/// A `SecurityGroupArns` entry for a group nothing created, for the cases where Amazon EC2 is
/// not mounted to be asked about it. The form is the member's own `@pattern`
/// (`^arn:(aws|aws-cn|…):ec2:[a-z\-0-9]*:[0-9]{12}:security-group/sg-[a-f0-9]+$`).
fn unresolvable_security_group_arn() -> String {
    format!(
        "arn:aws:ec2:{SIGNED_REGION}:{}:security-group/sg-0123456789abcdef0",
        engine::emulator_account_id()
    )
}

/// How DataSync words a refusal of a file system reference Amazon FSx does not hold.
fn absent_file_system_message(arn: &str) -> String {
    format!("Invalid FSx filesystem, ARN: {arn}, reason: Fsx filesystem doesn't exist")
}

/// What the service must answer one `CreateLocationFsxLustre` request.
enum Expected {
    /// The request is accepted and a location is stored.
    Accepted,
    /// The request is refused, storing nothing.
    Refused,
}

/// This service, this emulator's own Amazon FSx — the owner of file systems — and Amazon EC2,
/// which owns the subnets a file system is placed in, mounted on ONE engine, with the
/// in-process callback the DataSync handler resolves a reference over.
pub(crate) struct WithAmazonFsx {
    pub(crate) router: MultiServiceRouter,
}

impl WithAmazonFsx {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_fsx_awssimbaapiservice_v20180301::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// The in-process callback every client below is driven over — the very seam the DataSync
    /// handler resolves a file system through. No socket is opened.
    pub(crate) fn callback(&self) -> EmbeddedEmulator {
        EmbeddedEmulator::from_router(self.router.clone())
    }

    /// An Amazon FSx client for `region` over that callback.
    fn fsx(&self, region: &str) -> ::aws_sdk_fsx::Client {
        let callback = self.callback();
        let config = ::aws_sdk_fsx::Config::builder()
            .behavior_version(::aws_sdk_fsx::config::BehaviorVersion::latest())
            .http_client(callback.http_client())
            .credentials_provider(callback.aws_credentials_provider())
            .region(::aws_sdk_fsx::config::Region::new(region.to_string()))
            .endpoint_url(format!("https://fsx.{region}.amazonaws.com"))
            .retry_config(::aws_sdk_fsx::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_fsx::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_fsx::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_fsx::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_fsx::Client::from_conf(config)
    }

    /// An Amazon EC2 client for `region` over that callback.
    pub(crate) fn ec2(&self, region: &str) -> ::aws_sdk_ec2::Client {
        let callback = self.callback();
        let config = ::aws_sdk_ec2::Config::builder()
            .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
            .http_client(callback.http_client())
            .credentials_provider(callback.aws_credentials_provider())
            .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
            .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
            .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_ec2::Client::from_conf(config)
    }

    /// One security group the account has in `region`, as the ARN of a group the service that
    /// OWNS security groups reports: the default VPC's own group, which EC2 materialises for
    /// every Region. Nothing here mints an id.
    pub(crate) async fn account_security_group_arn(&self, region: &str) -> String {
        let described = self
            .ec2(region)
            .describe_security_groups()
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("EC2 must report the security groups of {region}: {error:?}")
            });
        let group_id = described
            .security_groups()
            .iter()
            .filter_map(::aws_sdk_ec2::types::SecurityGroup::group_id)
            .next()
            .unwrap_or_else(|| panic!("the account must have a security group in {region}"))
            .to_string();
        format!(
            "arn:aws:ec2:{region}:{}:security-group/{group_id}",
            engine::emulator_account_id()
        )
    }

    /// One subnet the account has in `region`, as the service that OWNS subnets reports it:
    /// the default VPC's subnet EC2 materialises for every Region. Nothing here mints an id.
    async fn account_subnet(&self, region: &str) -> String {
        let described = self
            .ec2(region)
            .describe_subnets()
            .send()
            .await
            .unwrap_or_else(|error| panic!("EC2 must report the subnets of {region}: {error:?}"));
        described
            .subnets()
            .iter()
            .filter_map(|subnet| {
                let zone = subnet.availability_zone()?;
                zone.starts_with(region)
                    .then(|| subnet.subnet_id())
                    .flatten()
            })
            .next()
            .unwrap_or_else(|| panic!("the account must have a default subnet in {region}"))
            .to_string()
    }

    /// One FSx for Lustre file system Amazon FSx mints in `region`, reported as the two values
    /// that service answered with: its ARN and its id. Nothing here derives either.
    pub(crate) async fn create_file_system(&self, region: &str, token: &str) -> (String, String) {
        let subnet = self.account_subnet(region).await;
        let created = self
            .fsx(region)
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
            .unwrap_or_else(|error| {
                panic!("Amazon FSx must create the file system {token}: {error:?}")
            });
        let file_system = created
            .file_system()
            .unwrap_or_else(|| panic!("Amazon FSx must report the file system {token}"));
        (
            file_system
                .resource_arn()
                .unwrap_or_else(|| panic!("Amazon FSx must report the ARN of {token}"))
                .to_string(),
            file_system
                .file_system_id()
                .unwrap_or_else(|| panic!("Amazon FSx must report the id of {token}"))
                .to_string(),
        )
    }

    /// Whether Amazon FSx still reports the file system `file_system_id` in `region`.
    async fn holds_file_system(&self, region: &str, file_system_id: &str) -> bool {
        self.fsx(region)
            .describe_file_systems()
            .file_system_ids(file_system_id)
            .send()
            .await
            .is_ok()
    }

    /// Ask Amazon FSx to delete a file system and look again until it reports it no longer —
    /// a deletion is a transition the clock owes, so the case waits for the CONDITION.
    async fn delete_file_system(&self, region: &str, file_system_id: &str) {
        self.fsx(region)
            .delete_file_system()
            .client_request_token(format!("delete-{file_system_id}"))
            .file_system_id(file_system_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("Amazon FSx must accept the deletion of {file_system_id}: {error:?}")
            });
        let giving_up_at = Instant::now() + DEADLINE;
        while Instant::now() < giving_up_at {
            if !self.holds_file_system(region, file_system_id).await {
                return;
            }
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
        panic!("setup: Amazon FSx never stopped reporting the deleted file system {file_system_id}");
    }

    /// The location ARNs DataSync now holds, in creation order.
    pub(crate) async fn held_locations(&self, case: &str) -> Vec<String> {
        let listed = ok(&self.router, "ListLocations", serde_json::json!({}), case).await;
        listed["Locations"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry["LocationArn"].as_str().map(ToString::to_string))
            .collect()
    }
}

/// RULE: an Amazon FSx for Lustre location is a transfer endpoint on a file system of Amazon
/// FSx, so `CreateLocationFsxLustre` resolves the file system its `FsxFilesystemArn` names
/// against that service — in the Region the ARN itself names — and refuses the request with
/// `InvalidRequestException` (400), storing nothing, when Amazon FSx answers that this account
/// holds no such file system. The refusal carries `FsxFilesystemInvalid` in BOTH `errorCode`
/// and `datasyncErrorCode` and the sentence "Invalid FSx filesystem, ARN: <arn>, reason: Fsx
/// filesystem doesn't exist". A reference Amazon FSx was not asked about is not refused on
/// these grounds.
///
/// The rows differ along what the rule generalises over: two different file systems Amazon FSx
/// holds, so the rule is not keyed to one id; a file system held in a Region other than the
/// signed one; id widths at both ends of what the owner's own `FileSystemId` admits, for
/// references nothing was created under, in either Region; a value past that bound, which the
/// owner cannot be asked about at all; a file system that was created and then deleted; and a
/// file system of another account, which is not this emulator's to hold.
#[tokio::test]
async fn create_location_fsx_lustre_resolves_the_file_system_in_amazon_fsx() {
    let aws = WithAmazonFsx::new();

    let (held_arn, held_id) = aws.create_file_system(SIGNED_REGION, "preflight-held").await;
    let (second_held_arn, _) = aws
        .create_file_system(SIGNED_REGION, "preflight-second")
        .await;
    let (other_region_arn, _) = aws
        .create_file_system(OTHER_REGION, "preflight-other-region")
        .await;
    let (deleted_arn, deleted_id) = aws
        .create_file_system(SIGNED_REGION, "preflight-deleted")
        .await;

    assert!(
        aws.holds_file_system(SIGNED_REGION, &held_id).await,
        "setup: Amazon FSx must report the file system it just minted, {held_id}"
    );
    aws.delete_file_system(SIGNED_REGION, &deleted_id).await;

    let account = engine::emulator_account_id();
    let rows: Vec<(&str, String, Expected)> = vec![
        (
            "a file system Amazon FSx holds",
            held_arn,
            Expected::Accepted,
        ),
        (
            "a second file system Amazon FSx holds",
            second_held_arn,
            Expected::Accepted,
        ),
        (
            "a file system held in a Region other than the signed one",
            other_region_arn,
            Expected::Accepted,
        ),
        (
            "the shortest id nothing was created under",
            filesystem_arn_of(SIGNED_REGION, account, "fs-0b52a0f5"),
            Expected::Refused,
        ),
        (
            "a 17-character id nothing was created under",
            filesystem_arn_of(SIGNED_REGION, account, "fs-07a3a816e0fd5b9d0"),
            Expected::Refused,
        ),
        (
            // The longest id the OWNER's own `FileSystemId` admits
            // (`smithy_query(shape="FileSystemId")`: `^(fs-[0-9a-f]{8,})$`, `length 11..21`).
            "the longest id nothing was created under",
            filesystem_arn_of(SIGNED_REGION, account, "fs-abcdef0123456789a"),
            Expected::Refused,
        ),
        (
            // Past that bound the owner cannot be asked about the value at all — it names no
            // file system id of Amazon FSx — so nothing is established and nothing is refused,
            // like every other answer that is not "this account holds no such file system".
            "an id longer than the owner's own FileSystemId admits",
            filesystem_arn_of(SIGNED_REGION, account, "fs-abcdef0123456789abcdef0123456789"),
            Expected::Accepted,
        ),
        (
            "an id nothing was created under, in another Region",
            filesystem_arn_of(OTHER_REGION, account, "fs-00ff11ee"),
            Expected::Refused,
        ),
        (
            "a file system that was created and then deleted",
            deleted_arn,
            Expected::Refused,
        ),
        (
            // Another account's Amazon FSx is not this emulator's to ask, so nothing is
            // established about the file system and nothing is refused.
            "a file system of another account",
            filesystem_arn_of(SIGNED_REGION, FOREIGN_ACCOUNT, "fs-0b52a0f5"),
            Expected::Accepted,
        ),
    ];

    let mut accepted: Vec<String> = Vec::new();
    // Every case names the same security group of the account — one Amazon EC2 really holds —
    // so what a row varies is the file system reference and nothing else.
    let security_group_arn = aws.account_security_group_arn(SIGNED_REGION).await;
    for (case, arn, expected) in rows {
        match expected {
            Expected::Accepted => {
                let created = ok(
                    &aws.router,
                    "CreateLocationFsxLustre",
                    create_request(&arn, &security_group_arn),
                    case,
                )
                .await;
                let location_arn = string(&created, "LocationArn", case);
                assert_location_arn(&location_arn, case);
                accepted.push(location_arn);
            }
            Expected::Refused => {
                let (status, parsed) = call(
                    &aws.router,
                    "CreateLocationFsxLustre",
                    create_request(&arn, &security_group_arn),
                )
                .await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected CreateLocationFsxLustre to answer 400, got {status} \
                     with {parsed}"
                );
                let wire_type = parsed["__type"].as_str().unwrap_or_default();
                assert!(
                    wire_type.contains("InvalidRequestException"),
                    "case {case:?}: expected an InvalidRequestException, got {parsed}"
                );
                for member in ["errorCode", "datasyncErrorCode"] {
                    assert_eq!(
                        parsed[member].as_str(),
                        Some(FSX_FILESYSTEM_INVALID),
                        "case {case:?}: expected {member} to carry {FSX_FILESYSTEM_INVALID:?}, \
                         got {parsed}"
                    );
                }
                let expected_message = absent_file_system_message(&arn);
                assert_eq!(
                    parsed["message"].as_str(),
                    Some(expected_message.as_str()),
                    "case {case:?}: expected the refusal to say {expected_message:?}, got {parsed}"
                );
            }
        }
    }

    // Every refused create stored nothing: the listing holds exactly the accepted locations.
    let held = aws.held_locations("listing").await;
    assert_eq!(
        held, accepted,
        "case \"listing\": expected only the accepted locations, got {held:?}"
    );
}

/// RULE: an accepted reference is the one the location KEEPS, so a location created on a file
/// system Amazon FSx holds reads back through `DescribeLocationFsxLustre` reporting that very
/// file system.
#[tokio::test]
async fn an_accepted_file_system_is_what_the_stored_location_reports() {
    let case = "round trip";
    let aws = WithAmazonFsx::new();
    let (arn, file_system_id) = aws
        .create_file_system(SIGNED_REGION, "preflight-roundtrip")
        .await;
    let security_group_arn = aws.account_security_group_arn(SIGNED_REGION).await;

    let created = ok(
        &aws.router,
        "CreateLocationFsxLustre",
        create_request(&arn, &security_group_arn),
        case,
    )
    .await;
    let location_arn = string(&created, "LocationArn", case);

    let described = ok(
        &aws.router,
        "DescribeLocationFsxLustre",
        serde_json::json!({ "LocationArn": location_arn }),
        case,
    )
    .await;
    let expected_uri = format!("fsxl://{SIGNED_REGION}.{file_system_id}/");
    assert_eq!(
        string(&described, "LocationUri", case),
        expected_uri,
        "case {case:?}: expected the file system the request named, got {described}"
    );
}

/// RULE: a refusal has to be grounded in what the OWNER of the resource answered, so an
/// emulator with no Amazon FSx mounted refuses nothing — the very references the cases above
/// are refused for are accepted here, because nothing was asked about them.
#[tokio::test]
async fn nothing_is_refused_when_amazon_fsx_cannot_be_asked() {
    let router = datasync_only();
    let account = engine::emulator_account_id();

    // One reference per id width the rows above refuse, in both Regions.
    let arns = [
        filesystem_arn_of(SIGNED_REGION, account, "fs-0b52a0f5"),
        filesystem_arn_of(SIGNED_REGION, account, "fs-07a3a816e0fd5b9d0"),
        filesystem_arn_of(OTHER_REGION, account, "fs-00ff11ee"),
    ];
    for arn in arns {
        let case = format!("no Amazon FSx mounted, {arn}");
        let created = ok(
            &router,
            "CreateLocationFsxLustre",
            create_request(&arn, &unresolvable_security_group_arn()),
            &case,
        )
        .await;
        assert_location_arn(&string(&created, "LocationArn", &case), &case);
    }
}
