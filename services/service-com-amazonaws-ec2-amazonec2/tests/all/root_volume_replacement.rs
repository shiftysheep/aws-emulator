// SPDX-License-Identifier: CC0-1.0

//! What a ROOT VOLUME REPLACEMENT TASK actually does to the instance it was created for, end
//! to end over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rules under test:
//!
//! 1. THE TASK REPLACES THE ROOT VOLUME: "replaces the EBS-backed root volume for a running
//!    instance with a new volume that is restored to the original root volume's launch state,
//!    that is restored to a specific snapshot taken from the original root volume, that is
//!    restored from an AMI …, or that is replaced by a specified volume"
//!    (`CreateReplaceRootVolumeTask`) — so after the task the instance holds a DIFFERENT volume
//!    at its root device, and "indicates whether the original root volume is to be deleted
//!    after the root volume replacement task completes" (`DeleteReplacedRootVolume`) decides
//!    what becomes of the one it replaced: kept, detached and `available`, or deleted. An
//!    instance whose root volume was restored from an AMI reports that AMI as its own.
//! 2. THE AMI MUST FIT THE INSTANCE: a replacement is "restored from an AMI that has the same
//!    key characteristics as that of the instance", and an instance runs the machine code its
//!    root volume holds — "specify an instance type and an AMI that have matching
//!    architectures" — so an `ImageId` built for another processor architecture is REFUSED and
//!    the instance keeps the root volume it has.
//! 3. THE CATALOG OFFERS MORE THAN ONE BUILD OF A RELEASE LINE, so a client resolving a
//!    published family by its name pattern has builds to choose between — which is what the
//!    replacement above restores from.
//! 4. THE PROFILE SWAP ACTS ON AN ACTIVE ASSOCIATION: "replaces an IAM instance profile for
//!    the specified RUNNING instance" (`ReplaceIamInstanceProfileAssociation`), so an
//!    association whose instance has been stopped is not the instance's active association and
//!    the swap is refused.
//!
//! The rows span what rule 1 generalises over — which source the replacement is restored from
//! (the launch state, another AMI, a volume the caller prepared) and whether the original is
//! deleted — so no row is the specification. Nothing here sleeps for a span: every wait polls
//! for the CONDITION it is about, bounded only by the harness's generous deadline.

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    POLL_INTERVAL, element, elements, error_code, error_message, filters, indexed, poll_deadline,
    poll_until_instance_state,
};
use super::wire::{child, child_text, document};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The published name pattern a client resolves this suite's launch AMI by: one release line
/// of Amazon Linux 2023, in the architecture the launch's instance type runs.
const AL2023_PATTERN: &str = "al2023-ami-2023.*-kernel-6.1-x86_64";

/// The same family in the OTHER architecture the catalog publishes, for the row that asks for
/// a replacement the instance could not boot.
const AL2023_ARM64_PATTERN: &str = "al2023-ami-2023.*-kernel-6.1-arm64";

/// EC2's code for a member whose value the service will not accept.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for an action the resource's current state does not admit.
const INCORRECT_STATE: &str = "IncorrectState";

/// EC2's code for a volume id the account holds no volume for.
const VOLUME_NOT_FOUND: &str = "InvalidVolume.NotFound";

/// The `VolumeState` a volume attached to nothing reports.
const AVAILABLE: &str = "available";

/// A KMS key reference of the key-ARN form `KmsKeyId` publishes, which one launch encrypts its
/// root device under: what the replacement of that volume has to keep. No AWS KMS is mounted
/// beside this service here, so what a volume reports is the reference it was created with,
/// which is what this rule is about — WHICH key travels with the replacement.
const ROOT_KEY: &str = "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call signed for this suite's Region.
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that must be served, answering its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status} with body {body}"
    );
    body
}

