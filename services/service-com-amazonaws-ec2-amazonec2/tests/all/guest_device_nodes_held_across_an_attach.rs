// SPDX-License-Identifier: CC0-1.0

//! THE RULE: a block device of a guest KEEPS the node its kernel gave it for as long as the
//! machine runs — "EBS volumes are exposed as NVMe block devices" whose names are allocated as
//! the devices are discovered, so a volume attached AFTER the guest came up takes the next free
//! node and the devices the machine already has are not renumbered. The instance type's own
//! local devices are its hardware, there from the boot, so they sit between the volumes the
//! guest booted with and everything attached since — which is what makes the serial-to-node
//! mapping a client reads at boot one it may still rely on afterwards.
//!
//! Why it matters: a guest pins its scratch filesystem to the instance-store node it discovered
//! at boot (an `/etc/fstab` entry, a mount unit, a provisioning script). If attaching any EBS
//! volume moved that node, every such machine would lose or mis-mount its local storage the
//! moment a volume is attached — while the serial the device presents, which is what an
//! inventory records it by, went on naming it.
//!
//! The rows differ along what the rule generalises over: how many local NVMe devices the
//! instance type has (one, and several), whether the machine's VOLUMES are NVMe devices too (a
//! Nitro type beside a pre-Nitro one, whose EBS devices keep their `/dev/xvd*` names while its
//! local store is an NVMe namespace), and how many volumes are attached after the boot (one, and
//! then a second).
//!
//! The mapping before the attach is the one the GUEST ITSELF wrote to its console at boot
//! (`lsblk`, through [`super::guest_instance_store_devices`]'s own launch and listing); the
//! mapping afterwards is read off the one derivation that listing is written from
//! ([`Ec2State::guest_block_devices`]), because a guest lists its devices when it boots and
//! this machine must NOT be rebooted — a reboot enumerates the machine again, exactly as real
//! hardware does.
//!
//! Nothing here waits a fixed time: a boot and an attachment are moves the clock owes, so each
//! case LOOKS AGAIN until the guest or the volume reports them, or a generous deadline passes.

use std::collections::BTreeMap;

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, VOLUME_ATTACHMENT_STATE_ATTACHED};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::guest_instance_store_devices::{
    console_with_listing, devices, emulator, launch, INSTANCE_STORE_MODEL,
};
use super::volume_lifecycle::{p, until_the_volume_is_available, until_volume_state, zone_name, REGION};

