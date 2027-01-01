// SPDX-License-Identifier: CC0-1.0

//! The MOUNT-TARGET prerequisite a sandbox's Amazon S3 Files mount has to satisfy.
//!
//! RULE: a session mounts an S3 Files access point through a mount target of the file
//! system that owns it, so a file system with no mount target cannot be mounted at all: a
//! sandbox create naming one is refused with the modelled `ValidationException` (HTTP 400)
//! and nothing is created. The file system and its mount targets belong to Amazon S3 Files,
//! which is mounted beside this control plane on ONE engine here — what the assembled
//! emulator does — so every file system, access point and mount target a row names exists
//! only because that service created it, and every mount target is placed in a subnet
//! Amazon EC2, the owner of subnets, really holds.
//!
//! The table spans what the rule generalises over: how many access points the sandbox
//! mounts, whether their file system has a mount target, whether the offending entry sits
//! first or last in the list, a file system Amazon S3 Files holds nothing for (which is
//! evidence of nothing and refuses nothing), an Amazon EFS entry beside the S3 Files ones,
//! and which sandbox family the create belongs to.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The bucket an S3 Files file system is a view of. No Amazon S3 is mounted here, so
/// nothing is known about it and that service's own bucket gate refuses nothing: what each
/// row turns on is the mount target alone.
const BUCKET: &str = "arn:aws:s3:::agentcore-sandbox-mounts";

/// The role S3 Files reads and writes the bucket as, satisfying that service's `RoleArn`.
const S3_FILES_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/S3FilesRole";