/// The AMIs the catalog publishes under `pattern`, newest build first.
async fn published_builds(
    router: &MultiServiceRouter,
    case: &str,
    pattern: &str,
) -> Vec<(String, String)> {
    let mut params = filters(&[("name", &[pattern]), ("state", &[AVAILABLE])]);
    params.extend(indexed("Owner", &["amazon"]));
    let body = ok(router, case, "DescribeImages", &params).await;
    let parsed = document(case, &body);
    let mut builds: Vec<(String, String)> = parsed
        .descendants()
        .filter(|node| node.is_element() && child(*node, "imageId").is_some())
        .map(|node| {
            (
                child_text(node, "creationDate").unwrap_or_default(),
                child_text(node, "imageId").unwrap_or_default(),
            )
        })
        .collect();
    builds.sort();
    builds.reverse();
    builds
}

/// Launch one instance from `image_id`, wait for it to reach `running` — a replacement is only
/// started for a running instance — and answer its id.
async fn running_instance(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let mut params = vec![
        p("ImageId", image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
    ];
    params.extend(
        super::ec2_query::launch_type_for_image(router, REGION, case, image_id).await,
    );
    let launched = ok(router, case, "RunInstances", &params).await;
    let instance_id = element(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {launched}"));
    poll_until_instance_state(case, router, REGION, &instance_id, "running").await;
    instance_id
}

/// The `(root device name, volume id)` the instance `instance_id` holds its root volume at.
async fn root_volume(router: &MultiServiceRouter, case: &str, instance_id: &str) -> (String, String) {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    let parsed = document(case, &body);
    let device_name = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "rootDeviceName")
        .and_then(|node| node.text())
        .unwrap_or_default()
        .to_string();
    let volume_id = parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .find(|node| child_text(*node, "deviceName").as_deref() == Some(device_name.as_str()))
        .and_then(|node| child(node, "ebs"))
        .and_then(|ebs| child_text(ebs, "volumeId"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: a running instance holds a root volume: {body}")
        });
    (device_name, volume_id)
}

/// Look again until the instance's root volume is no longer `original`, and answer the volume
/// that took its place: what is waited on is the SWAP, never a span of time.
async fn replaced_root_volume(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    original: &str,
) -> String {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let (_, volume_id) = root_volume(router, case, instance_id).await;
        if volume_id != original {
            return volume_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the task never replaced the root volume, it is still {original}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the volume `volume_id` reports `wanted`, and answer its report.
async fn volume_in_state(
    router: &MultiServiceRouter,
    case: &str,
    volume_id: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let body = ok(
            router,
            case,
            "DescribeVolumes",
            &indexed("VolumeId", &[volume_id]),
        )
        .await;
        if element(&body, "status").as_deref() == Some(wanted) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {volume_id} never reached {wanted:?}, last read {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE 1: the task swaps the root volume, and what becomes of the original is what the
/// request asked for.
#[tokio::test]
async fn the_task_replaces_the_root_volume_and_keeps_or_deletes_the_original() {
    // (case, whether the original is deleted, whether the replacement restores another AMI)
    let rows = [
        ("a restore to the launch state, keeping the original", false, false),
        ("a restore to the launch state, deleting the original", true, false),
        ("a restore from another build of the same family", false, true),
    ];

    for (case, delete_original, from_another_image) in rows {
        let (router, _engine) = super::ec2_query::emulator();
        let builds = published_builds(&router, case, AL2023_PATTERN).await;
        assert!(
            builds.len() >= 2,
            "case {case:?}: the catalog must publish more than one build of the line, got \
             {builds:?}"
        );
        let (_, launch_image) = builds[0].clone();
        let (_, other_image) = builds[1].clone();

        let instance_id = running_instance(&router, case, &launch_image).await;
        let (device_name, original) = root_volume(&router, case, &instance_id).await;

        let mut params = vec![p("InstanceId", &instance_id)];
        if delete_original {
            params.push(p("DeleteReplacedRootVolume", "true"));
        }
        if from_another_image {
            params.push(p("ImageId", &other_image));
        }
        let started = ok(&router, case, "CreateReplaceRootVolumeTask", &params).await;
        let task_id = element(&started, "replaceRootVolumeTaskId")
            .unwrap_or_else(|| panic!("case {case:?}: the task must be minted: {started}"));
        // "The ID of the snapshot used to create the replacement root volume" and "the ID of
        // the AMI used to create the replacement root volume": every form that creates a
        // volume from one records what it restored.
        assert!(
            element(&started, "snapshotId").is_some(),
            "case {case:?}: the task records the snapshot it restores: {started}"
        );
        assert_eq!(
            element(&started, "imageId").as_deref(),
            from_another_image.then_some(other_image.as_str()),
            "case {case:?}: the task records the AMI the request named: {started}"
        );
        // The same task, read back where a client reads it.
        let reported = ok(
            &router,
            case,
            "DescribeReplaceRootVolumeTasks",
            &indexed("ReplaceRootVolumeTaskId", &[&task_id]),
        )
        .await;
        assert_eq!(
            element(&reported, "snapshotId"),
            element(&started, "snapshotId"),
            "case {case:?}: the read reports the same source: {reported}"
        );

        let replacement = replaced_root_volume(&router, case, &instance_id, &original).await;
        assert_ne!(
            replacement, original,
            "case {case:?}: the instance must hold a new volume at {device_name}"
        );
        let (_, still) = root_volume(&router, case, &instance_id).await;
        assert_eq!(
            still, replacement,
            "case {case:?}: the swap is made once and stands, got {still}"
        );

        if delete_original {
            let (status, body) = op(
                &router,
                "DescribeVolumes",
                &indexed("VolumeId", &[original.as_str()]),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: the original must be gone, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                VOLUME_NOT_FOUND,
                "case {case:?}: expected {VOLUME_NOT_FOUND}, got {body}"
            );
        } else {
            // "With DeleteReplacedRootVolume=false the original survives, detached": a volume
            // attached to nothing is `available`.
            let body = volume_in_state(&router, case, &original, AVAILABLE).await;
            assert!(
                elements(&body, "instanceId").is_empty(),
                "case {case:?}: the original must hold no attachment any more, got {body}"
            );
        }

        if from_another_image {
            let body = ok(
                &router,
                case,
                "DescribeInstances",
                &indexed("InstanceId", &[&instance_id]),
            )
            .await;
            assert_eq!(
                element(&body, "imageId").as_deref(),
                Some(other_image.as_str()),
                "case {case:?}: the instance runs the AMI its root volume was restored from, \
                 got {body}"
            );
        }
    }
}

/// RULE 1, on the volume's own posture: a replacement restored to the launch state carries the
/// encryption state and key of the volume it replaces — a root volume cannot lose its
/// encryption to being replaced.
#[tokio::test]
async fn a_replacement_keeps_the_encryption_of_the_volume_it_replaces() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "an encrypted root volume restored to its launch state";
    let builds = published_builds(&router, case, AL2023_PATTERN).await;
    let (_, launch_image) = builds
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish a build to launch"));
    let described_image = ok(
        &router,
        case,
        "DescribeImages",
        &indexed("ImageId", &[&launch_image]),
    )
    .await;
    let root_device_name = element(&described_image, "rootDeviceName")
        .unwrap_or_else(|| panic!("case {case:?}: the AMI publishes its root device"));

    // The launch encrypts the root device under a key of its own, which is the posture the
    // replacement has to keep.
    let mut params = vec![
        p("ImageId", &launch_image),
        p("MinCount", "1"),
        p("MaxCount", "1"),
        p("BlockDeviceMapping.1.DeviceName", &root_device_name),
        p("BlockDeviceMapping.1.Ebs.Encrypted", "true"),
        p("BlockDeviceMapping.1.Ebs.KmsKeyId", ROOT_KEY),
    ];
    params.extend(
        super::ec2_query::launch_type_for_image(&router, REGION, case, &launch_image).await,
    );
    let launched = ok(&router, case, "RunInstances", &params).await;
    let instance_id = element(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {launched}"));
    poll_until_instance_state(case, &router, REGION, &instance_id, "running").await;
    let (_, original) = root_volume(&router, case, &instance_id).await;

    ok(
        &router,
        case,
        "CreateReplaceRootVolumeTask",
        &[p("InstanceId", &instance_id)],
    )
    .await;
    let replacement = replaced_root_volume(&router, case, &instance_id, &original).await;
    let body = ok(
        &router,
        case,
        "DescribeVolumes",
        &indexed("VolumeId", &[&replacement]),
    )
    .await;
    assert_eq!(
        element(&body, "encrypted").as_deref(),
        Some("true"),
        "case {case:?}: the replacement must be encrypted as the original was, got {body}"
    );
    assert_eq!(
        element(&body, "kmsKeyId").as_deref(),
        Some(ROOT_KEY),
        "case {case:?}: the replacement must stay under the original's key, got {body}"
    );
}

/// RULE 1, the fourth form: a replacement BY a volume the caller prepared attaches THAT
/// volume.
#[tokio::test]
async fn a_replacement_by_a_prepared_volume_attaches_that_volume() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a replacement by a prepared volume";
    let builds = published_builds(&router, case, AL2023_PATTERN).await;
    let (_, launch_image) = builds
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish a build to launch"));

    let instance_id = running_instance(&router, case, &launch_image).await;
    let (_, original) = root_volume(&router, case, &instance_id).await;
    let original_report = ok(
        &router,
        case,
        "DescribeVolumes",
        &indexed("VolumeId", &[&original]),
    )
    .await;
    let size = element(&original_report, "size")
        .unwrap_or_else(|| panic!("case {case:?}: the original reports its size"));
    let zone = element(&original_report, "availabilityZone")
        .unwrap_or_else(|| panic!("case {case:?}: the original reports its zone"));

    let prepared = ok(
        &router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", &zone), p("Size", &size)],
    )
    .await;
    let prepared = element(&prepared, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the prepared volume must be minted"));
    // "The specified volume must be … in the `available` state": the volume the task is given
    // is one the clock has already brought up.
    volume_in_state(&router, case, &prepared, AVAILABLE).await;

    ok(
        &router,
        case,
        "CreateReplaceRootVolumeTask",
        &[
            p("InstanceId", &instance_id),
            p("VolumeId", &prepared),
            // "Valid range: 100 - 300 MiB/s" (`VolumeInitializationRate`).
            p("VolumeInitializationRate", "100"),
        ],
    )
    .await;

    let replacement = replaced_root_volume(&router, case, &instance_id, &original).await;
    assert_eq!(
        replacement, prepared,
        "case {case:?}: the instance must hold the volume the request named"
    );
}

/// RULE 2: an AMI of another architecture is refused, and the instance keeps its root volume.
#[tokio::test]
async fn a_replacement_from_an_image_of_another_architecture_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "an AMI built for another architecture";
    let builds = published_builds(&router, case, AL2023_PATTERN).await;
    let (_, launch_image) = builds
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish a build to launch"));
    let foreign = published_builds(&router, case, AL2023_ARM64_PATTERN).await;
    let (_, foreign_image) = foreign
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog publishes the other architecture"));

    let instance_id = running_instance(&router, case, &launch_image).await;
    let (_, original) = root_volume(&router, case, &instance_id).await;
    let described_instance = ok(
        &router,
        case,
        "DescribeInstances",
        &indexed("InstanceId", &[&instance_id]),
    )
    .await;
    let foreign_described = ok(
        &router,
        case,
        "DescribeImages",
        &indexed("ImageId", &[&foreign_image]),
    )
    .await;

    let (status, body) = op(
        &router,
        "CreateReplaceRootVolumeTask",
        &[p("InstanceId", &instance_id), p("ImageId", &foreign_image)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the replacement must be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
    );
    // THE WHOLE SENTENCE, spelled out here rather than taken from the service crate, so a
    // wrong text in the implementation cannot make this suite pass. It is Amazon EC2's own
    // recorded wording for an AMI whose architecture an instance type does not run — the text
    // a launch of such a pair is refused with, which Auto Scaling relays verbatim for a launch
    // template carrying one — with the two architectures read off the AMI and the instance
    // rather than written here.
    let image_architecture = element(&foreign_described, "architecture")
        .unwrap_or_else(|| panic!("case {case:?}: the AMI publishes its architecture"));
    let instance_architecture = element(&described_instance, "architecture")
        .unwrap_or_else(|| panic!("case {case:?}: the instance publishes its architecture"));
    assert_eq!(
        error_message(&body),
        format!(
            "The architecture '{instance_architecture}' of the specified instance type does \
             not match the architecture '{image_architecture}' of the specified AMI. Specify \
             an instance type and an AMI that have matching architectures, and try again. You \
             can use 'describe-instance-types' or 'describe-images' to discover the \
             architecture of the instance type or AMI."
        ),
        "case {case:?}: EC2 states the architecture disagreement in its own words, got {body}"
    );
    // Nothing was started, so the instance keeps the root volume it has.
    let tasks = ok(
        &router,
        case,
        "DescribeReplaceRootVolumeTasks",
        &[("MaxResults".to_string(), "50".to_string())],
    )
    .await;
    assert!(
        elements(&tasks, "replaceRootVolumeTaskId").is_empty(),
        "case {case:?}: a refused request starts no task, got {tasks}"
    );
    let (_, still) = root_volume(&router, case, &instance_id).await;
    assert_eq!(
        still, original,
        "case {case:?}: the instance keeps its root volume"
    );
}

/// RULE 3: the catalog publishes more than one build of a release line, each with its own
/// creation date, so a client can pick the newest of several.
#[tokio::test]
async fn the_catalog_publishes_more_than_one_build_of_a_published_release_line() {
    let (router, _engine) = super::ec2_query::emulator();

    for pattern in [AL2023_PATTERN, AL2023_ARM64_PATTERN] {
        let case = format!("the builds published under {pattern}");
        let builds = published_builds(&router, &case, pattern).await;
        assert!(
            builds.len() >= 2,
            "case {case:?}: a client resolving this family must have builds to choose between, \
             got {builds:?}"
        );
        let dates: Vec<String> = builds.iter().map(|(date, _)| date.clone()).collect();
        let mut unique = dates.clone();
        unique.dedup();
        assert_eq!(
            unique, dates,
            "case {case:?}: each build carries its own creation date, got {builds:?}"
        );
        let ids: Vec<String> = builds.iter().map(|(_, id)| id.clone()).collect();
        let mut unique_ids = ids.clone();
        unique_ids.sort();
        unique_ids.dedup();
        assert_eq!(
            unique_ids.len(),
            ids.len(),
            "case {case:?}: each build is an AMI of its own, got {builds:?}"
        );
    }
}

/// RULE 4: the profile swap is refused over an association whose instance has been stopped.
#[tokio::test]
async fn a_profile_swap_over_a_stopped_instance_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a stopped instance";
    let builds = published_builds(&router, case, AL2023_PATTERN).await;
    let (_, launch_image) = builds
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish a build to launch"));
    let instance_id = running_instance(&router, case, &launch_image).await;

    let associated = ok(
        &router,
        case,
        "AssociateIamInstanceProfile",
        &[
            p("InstanceId", &instance_id),
            p("IamInstanceProfile.Name", "app-profile"),
        ],
    )
    .await;
    let association_id = element(&associated, "associationId")
        .unwrap_or_else(|| panic!("case {case:?}: the association must be minted: {associated}"));

    ok(
        &router,
        case,
        "StopInstances",
        &indexed("InstanceId", &[&instance_id]),
    )
    .await;
    poll_until_instance_state(case, &router, REGION, &instance_id, "stopped").await;

    let (status, body) = op(
        &router,
        "ReplaceIamInstanceProfileAssociation",
        &[
            p("AssociationId", &association_id),
            p("IamInstanceProfile.Name", "replacement-profile"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the swap must be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INCORRECT_STATE,
        "case {case:?}: expected {INCORRECT_STATE}, got {body}"
    );
    assert_eq!(
        error_message(&body),
        format!("The association {association_id} is not the active association"),
        "case {case:?}: EC2 names the association the request asked about, got {body}"
    );
    // And the association the instance holds is untouched.
    let held = ok(
        &router,
        case,
        "DescribeIamInstanceProfileAssociations",
        &indexed("AssociationId", &[&association_id]),
    )
    .await;
    assert!(
        element(&held, "arn")
            .unwrap_or_default()
            .ends_with("app-profile"),
        "case {case:?}: the refused swap leaves the profile as it was, got {held}"
    );
}
