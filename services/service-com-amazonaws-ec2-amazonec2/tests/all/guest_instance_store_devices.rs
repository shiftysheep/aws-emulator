// SPDX-License-Identifier: CC0-1.0

//! THE RULE: a guest is presented with one block device per device of its instance type's own
//! INSTANCE STORE, beside the volumes attached to it — "some Amazon EC2 instance types come with
//! local instance store volumes", which "appear as NVMe block devices" with the EC2 NVMe Instance
//! Storage model and a serial of their own — and the bytes a guest writes through one of those
//! devices are the INSTANCE's: "the data on an instance store volume persists only during the life
//! of the associated instance", so a reboot keeps them and a stop loses them, while the bytes on an
//! attached volume are kept either way.
//!
//! Each row is driven against the facts the CONTROL PLANE publishes for the type
//! (`DescribeInstanceTypes`' `InstanceStorageInfo`: how many devices, how large each one is and
//! whether they are NVMe devices), so the guest's own listing and the published facts are compared
//! with each other rather than with a number written into this suite.
//!
//! The rows differ along what the rule generalises over: how many local devices the type has, how
//! large they are, whether the machine's own volumes are NVMe devices too (a Nitro type beside a
//! pre-Nitro one, whose EBS root keeps its `/dev/xvd*` name while its local store is an NVMe
//! namespace), and a type with no instance store at all.

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, member};
use super::volume_lifecycle::{
    p, past_the_transition, until_the_volume_is_available, zone_name, REGION,
};

/// The markers the guest's program writes its device listing between, so what it wrote is read off
/// the console without the lines the kernel and the init system wrote around it.
const LISTING_BEGIN: &str = "GUEST-STORE-BEGIN";
const LISTING_END: &str = "GUEST-STORE-END";

/// The marker the line carrying what the guest's own root filesystem is on is written under.
const ROOT_MARKER: &str = "GUEST-ROOT";

/// ... and the one carrying what the name the launch's block device mapping asked for leads to.
const COMPAT_MARKER: &str = "GUEST-COMPAT";

/// The model an instance-store NVMe device presents, which is the one the guest's listing is to
/// carry for every local device of a type whose store is an NVMe one.
///
/// `pub(super)` with the harness below it: the suite about the nodes a machine's devices KEEP
/// across a later attachment ([`super::guest_device_nodes_held_across_an_attach`]) drives the
/// same launch and reads the same listing, so it reuses this one rather than describing the
/// machine a second way.
pub(super) const INSTANCE_STORE_MODEL: &str = "Amazon EC2 NVMe Instance Storage";

/// What the serial of such a device begins with.
const SERIAL_PREFIX: &str = "AWS";

/// The bytes of one GB, the decimal unit `DiskInfo$SizeInGB` states a local device's size in.
const GB_BYTES: i64 = 1_000_000_000;