/// How long a wait for a condition the clock owes may take, and how long it pauses between
/// two looks: the wait is for the CONDITION, so a slower host only looks again.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// What one call answered: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn text(&self, member: &str) -> String {
        self.body[member]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The error code `restJson1` puts in `__type`.
    fn error_code(&self) -> String {
        self.body["__type"]
            .as_str()
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// This emulator with the three services one mount involves on the one shared engine: the
/// control plane under test, Amazon S3 Files (the owner of the file system, its access
/// points and its mount targets) and Amazon EC2 (the owner of the subnet a mount target is
/// placed in), plus an EC2 client over the router's own in-process callback.
struct Emulator {
    router: MultiServiceRouter,
    ec2: ::aws_sdk_ec2::Client,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator, so the suite exercises routing and the
        // handlers rather than this process's SigV4 keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_s3files_s3files::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = EmbeddedEmulator::from_router(router.clone());
        let ec2 = ::aws_sdk_ec2::Client::from_conf(
            ::aws_sdk_ec2::Config::builder()
                .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
                .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
                .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
                .credentials_provider(callback.aws_credentials_provider())
                .http_client(callback.http_client())
                .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
                .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
                .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
                .stalled_stream_protection(
                    ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
                )
                .build(),
        );
        Self { router, ec2 }
    }

    /// One `restJson1` request to the service whose SigV4 signing name is `signing_name`,
    /// which is what the router routes on and what the handlers read the Region from.
    async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261223/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
            .header("authorization", authorization)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let response = self
            .router
            .dispatch(request.body(payload).expect("a well-formed request"))
            .await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer {
            status,
            body: parsed,
        }
    }

    /// A file system of Amazon S3 Files, created through that service's own front door.
    async fn given_file_system(&self, token: &str) -> FileSystem {
        let created = self
            .call(
                "s3files",
                "PUT",
                "/file-systems",
                Some(&json!({
                    "bucket": BUCKET,
                    "roleArn": S3_FILES_ROLE_ARN,
                    "clientToken": token,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "setup CreateFileSystem({token:?}): expected HTTP 201, got {} ({})",
            created.status, created.body
        );
        FileSystem {
            id: created.text("fileSystemId"),
            arn: created.text("fileSystemArn"),
        }
    }

    /// An access point of `file_system`, created through S3 Files' own front door.
    ///
    /// The create names the token it is created under: S3 Files refuses a create that names
    /// none ("ClientToken is required.") and refuses a second create carrying a token it has
    /// already consumed, so every access point this setup asks for states a token of its own.
    async fn given_access_point(&self, file_system: &FileSystem, token: &str) -> String {
        let created = self
            .call(
                "s3files",
                "PUT",
                "/access-points",
                Some(&json!({
                    "fileSystemId": file_system.id,
                    "clientToken": token,
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup CreateAccessPoint({:?}): expected HTTP 200, got {} ({})",
            file_system.id, created.status, created.body
        );
        created.text("accessPointArn")
    }

    /// A mount target for `file_system`, placed in a subnet Amazon EC2 holds.
    async fn given_mount_target(&self, file_system: &FileSystem) {
        let described = self
            .ec2
            .describe_subnets()
            .send()
            .await
            .expect("EC2 must report the account's subnets");
        let subnet_id = described
            .subnets()
            .iter()
            .find_map(|subnet| subnet.subnet_id())
            .expect("the account's network must have a subnet to place a mount target in")
            .to_string();
        let created = self
            .call(
                "s3files",
                "PUT",
                "/mount-targets",
                Some(&json!({"fileSystemId": file_system.id, "subnetId": subnet_id})),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup CreateMountTarget({:?}): expected HTTP 200, got {} ({})",
            file_system.id, created.status, created.body
        );
        // The mount target is this service's prerequisite as soon as S3 Files holds it;
        // the read below only confirms that service really answers for it, so the rule is
        // grounded in the owner's own inventory rather than in this call's response.
        let started = Instant::now();
        loop {
            let listed = self
                .call(
                    "s3files",
                    "GET",
                    &format!("/mount-targets?fileSystemId={}", file_system.id),
                    None,
                )
                .await;
            let held = listed.body["mountTargets"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default();
            if held > 0 {
                return;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "setup ListMountTargets({:?}): expected the owner to report the mount target, \
                 last read {}",
                file_system.id,
                listed.body
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// One file system of Amazon S3 Files, by the identifiers that service minted for it.
struct FileSystem {
    id: String,
    arn: String,
}

/// One `s3FilesConfiguration` entry mounting `access_point_arn` of `file_system_arn` at a
/// path of its own.
fn s3_files_mount(file_system_arn: &str, access_point_arn: &str, index: usize) -> Value {
    json!({"s3FilesConfiguration": {
        "accessPointArn": access_point_arn,
        "fileSystemArn": file_system_arn,
        "mountPath": format!("/mnt/share{index}"),
    }})
}

/// One `efsConfiguration` entry, naming a file system of ANOTHER service: this rule reads
/// the S3 Files entries beside it and says nothing about this one.
fn efs_mount(index: usize) -> Value {
    json!({"efsConfiguration": {
        "accessPointArn": "arn:aws:elasticfilesystem:us-east-1:000000000000:access-point/fsap-0123456789abcdef1",
        "fileSystemArn": "arn:aws:elasticfilesystem:us-east-1:000000000000:file-system/fs-0123456789abcdef1",
        "mountPath": format!("/mnt/efs{index}"),
    }})
}

/// What AWS answers a sandbox create whose S3 Files file system has no mount target. The
/// whole sentence is fixed text.
const NO_MOUNT_TARGETS: &str =
    "No mount targets found for the S3 Files file system associated with the access point";

/// RULE: a sandbox mounting an S3 Files access point is created only when the file system
/// that owns the access point has a mount target.
#[tokio::test]
async fn a_sandbox_mounts_only_a_file_system_that_has_a_mount_target() {
    let emulator = Emulator::new();

    // One file system with no mount target, and one that has been given one. Both are
    // created through S3 Files' own API, so the difference between the two rows is a mount
    // target that service really holds.
    let unmountable = emulator.given_file_system("sandbox-unmountable").await;
    let mountable = emulator.given_file_system("sandbox-mountable").await;
    emulator.given_mount_target(&mountable).await;

    let unmountable_points = [
        emulator
            .given_access_point(&unmountable, "sandbox-unmountable-point-0")
            .await,
        emulator
            .given_access_point(&unmountable, "sandbox-unmountable-point-1")
            .await,
    ];
    let mountable_points = [
        emulator
            .given_access_point(&mountable, "sandbox-mountable-point-0")
            .await,
        emulator
            .given_access_point(&mountable, "sandbox-mountable-point-1")
            .await,
    ];

    // A file system ARN of the form the member takes, which S3 Files holds nothing for.
    let unheld_file_system =
        format!("arn:aws:s3files:{REGION}:000000000000:file-system/fs-0123456789abcdef1");
    let unheld_access_point = format!("{unheld_file_system}/access-point/fsap-0123456789abcdef1");

    // (case, the configurations the create carries, whether it is refused)
    let rows: Vec<(&str, Vec<Value>, bool)> = vec![
        ("no file system at all", vec![], false),
        (
            "one access point of a file system with a mount target",
            vec![s3_files_mount(&mountable.arn, &mountable_points[0], 0)],
            false,
        ),
        (
            "two access points of a file system with a mount target",
            vec![
                s3_files_mount(&mountable.arn, &mountable_points[0], 0),
                s3_files_mount(&mountable.arn, &mountable_points[1], 1),
            ],
            false,
        ),
        (
            "one access point of a file system with no mount target",
            vec![s3_files_mount(&unmountable.arn, &unmountable_points[0], 0)],
            true,
        ),
        (
            "two access points of a file system with no mount target",
            vec![
                s3_files_mount(&unmountable.arn, &unmountable_points[0], 0),
                s3_files_mount(&unmountable.arn, &unmountable_points[1], 1),
            ],
            true,
        ),
        (
            "a mountable access point followed by an unmountable one",
            vec![
                s3_files_mount(&mountable.arn, &mountable_points[0], 0),
                s3_files_mount(&unmountable.arn, &unmountable_points[0], 1),
            ],
            true,
        ),
        (
            "an unmountable access point followed by a mountable one",
            vec![
                s3_files_mount(&unmountable.arn, &unmountable_points[0], 0),
                s3_files_mount(&mountable.arn, &mountable_points[0], 1),
            ],
            true,
        ),
        (
            "a file system Amazon S3 Files holds nothing for",
            vec![s3_files_mount(&unheld_file_system, &unheld_access_point, 0)],
            false,
        ),
        (
            "an EFS access point beside a mountable S3 Files one",
            vec![
                s3_files_mount(&mountable.arn, &mountable_points[0], 0),
                efs_mount(1),
            ],
            false,
        ),
        (
            "an EFS access point beside an unmountable S3 Files one",
            vec![
                s3_files_mount(&unmountable.arn, &unmountable_points[0], 0),
                efs_mount(1),
            ],
            true,
        ),
    ];

    // Both families that take the member, so neither can admit a mount the other refuses.
    let families: [(&str, &str); 2] = [
        ("CreateCodeInterpreter", "/code-interpreters"),
        ("CreateBrowser", "/browsers"),
    ];

    for (family, uri) in families {
        for (index, (case, configurations, refused)) in rows.iter().enumerate() {
            let body = json!({
                "name": format!("mount{index}"),
                "networkConfiguration": {"networkMode": "PUBLIC"},
                "filesystemConfigurations": configurations,
            });
            let answered = emulator
                .call("bedrock-agentcore", "PUT", uri, Some(&body))
                .await;
            if *refused {
                assert_eq!(
                    (
                        answered.status,
                        answered.error_code().as_str(),
                        answered.text("message")
                    ),
                    (400, "ValidationException", NO_MOUNT_TARGETS.to_string()),
                    "case {case:?} ({family}): expected the modelled 400 stating the missing \
                     mount target, got {} ({})",
                    answered.status,
                    answered.body
                );
            } else {
                assert_eq!(
                    answered.status, 202,
                    "case {case:?} ({family}): expected the create to be accepted, got {} ({})",
                    answered.status, answered.body
                );
            }
        }
    }
}
