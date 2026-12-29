// SPDX-License-Identifier: CC0-1.0

//! An AWS Backup recovery point of an Amazon EC2 resource IS the artefact Amazon EC2 creates for
//! it, and its ARN is that artefact's own.
//!
//! The rule under test: **for a protected resource whose backup AWS Backup takes by having the
//! service that OWNS the resource create a resource of its own, the recovery point IS that
//! resource — so `RecoveryPointArn` is the artefact's own ARN in the owning service's namespace,
//! every read of the backup reports that one string, the owning service resolves the artefact by
//! it, a caller's own removal of the artefact through that service is refused in the class and the
//! fixed words that service states for a resource another service manages, and deleting the
//! recovery point deletes the artefact.** For the two
//! protected-resource types Amazon EC2 owns, the artefact is the one the backup role's creating
//! action makes: an Amazon EBS volume is backed up by `ec2:CreateSnapshot`, so its recovery point
//! is that snapshot (`arn:<partition>:ec2:<region>::snapshot/snap-<hex>`), and an Amazon EC2
//! instance by `ec2:CreateImage`, so its recovery point is that AMI
//! (`arn:<partition>:ec2:<region>::image/ami-<hex>`) — both in the account-less form Amazon EC2
//! writes for those resource types. A protected resource of a type no other service mints an
//! artefact for keeps AWS Backup's own recovery-point identity, which is the contrast row.
//!
//! Two crates have to agree for that to hold (AWS Backup takes the backup and owns the recovery
//! point, Amazon EC2 holds the volume, the instance and the artefact), so the suite lives here
//! rather than in either crate.
//!
//! The rows differ along what the rule generalises over: WHICH protected resource the backup is
//! taken of (a volume, an instance, and a resource of neither type), the artefact type that
//! earns, and the Region the whole flow runs in.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::backup_event_rule_target_runs_its_backup_task::role;
use crate::query_wire::{authorization, block_of, element, elements, form_encode, opt_element};

/// The account this emulator serves, which every protected resource's ARN names.
pub(crate) const ACCOUNT: &str = "000000000000";

/// The EC2 API version an ec2Query body carries.
const EC2_API_VERSION: &str = "2016-11-15";

/// The AMI a launch below names. `RunInstances` only has to accept it; what the rule is about is
/// the AMI the BACKUP makes, which is a different image.
pub(crate) const LAUNCH_AMI: &str = "ami-0123456789abcdef0";

/// The states a row waits for: the instance it images, and the backup job whose recovery point it
/// reads.
pub(crate) const INSTANCE_RUNNING: &str = "running";
pub(crate) const JOB_COMPLETED: &str = "COMPLETED";

/// How long a wait for a condition may run before the suite calls it a failure. What is waited for
/// is the CONDITION — an instance that is up, a job that has settled — and the deadline is only a
/// safety net so a wait that will never be satisfied still ends. It is far above every clock-owed
/// span involved, so a loaded host cannot decide the outcome, and nothing here is asserted about
/// elapsed time.
pub(crate) const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a condition that is not satisfied yet.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The whole emulator over one engine, exactly as `core/router/src/lib.rs` assembles it for the
/// binary: AWS Backup creates the artefact through the in-process callback, so the Amazon EC2 that
/// holds it has to be the one a client reaches too.
///
/// `pub(crate)` — like the rest of this harness — because the suite about RESTORING and COPYING
/// one of these recovery points drives the same two services over the same wires
/// ([`crate::backup_ec2_restore_and_copy`]), and `tests/all/main.rs` is one crate root: one
/// wiring, reached from both.
pub(crate) fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    router.set_request_authentication(false);
    router
}

/// One AWS Backup call over its restJson1 wire, signed for `region`; answers its status and body.
pub(crate) async fn backup(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("backup.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("backup", region))
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, answered)
}

/// The same call where it must answer 200.
pub(crate) async fn backup_ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let (status, answered) = backup(router, region, method, uri, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Backup {method} {uri}, got {status} with {answered}"
    );
    answered
}

/// One `ec2Query` call in `region`: an `application/x-www-form-urlencoded` POST answered with XML.
/// Answers its status and the answer's text.
pub(crate) async fn ec2(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2", region))
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The same call where it must answer 200.
pub(crate) async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, text) = ec2(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EC2 {action}, got {status} with {text}"
    );
    text
}

