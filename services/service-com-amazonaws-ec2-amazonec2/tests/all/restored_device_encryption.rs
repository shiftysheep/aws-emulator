// SPDX-License-Identifier: CC0-1.0

//! The encryption an Amazon EBS device RESTORED FROM A SNAPSHOT carries, end to end over the
//! wire the service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness).
//!
//! The rules under test:
//!
//! 1. A VOLUME RESTORED FROM A SNAPSHOT TAKES THAT SNAPSHOT'S ENCRYPTION STATE, ITS KEY AND
//!    ITS SIZE — "volumes that are created from encrypted snapshots are also automatically
//!    encrypted" (`CreateSnapshot`), the key such a volume is encrypted under is the
//!    snapshot's unless the request names another (`Volume$KmsKeyId` is "the ARN of the KMS
//!    key that was used to protect the volume encryption key for the volume", `Snapshot`'s
//!    the same of its parent volume), and "if you create a volume from a snapshot and you
//!    don't specify a volume size, the default is the snapshot size"
//!    (`CreateVolumeRequest$Size`). The rule is about RESTORING, not about one operation, so
//!    every path that creates a volume from a snapshot answers the same way: a caller's own
//!    `CreateVolume` and the volumes a LAUNCH creates for the devices its block device mapping
//!    names. A mapping may only RAISE the state ("in no case can you remove encryption from an
//!    encrypted volume", `EbsBlockDevice$Encrypted`).
//! 2. A RESTORE RESOLVES EVERY SNAPSHOT THE ACCOUNT CAN SEE — "the snapshots available to you
//!    include public snapshots, private snapshots that you own …" and "all Amazon Web Services
//!    accounts have create volume permissions" for a public one (`DescribeSnapshots`) — so the
//!    snapshot a published AMI restores its root device from is one a volume can be cut from,
//!    while an id naming no visible snapshot is still refused.
//! 3. A COPY KEEPS EACH SNAPSHOT'S OWN ENCRYPTION STATE AND KEY: "the encryption outcome …
//!    depends on the Amazon EBS encryption by default setting for the destination Region, the
//!    encryption status of the source snapshot, and the encryption parameters you specify in
//!    the request" is a rule about EACH snapshot and ITS OWN source, so an AMI whose devices
//!    differ in that state copies to one whose devices differ the same way; `Encrypted` may
//!    only raise an unencrypted device ("you can encrypt a copy of an unencrypted snapshot,
//!    but you cannot create an unencrypted copy of an encrypted snapshot") and `KmsKeyId`
//!    names the key the copy's snapshots are then encrypted under.
//!
//! The rows span what each rule generalises over: whether the source snapshot is encrypted,
//! whether it names a key, what the restoring mapping says about encryption, which size the
//! snapshot carries, which path creates the volume, and — for the copy — which pair of
//! encryption parameters the request names. No row is the specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::ops::types::{BlockDeviceMapping, EbsBlockDevice};
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};

use super::ec2_query::{element, elements, error_code, indexed};
use super::wire::{child, child_text, document};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// A KMS key reference of the key-ARN form `KmsKeyId` publishes, standing for a customer
/// managed key a snapshot is protected under. No AWS KMS is mounted beside this service here,
/// so what a volume reports is the reference it was created with — which is all these rules
/// are about: WHICH key travels with the restore.
const KEY_A: &str = "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// A second such key, for the copy that names a key of its own.
const KEY_B: &str = "arn:aws:kms:us-west-2:000000000000:key/90abcdef-1234-56ab-78cd-90ef12345678";

/// A device that is not the AMI's root one, so a launch row restores a snapshot at a device of
/// its own rather than at the one the instance boots from.
const DATA_DEVICE: &str = "/dev/sdf";

/// A well-formed snapshot id of the issued form that no snapshot of this account carries: the
/// id a restore cannot resolve.
const ABSENT_SNAPSHOT: &str = "snap-0000000000000dead";

/// EC2's code for a restore whose source snapshot resolves to nothing.
const SNAPSHOT_NOT_FOUND: &str = "InvalidSnapshot.NotFound";

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call signed for this suite's Region.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that must be served, answering its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[(String, String)]) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status} with body {body}"
    );
    body
}

/// The zone every volume and instance here is created in.
fn zone() -> String {
    format!("{REGION}a")
}