/// One `action` call signed for the Region the suite works in.
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One available 1 GiB volume in the zone these instances are launched into.
async fn volume(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = op(
        router,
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
    until_the_volume_is_available(router, case, &volume_id).await;
    volume_id
}

/// Attach one volume onto `instance_id` at `device` and wait until the attachment the clock owes
/// has reached `attached`, which is when the device is one the guest's kernel has.
async fn attached_volume(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    device: &str,
) -> String {
    let volume_id = volume(router, case).await;
    let (status, body) = op(
        router,
        "AttachVolume",
        &[
            p("VolumeId", &volume_id),
            p("InstanceId", instance_id),
            p("Device", device),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an attach at {device} must be served, got {status}: {body}"
    );
    until_volume_state(router, case, &volume_id, VOLUME_ATTACHMENT_STATE_ATTACHED).await;
    volume_id
}

/// The serial-to-node mapping the GUEST wrote at boot, over the local devices of its instance
/// store — the devices whose model is the instance-store one.
fn local_devices_in_the_listing(text: &str) -> BTreeMap<String, String> {
    devices(text)
        .into_iter()
        .filter(|row| row.get("MODEL").map(String::as_str) == Some(INSTANCE_STORE_MODEL))
        .filter_map(|row| Some((row.get("SERIAL")?.clone(), row.get("NAME")?.clone())))
        .collect()
}

/// The serial-to-node mapping of the whole machine, read off the one derivation the guest's
/// `lsblk` is written from — every WHOLE device, the partitions of one being named after it.
fn mapping(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) -> Vec<(String, String)> {
    let state = engine.state::<Ec2State>();
    let mut store = state.lock();
    store.materialize_due_transitions();
    let instance = store
        .instances
        .get(instance_id)
        .unwrap_or_else(|| panic!("case {case:?}: the launched instance {instance_id} is held"))
        .clone();
    store
        .guest_block_devices(&instance, std::time::Instant::now())
        .into_iter()
        .filter(|device| !device.is_partition())
        .map(|device| (device.serial(), device.node))
        .collect()
}

/// The node held for `serial` in such a mapping.
fn node_of(mapping: &[(String, String)], serial: &str) -> Option<String> {
    mapping
        .iter()
        .find(|(held, _)| held == serial)
        .map(|(_, node)| node.clone())
}

/// One row: an instance type, whether its guest's VOLUMES are NVMe devices, and the two devices
/// the attaches below are made at.
struct Row {
    case: &'static str,
    instance_type: &'static str,
    /// Whether the volumes of such a machine are NVMe namespaces themselves, which is what
    /// decides the node an attached volume is given: the next namespace of the NVMe driver, or
    /// the renaming of the `/dev/sd*` name the attachment asked for.
    nvme_volumes: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a Nitro type with one local NVMe device",
        instance_type: "r5d.large",
        nvme_volumes: true,
    },
    Row {
        case: "a Nitro type whose local store is several devices",
        instance_type: "r5d.4xlarge",
        nvme_volumes: true,
    },
    Row {
        // A pre-Nitro type whose local store is an NVMe one: its EBS devices are `/dev/xvd*`
        // names while the local device is an NVMe namespace, so neither kind can push the other
        // along at all.
        case: "a Xen type whose local store is an NVMe namespace",
        instance_type: "i3.large",
        nvme_volumes: false,
    },
];

/// RULE: attaching a volume leaves every device the machine already had on the node it had, and
/// the volume takes the next free one.
#[tokio::test]
async fn an_attachment_leaves_every_device_the_machine_already_had_where_it_was() {
    for row in ROWS {
        let case = row.case;
        let (router, engine, image_id) = emulator();
        let instance_id = launch(&router, case, &image_id, row.instance_type).await;

        // What the GUEST ITSELF listed when it came up, which is the mapping a client reads at
        // boot and is entitled to go on using.
        let listing = console_with_listing(&router, case, &instance_id).await;
        let at_boot = local_devices_in_the_listing(&listing);
        assert!(
            !at_boot.is_empty(),
            "case {case:?}: this row's type has an instance store, so its guest listed one: \
             {listing:?}"
        );
        // ... and the same mapping as the derivation that listing is written from reports it, so
        // what the assertions below read is what the guest would list again.
        let before = mapping(&engine, case, &instance_id);
        for (serial, node) in &at_boot {
            assert_eq!(
                node_of(&before, serial).as_deref(),
                Some(node.as_str()),
                "case {case:?}: the guest listed {serial} as {node}, and the machine reports \
                 {before:?}"
            );
        }
        let nodes_at_boot: Vec<String> = before.iter().map(|(_, node)| node.clone()).collect();

        // Each attach in turn: the devices the machine already had keep their nodes, and the
        // volume takes a node no device of the machine holds.
        let mut taken = nodes_at_boot.clone();
        for (number, device) in ["/dev/sdf", "/dev/sdg"].iter().enumerate() {
            let volume_id = attached_volume(&router, case, &instance_id, device).await;
            let after = mapping(&engine, case, &instance_id);

            // 1. every device the guest booted with is where it was — the instance store above
            //    all, read by the serial a client's inventory knows it by.
            for (serial, node) in &at_boot {
                assert_eq!(
                    node_of(&after, serial).as_deref(),
                    Some(node.as_str()),
                    "case {case:?}: attaching {device} must not move the instance store: \
                     {serial} was {node} and the machine now reports {after:?}"
                );
            }

            // 2. and the volume that was just attached holds a node of its own, which no device
            //    of the machine held before it.
            let serial = volume_id.replace('-', "");
            let node = node_of(&after, &serial).unwrap_or_else(|| {
                panic!("case {case:?}: the attached volume {volume_id} is a device of the guest, got {after:?}")
            });
            assert!(
                !taken.contains(&node),
                "case {case:?}: the volume attached at {device} must take a free node, got \
                 {node} beside {taken:?}"
            );
            // 3. ... and WHICH node that is follows from the driver presenting it: the next
            //    namespace of the NVMe driver on a machine whose volumes it presents, counting
            //    past the devices the guest booted with and the attachments made before this
            //    one; and the renaming of the `/dev/sd*` name the attachment asked for on a
            //    machine whose volumes the Xen front-end presents.
            let expected = match row.nvme_volumes {
                true => format!("nvme{}n1", nodes_at_boot.len().saturating_add(number)),
                false => device.replace("/dev/sd", "xvd"),
            };
            assert_eq!(
                node, expected,
                "case {case:?}: the volume attached at {device} must be presented as {expected}, \
                 got {node}"
            );
            taken.push(node);
        }
    }
}