/// A string member of a JSON answer, or a panic naming the case and what came back.
pub(crate) fn member(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// The id an artefact ARN of `region` names, for an artefact addressed as
/// `arn:aws:ec2:<region>::<resource_type>/<id prefix>-<hex>` — `None` for an ARN of any other
/// form.
///
/// The hex id widths are Amazon EC2's own: an id is its type's prefix and 8 to 17 LOWER-CASE
/// hexadecimal digits (the short form EC2 issued historically and the long form it issues now),
/// which is what makes this a check of the FORM rather than of one recorded value.
pub(crate) fn artefact_id(
    arn: &str,
    region: &str,
    resource_type: &str,
    id_prefix: &str,
) -> Option<String> {
    let expected_prefix = format!("arn:aws:ec2:{region}::{resource_type}/{id_prefix}-");
    let digits = arn.strip_prefix(&expected_prefix)?;
    let well_formed = (8..=17).contains(&digits.len())
        && digits
            .chars()
            .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit));
    well_formed.then(|| format!("{id_prefix}-{digits}"))
}

/// The error code and message an ec2Query refusal states.
fn ec2_refusal(text: &str) -> (String, String) {
    let error = block_of(text, "Error").unwrap_or(text);
    (
        opt_element(error, "Code").unwrap_or_default(),
        opt_element(error, "Message").unwrap_or_default(),
    )
}