/// A snapshot of this account, taken of a volume created with `encrypted` and `key`: the
/// snapshot a row restores from. "Snapshots that are taken from encrypted volumes are
/// automatically encrypted", so the snapshot carries the volume's own posture.
async fn snapshot_of(
    router: &MultiServiceRouter,
    case: &str,
    size: i32,
    encrypted: Option<bool>,
    key: Option<&str>,
) -> String {
    let mut params = vec![
        p("AvailabilityZone", zone()),
        p("Size", size.to_string()),
    ];
    if let Some(encrypted) = encrypted {
        params.push(p("Encrypted", encrypted.to_string()));
    }
    if let Some(key) = key {
        params.push(p("KmsKeyId", key));
    }
    let created = ok(router, case, "CreateVolume", &params).await;
    let volume_id = element(&created, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint a volume: {created}"));
    let taken = ok(
        router,
        case,
        "CreateSnapshot",
        &[p("VolumeId", &volume_id)],
    )
    .await;
    let snapshot_id = element(&taken, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: the snapshot must be minted: {taken}"));
    // The posture the restore is then expected to carry is the snapshot's own, so it is
    // asserted here rather than assumed.
    assert_eq!(
        element(&taken, "encrypted").as_deref(),
        Some(encrypted.unwrap_or(false).to_string().as_str()),
        "case {case:?}: the snapshot must carry the volume's encryption state: {taken}"
    );
    assert_eq!(
        element(&taken, "kmsKeyId").as_deref(),
        key,
        "case {case:?}: the snapshot must carry the volume's key: {taken}"
    );
    snapshot_id
}

/// The `(encrypted, kmsKeyId, size)` a described volume reports.
fn reported(body: &str) -> (Option<String>, Option<String>, Option<String>) {
    (
        element(body, "encrypted"),
        element(body, "kmsKeyId"),
        element(body, "size"),
    )
}

/// The volume `volume_id` as `DescribeVolumes` reports it.
async fn described_volume(router: &MultiServiceRouter, case: &str, volume_id: &str) -> String {
    ok(
        router,
        case,
        "DescribeVolumes",
        &indexed("VolumeId", &[volume_id]),
    )
    .await
}

/// One row of the restore table.
struct RestoreRow {
    /// How the case is named in an assertion.
    case: &'static str,
    /// The size the source snapshot carries, in GiB.
    size: i32,
    /// Whether the source snapshot is encrypted, and under which key.
    snapshot_encrypted: Option<bool>,
    snapshot_key: Option<&'static str>,
    /// What the RESTORING request says about encryption, which may only raise the state.
    requested_encrypted: Option<bool>,
    /// The state and key the restored volume must then report.
    expected_encrypted: bool,
    expected_key: Option<&'static str>,
}

/// The rows: every combination of a snapshot's own posture and what the restore asks for that
/// the rule generalises over.
const RESTORE_ROWS: &[RestoreRow] = &[
    RestoreRow {
        case: "an unencrypted snapshot restored as it stands",
        size: 1,
        snapshot_encrypted: None,
        snapshot_key: None,
        requested_encrypted: None,
        expected_encrypted: false,
        expected_key: None,
    },
    RestoreRow {
        case: "an unencrypted snapshot restored with encryption asked for",
        size: 1,
        snapshot_encrypted: None,
        snapshot_key: None,
        requested_encrypted: Some(true),
        expected_encrypted: true,
        expected_key: None,
    },
    RestoreRow {
        case: "a snapshot encrypted under a customer key",
        size: 4,
        snapshot_encrypted: Some(true),
        snapshot_key: Some(KEY_A),
        requested_encrypted: None,
        expected_encrypted: true,
        expected_key: Some(KEY_A),
    },
    RestoreRow {
        case: "a snapshot encrypted under a customer key, with encryption also asked for",
        size: 4,
        snapshot_encrypted: Some(true),
        snapshot_key: Some(KEY_A),
        requested_encrypted: Some(true),
        expected_encrypted: true,
        expected_key: Some(KEY_A),
    },
    RestoreRow {
        case: "an encrypted snapshot that names no key of its own",
        size: 2,
        snapshot_encrypted: Some(true),
        snapshot_key: None,
        requested_encrypted: None,
        expected_encrypted: true,
        expected_key: None,
    },
];

/// RULE 1: every path that creates a volume from a snapshot reports that snapshot's
/// encryption state, its key and its size.
#[tokio::test]
async fn every_restore_path_takes_the_snapshots_encryption_state_key_and_size() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in RESTORE_ROWS {
        let snapshot_id = snapshot_of(
            &router,
            row.case,
            row.size,
            row.snapshot_encrypted,
            row.snapshot_key,
        )
        .await;

        // The caller's own create.
        let case = format!("{} through CreateVolume", row.case);
        let mut params: Params = vec![
            p("AvailabilityZone", zone()),
            p("SnapshotId", &snapshot_id),
        ];
        if let Some(encrypted) = row.requested_encrypted {
            params.push(p("Encrypted", encrypted.to_string()));
        }
        let created = ok(&router, &case, "CreateVolume", &params).await;
        let volume_id = element(&created, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: the create must mint a volume: {created}"));
        let described = described_volume(&router, &case, &volume_id).await;
        assert_restored(&case, &described, row);

        // And the volume a LAUNCH creates for a device that restores the same snapshot.
        let case = format!("{} through a launch's block device mapping", row.case);
        let mut params: Params = vec![
            p("ImageId", launch_image(&router, &case).await),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("BlockDeviceMapping.1.DeviceName", DATA_DEVICE),
            p("BlockDeviceMapping.1.Ebs.SnapshotId", &snapshot_id),
        ];
        if let Some(encrypted) = row.requested_encrypted {
            params.push(p(
                "BlockDeviceMapping.1.Ebs.Encrypted",
                encrypted.to_string(),
            ));
        }
        let launched = ok(&router, &case, "RunInstances", &params).await;
        let instance_id = element(&launched, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {launched}"));
        let described = launched_device_volume(&router, &case, &instance_id, DATA_DEVICE).await;
        assert_restored(&case, &described, row);
    }
}

/// What the restored volume must report, read off one `DescribeVolumes` body.
fn assert_restored(case: &str, body: &str, row: &RestoreRow) {
    let (encrypted, key, size) = reported(body);
    assert_eq!(
        encrypted.as_deref(),
        Some(row.expected_encrypted.to_string().as_str()),
        "case {case:?}: expected Encrypted={}, got {encrypted:?} in {body}",
        row.expected_encrypted
    );
    assert_eq!(
        key.as_deref(),
        row.expected_key,
        "case {case:?}: expected KmsKeyId={:?}, got {key:?} in {body}",
        row.expected_key
    );
    assert_eq!(
        size.as_deref(),
        Some(row.size.to_string().as_str()),
        "case {case:?}: expected the snapshot's own {} GiB, got {size:?} in {body}",
        row.size
    );
}

/// An AMI of the published catalog to launch from, resolved by the owner and name pattern a
/// client writes rather than by an id.
async fn launch_image(router: &MultiServiceRouter, case: &str) -> String {
    let mut params = super::ec2_query::filters(&[
        ("name", &["al2023-ami-2023.*-kernel-6.1-x86_64"]),
        ("state", &["available"]),
    ]);
    params.extend(indexed("Owner", &["amazon"]));
    let body = ok(router, case, "DescribeImages", &params).await;
    elements(&body, "imageId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish an AMI to launch: {body}"))
}

/// The volume the instance `instance_id` holds at `device`, as `DescribeVolumes` reports it.
///
/// Read off the VOLUME store rather than off the instance report: an instance still `pending`
/// reports no block device mapping yet ("the root volume of a launch is attached as part of
/// that launch completing"), while the volume the launch created is a volume of the account
/// from the moment the launch answered — and `attachment.instance-id` / `attachment.device`
/// are the documented filters for "which volume does this instance hold at this device"
/// (`DescribeVolumesRequest$Filters`).
async fn launched_device_volume(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    device: &str,
) -> String {
    let body = ok(
        router,
        case,
        "DescribeVolumes",
        &super::ec2_query::filters(&[
            ("attachment.instance-id", &[instance_id]),
            ("attachment.device", &[device]),
        ]),
    )
    .await;
    assert!(
        element(&body, "volumeId").is_some(),
        "case {case:?}: the launch must create a volume at {device}, got {body}"
    );
    body
}

/// RULE 2: a public snapshot of the AMI catalog can be restored from, and an id naming no
/// visible snapshot is refused.
#[tokio::test]
async fn a_restore_resolves_a_public_catalog_snapshot_and_refuses_an_unknown_id() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the root device snapshot of a published AMI";

    let image_id = launch_image(&router, case).await;
    let described = ok(
        &router,
        case,
        "DescribeImages",
        &indexed("ImageId", &[&image_id]),
    )
    .await;
    let snapshot_id = element(&described, "snapshotId").unwrap_or_else(|| {
        panic!("case {case:?}: a published EBS-backed AMI restores a snapshot: {described}")
    });
    let device_size = element(&described, "volumeSize").unwrap_or_else(|| {
        panic!("case {case:?}: that device publishes its size: {described}")
    });

    let created = ok(
        &router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", zone()), p("SnapshotId", &snapshot_id)],
    )
    .await;
    assert_eq!(
        element(&created, "size").as_deref(),
        Some(device_size.as_str()),
        "case {case:?}: the volume takes the size of the snapshot it restores, got {created}"
    );
    assert_eq!(
        element(&created, "snapshotId").as_deref(),
        Some(snapshot_id.as_str()),
        "case {case:?}: the volume names the snapshot it restores, got {created}"
    );

    let case = "a snapshot id nothing holds";
    let (status, body) = op(
        &router,
        "CreateVolume",
        &[
            p("AvailabilityZone", zone()),
            p("SnapshotId", ABSENT_SNAPSHOT),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a refusal, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        SNAPSHOT_NOT_FOUND,
        "case {case:?}: expected {SNAPSHOT_NOT_FOUND}, got {body}"
    );
}

/// One Amazon EBS device of the seeded source image.
fn device(name: &str, snapshot_id: &str, size: i32, encrypted: bool, key: Option<&str>) -> BlockDeviceMapping {
    BlockDeviceMapping {
        device_name: Some(name.to_string()),
        virtual_name: None,
        no_device: None,
        ebs: Some(EbsBlockDevice {
            snapshot_id: Some(snapshot_id.to_string()),
            volume_size: Some(size),
            volume_type: Some("gp3".to_string()),
            encrypted: Some(encrypted),
            kms_key_id: key.map(str::to_string),
            delete_on_termination: Some(true),
            ..EbsBlockDevice::default()
        }),
    }
}

/// One row of the copy table: what the request names, and the `(encrypted, key)` each of the
/// copy's two snapshots must then report.
type CopyRow = (
    &'static str,
    Option<bool>,
    Option<&'static str>,
    (bool, Option<&'static str>),
    (bool, Option<&'static str>),
);

/// RULE 3: the copy of a two-device AMI keeps each device's own encryption state and key.
#[tokio::test]
async fn a_copy_keeps_each_devices_own_encryption_state_and_key() {
    // (case, Encrypted, KmsKeyId, the unencrypted device's snapshot, the encrypted one's)
    let rows: &[CopyRow] = &[
        (
            "a copy that names neither member",
            None,
            None,
            (false, None),
            (true, Some(KEY_A)),
        ),
        (
            "a copy that asks for encryption",
            Some(true),
            None,
            (true, None),
            (true, Some(KEY_A)),
        ),
        (
            "a copy that names a key of its own",
            Some(true),
            Some(KEY_B),
            (true, Some(KEY_B)),
            (true, Some(KEY_B)),
        ),
    ];

    for (case, encrypted, key, plain_expected, encrypted_expected) in rows.iter().copied() {
        let (router, engine) = super::ec2_query::emulator();
        let root_device = ImageSpec::default().root_device_name;
        let source = engine.state::<Ec2State>().lock().insert_image(ImageSpec {
            name: "two-device-source".to_string(),
            region: Some(REGION.to_string()),
            block_device_mappings: Some(vec![
                device(&root_device, "snap-0000000000000aaa1", 8, false, None),
                device(DATA_DEVICE, "snap-0000000000000bbb2", 4, true, Some(KEY_A)),
            ]),
            ..ImageSpec::default()
        });

        let mut params: Params = vec![
            p("SourceImageId", &source),
            p("SourceRegion", REGION),
            p("Name", format!("copy-of-{source}")),
        ];
        if let Some(encrypted) = encrypted {
            params.push(p("Encrypted", encrypted.to_string()));
        }
        if let Some(key) = key {
            params.push(p("KmsKeyId", key));
        }
        let copied = ok(&router, case, "CopyImage", &params).await;
        let copy_id = element(&copied, "imageId")
            .unwrap_or_else(|| panic!("case {case:?}: the copy must mint an AMI: {copied}"));

        let described = ok(
            &router,
            case,
            "DescribeImages",
            &indexed("ImageId", &[&copy_id]),
        )
        .await;
        for (device_name, (want_encrypted, want_key)) in [
            (root_device.as_str(), plain_expected),
            (DATA_DEVICE, encrypted_expected),
        ] {
            let case = format!("{case} at {device_name}");
            let snapshot_id = copied_device_snapshot(&case, &described, device_name);
            let snapshot = ok(
                &router,
                &case,
                "DescribeSnapshots",
                &indexed("SnapshotId", &[&snapshot_id]),
            )
            .await;
            assert_eq!(
                element(&snapshot, "encrypted").as_deref(),
                Some(want_encrypted.to_string().as_str()),
                "case {case:?}: expected Encrypted={want_encrypted}, got {snapshot}"
            );
            assert_eq!(
                element(&snapshot, "kmsKeyId").as_deref(),
                want_key,
                "case {case:?}: expected KmsKeyId={want_key:?}, got {snapshot}"
            );
        }
    }
}

/// The snapshot the copy's device `device_name` restores from, read off `DescribeImages`.
fn copied_device_snapshot(case: &str, body: &str, device_name: &str) -> String {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .find(|node| child_text(*node, "deviceName").as_deref() == Some(device_name))
        .and_then(|node| child(node, "ebs"))
        .and_then(|ebs| child_text(ebs, "snapshotId"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the copy must restore {device_name} from a snapshot: {body}")
        })
}