/// The program every row's launch carries as its user data: it writes one line per block device of
/// the machine, in the key=value form a program parses, and then what its own root filesystem is
/// on and which disk that device is a partition of.
///
/// Written as a cloud-config `bootcmd`, so every boot of the guest runs it.
fn listing_program() -> String {
    let mut program = String::from(
        "#cloud-config\n\
         bootcmd:\n\
         \x20 - |\n\
         \x20   set -eu\n",
    );
    for line in [
        format!("echo {LISTING_BEGIN} > /dev/console"),
        "lsblk -P -o NAME,TYPE,PKNAME,SIZE,MODEL,SERIAL --bytes > /dev/console".to_string(),
        format!("echo {LISTING_END} > /dev/console"),
        "src=$(findmnt -n -o SOURCE /)".to_string(),
        "pk=$(lsblk -no PKNAME \"$src\")".to_string(),
        format!("echo \"{ROOT_MARKER} src=$src pk=$pk\" > /dev/console"),
        // What the name the launch's own block device mapping asked for leads to, which on a
        // machine built on the Nitro System is a compatibility link onto the NVMe namespace
        // carrying that volume.
        "compat=$(readlink -f /dev/xvda || true)".to_string(),
        format!("echo \"{COMPAT_MARKER} xvda=$compat\" > /dev/console"),
    ] {
        program.push_str(&format!("\x20   {line}\n"));
    }
    program
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a register
/// operation would store it — answered beside the engine and its image id.
pub(super) fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "guest-instance-store".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// One `action` call signed for the Region the suite works in.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The instance store `DescribeInstanceTypes` publishes for `instance_type`: how many local devices
/// it has, how large each one is in GB, and whether they are NVMe devices — `None` for a type that
/// publishes no store at all.
async fn published_store(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
) -> Option<(i64, i64, bool)> {
    let (status, body) = op(
        router,
        "DescribeInstanceTypes",
        &[p("InstanceType.1", instance_type)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceTypes must succeed, got {status}: {body}"
    );
    // The store's own members, read out of the instance-store element of the response, so a
    // count or a size of some other element cannot be read for one of them.
    let at = body.find("<instanceStorageInfo>")?;
    let published = &body[at..];
    let count = element(published, "count").and_then(|value| value.parse::<i64>().ok())?;
    let size = element(published, "sizeInGB").and_then(|value| value.parse::<i64>().ok())?;
    let nvme = element(published, "nvmeSupport").as_deref() == Some("required");
    Some((count, size, nvme))
}

/// Launch one instance of `instance_type` carrying the listing program, and answer its id.
pub(super) async fn launch(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    instance_type: &str,
) -> String {
    let (status, body) = op(
        router,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", instance_type),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(listing_program()),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// One instance's console as text — empty for an instance whose guest has written none yet.
async fn console(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = op(
        router,
        "GetConsoleOutput",
        &[p("InstanceId", instance_id), p("Latest", "true")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetConsoleOutput must succeed, got {status}: {body}"
    );
    let Some(encoded) = member(&body, "output") else {
        return String::new();
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: output must be base64 ({error})"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the console text must be UTF-8: {error}"))
}

/// Wait until the guest has written its device listing to the console, and answer the console text.
///
/// A boot is work the CLOCK owes the instance, so the console is looked at AGAIN in a loop until
/// the guest's own lines are on it or a generous deadline passes — nothing here depends on how fast
/// the host runs.
pub(super) async fn console_with_listing(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> String {
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 40;
    loop {
        let text = console(router, case, instance_id).await;
        if text.contains(LISTING_END) && text.contains(ROOT_MARKER) && text.contains(COMPAT_MARKER)
        {
            return text;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} must write its device listing to its \
             console, got {text:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// The rows the guest wrote between the markers, each as the `key=value` pairs of one device.
pub(super) fn devices(text: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let mut rows: Vec<std::collections::BTreeMap<String, String>> = Vec::new();
    let mut reading = false;
    for line in text.lines() {
        let line = line.trim();
        if line == LISTING_BEGIN {
            reading = true;
            continue;
        }
        if line == LISTING_END {
            reading = false;
            continue;
        }
        if !reading || line.is_empty() {
            continue;
        }
        let mut pairs = std::collections::BTreeMap::new();
        for field in line.split("\" ") {
            if let Some((name, value)) = field.split_once("=\"") {
                pairs.insert(
                    name.trim().to_string(),
                    value.trim_end_matches('"').to_string(),
                );
            }
        }
        if !pairs.is_empty() {
            rows.push(pairs);
        }
    }
    rows
}

/// One field of the line the guest wrote about its own root filesystem.
fn root_field(text: &str, name: &str) -> String {
    marked_field(text, ROOT_MARKER, name)
}

/// The field `name` of the last line the guest wrote under `marker`.
fn marked_field(text: &str, marker: &str, name: &str) -> String {
    text.lines()
        .filter(|line| line.contains(marker))
        .filter_map(|line| line.split_once(&format!("{name}=")))
        .map(|(_, rest)| {
            rest.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .next_back()
        .unwrap_or_default()
}

/// One row of the table: the instance type and whether its guest's volumes are NVMe devices too.
struct Row {
    case: &'static str,
    instance_type: &'static str,
    /// The node the guest's EBS ROOT device is presented under, which is the instance type's own
    /// question: an NVMe namespace on a machine built on the Nitro System, and a `/dev/xvd*`
    /// device on every other.
    root_node: &'static str,
}

/// THE RULE, over the table.
#[tokio::test]
async fn a_guest_sees_one_device_per_device_of_its_types_instance_store() {
    let rows = [
        Row {
            case: "a Nitro type with one local NVMe device",
            instance_type: "r5d.large",
            root_node: "nvme0n1",
        },
        Row {
            case: "a Nitro type whose local store is several devices",
            instance_type: "r5d.4xlarge",
            root_node: "nvme0n1",
        },
        Row {
            // A pre-Nitro type whose local store is an NVMe one: the EBS root keeps its
            // `/dev/xvd*` name while the local device is an NVMe namespace.
            case: "a Xen type whose local store is an NVMe namespace",
            instance_type: "i3.large",
            root_node: "xvda",
        },
        Row {
            case: "a type with no instance store at all",
            instance_type: "t3.micro",
            root_node: "nvme0n1",
        },
    ];
    for row in rows {
        let case = row.case;
        let (router, _engine, image_id) = emulator();
        let published = published_store(&router, case, row.instance_type).await;
        let instance_id = launch(&router, case, &image_id, row.instance_type).await;
        let text = console_with_listing(&router, case, &instance_id).await;
        let listed = devices(&text);
        let local: Vec<&std::collections::BTreeMap<String, String>> = listed
            .iter()
            .filter(|device| device.get("MODEL").map(String::as_str) == Some(INSTANCE_STORE_MODEL))
            .collect();
        let (count, size_gb, nvme) = match published {
            Some(store) => store,
            None => {
                assert!(
                    local.is_empty(),
                    "case {case:?}: a type that publishes no instance store has no local device \
                     in its guest, got {local:?}"
                );
                continue;
            }
        };
        assert!(
            nvme,
            "case {case:?}: this row's type publishes an NVMe store, got {published:?}"
        );
        assert_eq!(
            i64::try_from(local.len()).unwrap_or_default(),
            count,
            "case {case:?}: expected one local device per published device ({count}), got \
             {local:?}"
        );
        let mut serials: Vec<String> = Vec::new();
        for device in &local {
            let node = device.get("NAME").cloned().unwrap_or_default();
            assert!(
                node.starts_with("nvme") && node.ends_with("n1"),
                "case {case:?}: a local NVMe device is a namespace of the NVMe driver, got \
                 {node:?}"
            );
            let bytes = device
                .get("SIZE")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or_default();
            assert_eq!(
                bytes,
                size_gb * GB_BYTES,
                "case {case:?}: device {node}: expected the published size of {size_gb} GB, got \
                 {bytes}"
            );
            let serial = device.get("SERIAL").cloned().unwrap_or_default();
            assert!(
                serial.starts_with(SERIAL_PREFIX) && !serials.contains(&serial),
                "case {case:?}: device {node}: expected a serial of its own, got {serial:?} \
                 beside {serials:?}"
            );
            assert_eq!(
                device.get("TYPE").map(String::as_str),
                Some("disk"),
                "case {case:?}: device {node}: a local device is a whole disk, got {device:?}"
            );
            serials.push(serial);
        }
        // ... and the machine's own EBS root is still there, under the name its instance type
        // gives it, with the root filesystem on a PARTITION of that device. Its MODEL is the one
        // the NVMe device presents, and nothing at all on a machine whose volumes the Xen
        // front-end presents instead — a model is the NVMe controller's own identity.
        let root = listed
            .iter()
            .find(|device| device.get("NAME").map(String::as_str) == Some(row.root_node))
            .unwrap_or_else(|| panic!("case {case:?}: the guest must list its root device: {text}"));
        let model = if row.root_node.starts_with("nvme") {
            "Amazon Elastic Block Store"
        } else {
            ""
        };
        assert_eq!(
            root.get("MODEL").map(String::as_str),
            Some(model),
            "case {case:?}: expected the root device to report the model {model:?}, got {root:?}"
        );
        let source = root_field(&text, "src");
        let parent = root_field(&text, "pk");
        assert_eq!(
            parent, row.root_node,
            "case {case:?}: the root filesystem's device must be a partition of {}, got \
             {source:?} on {parent:?}",
            row.root_node
        );
        let whole_disk = format!("/dev/{}", row.root_node);
        assert!(
            source.starts_with(&whole_disk) && source != whole_disk,
            "case {case:?}: the root filesystem is on a partition of its root device, got \
             {source:?}"
        );
        // ... and the name the launch's own block device mapping asked for leads to that device:
        // on a machine built on the Nitro System the kernel renamed the volume to an NVMe
        // namespace, so the mapping's name is a compatibility link onto it, while on every other
        // machine it IS the device.
        let compat = marked_field(&text, COMPAT_MARKER, "xvda");
        assert_eq!(
            compat, whole_disk,
            "case {case:?}: expected /dev/xvda to lead to {whole_disk:?}, got {compat:?}"
        );
    }
}

/// RULE: the bytes a guest writes through one of the instance type's own LOCAL devices are the
/// INSTANCE's — "the data on an instance store volume persists only during the life of the
/// associated instance": a REBOOT is the same machine coming up again, so they are still there,
/// while a STOP takes them, and the bytes on an attached volume are kept either way.
#[tokio::test]
async fn the_bytes_on_a_local_device_outlive_a_reboot_and_not_a_stop() {
    let case = "the bytes a guest wrote through its local device";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id, "r5d.large").await;
    until_the_guest_is_up(&engine, case, &instance_id).await;
    // The two devices the rule is about, read out of the guest's own listing rather than written
    // here: the EBS root and the instance type's own local device.
    let text = console_with_listing(&router, case, &instance_id).await;
    let listed = devices(&text);
    let device_of = |model: &str| -> String {
        listed
            .iter()
            .find(|device| device.get("MODEL").map(String::as_str) == Some(model))
            .and_then(|device| device.get("NAME").cloned())
            .map(|node| format!("/dev/{node}"))
            .unwrap_or_else(|| panic!("case {case:?}: the guest must list a {model} device: {text}"))
    };
    let local = device_of(INSTANCE_STORE_MODEL);
    let durable = device_of("Amazon Elastic Block Store");
    // The nonce this run writes through both devices: this test's own text, written once and
    // read back by its digest, so what is compared is the bytes the device holds.
    const NONCE: &str = "instance-store-nonce";
    let wrote = in_guest(
        &engine,
        case,
        &instance_id,
        &format!(
            "set -eu\n\
             printf '{NONCE}' > /tmp/nonce\n\
             dd if=/tmp/nonce of={local} conv=notrunc status=none\n\
             dd if=/tmp/nonce of={durable} conv=notrunc status=none\n\
             echo wrote\n"
        ),
    );
    assert_eq!(
        wrote,
        vec!["wrote".to_string()],
        "case {case:?}: the guest must write the nonce through both devices, got {wrote:?}"
    );
    // What each device holds now, read as the text the nonce is: the bytes past it are the
    // zeroes a device reads outside what was written.
    let held = |engine: &engine::InMemoryEngine, instance_id: &str| -> Vec<String> {
        let bytes = NONCE.len();
        in_guest(
            engine,
            case,
            instance_id,
            &format!(
                "set -eu\n\
                 echo \"local=[$(dd if={local} bs=1 count={bytes} status=none)]\"\n\
                 echo \"durable=[$(dd if={durable} bs=1 count={bytes} status=none)]\"\n"
            ),
        )
    };
    let expected = vec![
        format!("local=[{NONCE}]"),
        format!("durable=[{NONCE}]"),
    ];
    assert_eq!(
        held(&engine, &instance_id),
        expected,
        "case {case:?}: both devices must answer the bytes the guest just wrote"
    );

    // A REBOOT is the same machine coming up again, so both devices still hold them.
    let (status, body) = op(&router, "RebootInstances", &[p("InstanceId.1", &instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RebootInstances must succeed, got {status}: {body}"
    );
    until_the_guest_is_up(&engine, case, &instance_id).await;
    assert_eq!(
        held(&engine, &instance_id),
        expected,
        "case {case:?}: a reboot must keep the bytes on both devices"
    );

    // ... and a STOP takes the bytes on the local device, while the volume keeps its own: a
    // device whose bytes are gone reads as zeroes throughout, which is what a wiped device
    // answers.
    let (status, body) = op(&router, "StopInstances", &[p("InstanceId.1", &instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopInstances must succeed, got {status}: {body}"
    );
    past_the_transition().await;
    let (status, body) = op(&router, "StartInstances", &[p("InstanceId.1", &instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstances must succeed, got {status}: {body}"
    );
    until_the_guest_is_up(&engine, case, &instance_id).await;
    assert_eq!(
        held(&engine, &instance_id),
        vec![
            format!("local=[{}]", "\0".repeat(NONCE.len())),
            format!("durable=[{NONCE}]")
        ],
        "case {case:?}: a stop must take the bytes on the local device and keep the volume's"
    );
}

/// Look again until the guest of `instance_id` can run a program at all.
///
/// A boot is work the CLOCK owes the instance, so this looks AGAIN in a loop until the machine is
/// up or a generous deadline passes — nothing here depends on how fast the host runs.
async fn until_the_guest_is_up(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
) {
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 40;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// Run `script` in that instance's guest, through the one seam a program of a guest runs through,
/// and answer the lines it wrote.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> Vec<String> {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    assert_eq!(
        run.status, 0,
        "case {case:?}: expected the program to succeed, got status {} with errors {:?} and \
         output {:?}",
        run.status, run.errors, run.output
    );
    run.output
}

/// RULE: the device one of the instance type's own LOCAL devices is presented at is not an
/// attachment point an EBS volume can be exposed at — an instance store is hardware of the
/// machine, so for as long as the instance runs an attach there is refused. For a store the NVMe
/// driver presents, every name the device is known by — the namespace the guest presents it as,
/// its path, and the virtual name AWS knows it by — is outside the EBS device-naming space
/// altogether, so each is refused as no EBS device name; a free device name still takes the
/// volume. (The refusal an OCCUPIED attachment point inside that space earns is the
/// device-naming suite's own row, [`super::attach_volume_device_names`].)
#[tokio::test]
async fn a_volume_cannot_be_attached_at_a_local_devices_own_device() {
    let case = "an attach at the device of the machine's local store";
    let (router, _engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id, "r5d.large").await;
    let text = console_with_listing(&router, case, &instance_id).await;
    let local = devices(&text)
        .into_iter()
        .find(|device| device.get("MODEL").map(String::as_str) == Some(INSTANCE_STORE_MODEL))
        .unwrap_or_else(|| panic!("case {case:?}: the guest must list a local device: {text}"));
    let node = local.get("NAME").cloned().unwrap_or_default();
    let (status, body) = op(
        &router,
        "CreateVolume",
        &[p("AvailabilityZone", zone_name(0)), p("Size", "1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVolume must succeed, got {status}: {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume must report a volume: {body}"));
    until_the_volume_is_available(&router, case, &volume_id).await;
    // Every name the local device is known by: the path of its node, the node itself, and the
    // virtual name AWS knows such a device by. None of the three is a name an EBS volume can be
    // exposed at — the first two are the kernel's own name for an NVMe namespace and the third is
    // a virtual name — so each is refused for the VALUE it carries.
    for named in [format!("/dev/{node}"), node.clone(), "ephemeral0".to_string()] {
        let (status, body) = op(
            &router,
            "AttachVolume",
            &[
                p("VolumeId", &volume_id),
                p("InstanceId", &instance_id),
                p("Device", &named),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an attach at {named:?} must be refused, got {status}: {body}"
        );
        let expected = format!("{named} is not a valid EBS device name.");
        assert!(
            body.contains("InvalidParameterValue") && body.contains(&expected),
            "case {case:?}: an attach at {named:?} must report {expected:?}, got {body}"
        );
    }
    // ... and a device name nothing occupies still takes the volume, so the refusal above is
    // about the local device and not about the attach.
    let (status, body) = op(
        &router,
        "AttachVolume",
        &[
            p("VolumeId", &volume_id),
            p("InstanceId", &instance_id),
            p("Device", "/dev/sdf"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an attach at a free device must succeed, got {status}: {body}"
    );
    assert!(
        !elements(&body, "device").is_empty(),
        "case {case:?}: the attachment must report its device, got {body}"
    );
}