/// Which protected resource a row backs up, and so which artefact its recovery point is.
enum Protected {
    /// An Amazon EBS volume created in `zone`, whose backup is an EBS snapshot.
    Volume { zone: &'static str },
    /// An Amazon EC2 instance, whose backup is an AMI.
    Instance,
    /// A resource of a type no other service mints an artefact for, named by this ARN: its
    /// recovery point keeps AWS Backup's own identity.
    Elsewhere { resource_arn: &'static str },
}

/// One row: the protected resource, the Region it and its backup live in, and the artefact its
/// recovery point must be.
struct Row {
    case: &'static str,
    region: &'static str,
    vault: &'static str,
    protected: Protected,
    /// The resource type the artefact's ARN addresses it under, and the prefix its id carries;
    /// both empty for the row whose point is no artefact of another service.
    resource_type: &'static str,
    id_prefix: &'static str,
    /// The error code and the FIXED sentence Amazon EC2 refuses a caller's own removal of that
    /// artefact with — the class and the wording are the resource type's own, and neither
    /// carries a value from the request.
    refusal_code: &'static str,
    refusal_message: &'static str,
}

/// The service principal AWS Backup assumes the job's role as, which that role's trust policy
/// admits.
pub(crate) const BACKUP_PRINCIPAL: &str = "backup.amazonaws.com";

/// The sentence Amazon EC2 refuses a caller's own removal of a Backup-managed snapshot with, and
/// the one it refuses a Backup-managed AMI's deregistration with. Both are FIXED text: they carry
/// no identifier of the resource the request named.
pub(crate) const MANAGED_SNAPSHOT_REFUSAL: &str =
    "This snapshot is managed by the AWS Backup service and cannot be deleted via EC2 APIs. If you \
     wish to delete this snapshot, please do so via the Backup console.";
pub(crate) const MANAGED_IMAGE_REFUSAL: &str =
    "This image is managed by AWS Backup and cannot be deleted via EC2 APIs. To delete this image, \
     please use the AWS Backup APIs, CLI, or console.";

/// The actions the backup role is granted: the one that creates the recovery point of each
/// protected-resource type this suite backs up, which is what AWS Backup performs the backup under
/// (`AWSBackupServiceRolePolicyForBackup`).
const BACKUP_ROLE_ACTIONS: &[&str] = &["ec2:CreateSnapshot", "ec2:CreateImage", "s3:PutObject"];

/// THE RULE, over the protected-resource types the artefact identity generalises across.
#[tokio::test]
async fn an_ec2_recovery_point_is_the_artefact_ec2_created_for_it() {
    let router = router();
    // The role every backup below is performed under, created where IAM holds it: the ARN is that
    // service's own answer rather than one written out here.
    let role_arn = role(
        &router,
        "ec2-artefact-backup-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;
    let rows = [
        Row {
            case: "an Amazon EBS volume backup",
            region: "us-west-2",
            vault: "ec2-artefact-volumes",
            protected: Protected::Volume { zone: "us-west-2a" },
            resource_type: "snapshot",
            id_prefix: "snap",
            refusal_code: "InvalidParameterValue",
            refusal_message: MANAGED_SNAPSHOT_REFUSAL,
        },
        Row {
            case: "an Amazon EC2 instance backup",
            region: "eu-central-1",
            vault: "ec2-artefact-instances",
            protected: Protected::Instance,
            resource_type: "image",
            id_prefix: "ami",
            refusal_code: "AuthFailure",
            refusal_message: MANAGED_IMAGE_REFUSAL,
        },
        Row {
            case: "a protected resource Amazon EC2 does not own",
            region: "us-west-2",
            vault: "ec2-artefact-elsewhere",
            protected: Protected::Elsewhere {
                resource_arn: "arn:aws:s3:::ec2-artefact-contrast-bucket",
            },
            resource_type: "",
            id_prefix: "",
            refusal_code: "",
            refusal_message: "",
        },
    ];

    for row in &rows {
        let case = row.case;
        let region = row.region;
        // The protected resource itself, created in the service that owns it.
        let (resource_arn, launch_image) = match &row.protected {
            Protected::Volume { zone } => {
                let created = ec2_ok(
                    &router,
                    case,
                    region,
                    "CreateVolume",
                    &[
                        ("AvailabilityZone", zone),
                        ("VolumeType", "gp3"),
                        ("Size", "4"),
                    ],
                )
                .await;
                let volume_id = element(&created, "volumeId");
                (
                    format!("arn:aws:ec2:{region}:{ACCOUNT}:volume/{volume_id}"),
                    None,
                )
            }
            Protected::Instance => {
                let launched = ec2_ok(
                    &router,
                    case,
                    region,
                    "RunInstances",
                    &[
                        ("ImageId", LAUNCH_AMI),
                        ("InstanceType", "t3.micro"),
                        ("MinCount", "1"),
                        ("MaxCount", "1"),
                    ],
                )
                .await;
                let instance_id = element(&launched, "instanceId");
                // "Creates an Amazon EBS-backed AMI from an Amazon EBS-backed instance that is
                // either running or stopped" (`CreateImage`), so the backup is taken once the
                // instance is up — the CONDITION, looked for in a loop.
                await_instance_running(&router, case, region, &instance_id).await;
                (
                    format!("arn:aws:ec2:{region}:{ACCOUNT}:instance/{instance_id}"),
                    Some(LAUNCH_AMI.to_string()),
                )
            }
            Protected::Elsewhere { resource_arn } => ((*resource_arn).to_string(), None),
        };

        // The vault the backup lands in, and the backup itself.
        backup_ok(
            &router,
            case,
            region,
            "PUT",
            &format!("/backup-vaults/{}", row.vault),
            Some(json!({})),
        )
        .await;
        let started = backup_ok(
            &router,
            case,
            region,
            "PUT",
            "/backup-jobs",
            Some(json!({
                "BackupVaultName": row.vault,
                "ResourceArn": &resource_arn,
                "IamRoleArn": &role_arn,
            })),
        )
        .await;
        let job_id = member(case, &started, "/BackupJobId");
        let answered_arn = member(case, &started, "/RecoveryPointArn");

        // The job settles, and the recovery point it reports is the one the start answered with:
        // every read of one backup names one string.
        let settled = await_job_completed(&router, case, region, &job_id).await;
        let read_arn = member(case, &settled, "/RecoveryPointArn");
        assert_eq!(
            read_arn, answered_arn,
            "case {case:?}: DescribeBackupJob must report the recovery point the start answered \
             with, got {read_arn:?}"
        );

        if let Protected::Elsewhere { .. } = row.protected {
            // The contrast row: a protected resource no other service mints an artefact for keeps
            // AWS Backup's own recovery-point identity.
            let expected_prefix = format!("arn:aws:backup:{region}:{ACCOUNT}:recovery-point:");
            assert!(
                read_arn.starts_with(&expected_prefix),
                "case {case:?}: expected a recovery point of AWS Backup's own, named \
                 {expected_prefix}<id>, got {read_arn:?}"
            );
            assert!(
                artefact_id(&read_arn, region, "snapshot", "snap").is_none()
                    && artefact_id(&read_arn, region, "image", "ami").is_none(),
                "case {case:?}: expected no Amazon EC2 artefact to be named, got {read_arn:?}"
            );
            continue;
        }

        {
            // The identity itself: the ARN names an artefact of Amazon EC2, in the account-less
            // form that service writes for the resource type, and that service resolves it.
            let artefact = artefact_id(&read_arn, region, row.resource_type, row.id_prefix)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the recovery point must be an EC2 {} named \
                         arn:aws:ec2:{region}::{}/{}-<8-17 hex>, got {read_arn:?}",
                        row.resource_type, row.resource_type, row.id_prefix
                    )
                });

            // Every other read of the backup reports that same string.
            let listed = backup_ok(
                &router,
                case,
                region,
                "GET",
                &format!("/backup-vaults/{}/recovery-points/", row.vault),
                None,
            )
            .await;
            let held: Vec<String> = listed["RecoveryPoints"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .filter_map(|point| {
                    point
                        .get("RecoveryPointArn")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .collect();
            assert!(
                held.contains(&read_arn),
                "case {case:?}: the vault's recovery points must name {read_arn:?}, got {held:?}"
            );
            let described = backup_ok(
                &router,
                case,
                region,
                "GET",
                &format!(
                    "/backup-vaults/{}/recovery-points/{}",
                    row.vault,
                    form_encode(&read_arn)
                ),
                None,
            )
            .await;
            assert_eq!(
                member(case, &described, "/RecoveryPointArn"),
                read_arn,
                "case {case:?}: the read of the recovery point must report its own ARN, got \
                 {described}"
            );

            // Amazon EC2 holds the artefact, and reports it as a resource of its own.
            assert!(
                ec2_holds_artefact(&router, region, row.id_prefix, &artefact).await,
                "case {case:?}: Amazon EC2 must report {artefact:?} as a resource it holds"
            );
            // An AMI a backup made is not the image the instance was launched from.
            if let Some(launch_image) = &launch_image {
                assert_ne!(
                    &artefact, launch_image,
                    "case {case:?}: the AMI the backup made must not be the instance's launch AMI"
                );
            }

            // A caller's own removal of the artefact through Amazon EC2 is refused in the class
            // that resource type's refusal carries, with the FIXED sentence AWS states for it:
            // the protection the vault's recovery points are kept under would be nothing if the
            // artefact behind one could be removed there instead.
            let (refused_status, refused_text) =
                remove_artefact(&router, region, row.id_prefix, &artefact).await;
            let (code, message) = ec2_refusal(&refused_text);
            assert_eq!(
                (refused_status, code.as_str()),
                (400, row.refusal_code),
                "case {case:?}: removing {artefact:?} through Amazon EC2 must be refused, got \
                 {refused_status} with {refused_text}"
            );
            assert_eq!(
                message, row.refusal_message,
                "case {case:?}: the refusal must state the sentence AWS states for a \
                 Backup-managed artefact, got {message:?}"
            );
            // That sentence states nothing of the request: it names no resource id at all.
            assert!(
                !message.contains(&artefact),
                "case {case:?}: the refusal must name no resource id, got {message:?}"
            );

            // And deleting the recovery point deletes the artefact, the two being one resource.
            backup_ok(
                &router,
                case,
                region,
                "DELETE",
                &format!(
                    "/backup-vaults/{}/recovery-points/{}",
                    row.vault,
                    form_encode(&read_arn)
                ),
                None,
            )
            .await;
            assert!(
                !ec2_holds_artefact(&router, region, row.id_prefix, &artefact).await,
                "case {case:?}: Amazon EC2 must hold {artefact:?} no more once the recovery point \
                 it was is deleted"
            );
        }
    }
}

/// Whether Amazon EC2 reports the artefact `artefact` as a resource it holds, asked through the
/// read of the resource type the id names.
///
/// A read of a resource the account no longer holds is REFUSED rather than answered empty, and an
/// answer that names it is that resource being there, so both endings are this one reading.
pub(crate) async fn ec2_holds_artefact(
    router: &MultiServiceRouter,
    region: &str,
    id_prefix: &str,
    artefact: &str,
) -> bool {
    let (action, parameter, reported) = if id_prefix == "snap" {
        ("DescribeSnapshots", "SnapshotId.1", "snapshotId")
    } else {
        ("DescribeImages", "ImageId.1", "imageId")
    };
    let (status, text) = ec2(router, region, action, &[(parameter, artefact)]).await;
    status == 200
        && elements(&text, reported)
            .iter()
            .any(|element| element == artefact)
}

/// Remove the artefact `artefact` through Amazon EC2's own API — the call this rule refuses for a
/// managed artefact — and answer what that call came to.
async fn remove_artefact(
    router: &MultiServiceRouter,
    region: &str,
    id_prefix: &str,
    artefact: &str,
) -> (u16, String) {
    if id_prefix == "snap" {
        ec2(router, region, "DeleteSnapshot", &[("SnapshotId", artefact)]).await
    } else {
        ec2(router, region, "DeregisterImage", &[("ImageId", artefact)]).await
    }
}

/// Look at the instance `instance_id` until Amazon EC2 reports it running, or until the deadline
/// passes: the CONDITION is what the wait ends on.
pub(crate) async fn await_instance_running(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    instance_id: &str,
) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            case,
            region,
            "DescribeInstances",
            &[("InstanceId.1", instance_id)],
        )
        .await;
        let state = block_of(&described, "instanceState").unwrap_or_default();
        if elements(state, "name")
            .iter()
            .any(|name| name == INSTANCE_RUNNING)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the instance {instance_id} must come up, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the backup job `job_id` until AWS Backup reports it completed, and answer that read.
pub(crate) async fn await_job_completed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    job_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = backup_ok(
            router,
            case,
            region,
            "GET",
            &format!("/backup-jobs/{job_id}"),
            None,
        )
        .await;
        if read.get("State").and_then(Value::as_str) == Some(JOB_COMPLETED) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the backup job {job_id} must settle completed, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
