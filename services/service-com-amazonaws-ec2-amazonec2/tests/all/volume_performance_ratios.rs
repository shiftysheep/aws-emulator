// SPDX-License-Identifier: CC0-1.0

//! Cover for the RELATION between the figures a volume's performance is provisioned with,
//! driven over the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! The rule under test: a volume's size, IOPS and throughput are not independent, so a
//! request whose figures are each inside their own published range can still describe a
//! volume Amazon EBS does not provision —
//!
//! 1. the throughput provisioned may be at most a quarter of a MiB/s for each provisioned
//!    IOPS, and
//! 2. the IOPS provisioned may be at most the ratio per GiB of size that the volume type
//!    publishes (gp3 500:1, io1 50:1, io2 and io2a 1,000:1), above the IOPS its type includes
//!    at every size (the 3,000 a gp3 volume is given whatever its size),
//!
//! and a request above either bound is refused HTTP 400 `InvalidParameterValue` naming the
//! ratio it asked for and the maximum, both to six decimal places, with NOTHING created or
//! modified. It holds wherever a request provisions those figures, so the rows below drive
//! the create, the copy and the modify.
//!
//! Each table row is a distinct input along what the rule generalises over — which of the two
//! ratios, the volume type, the figure that is too large, a pair exactly at the bound and one
//! past it, whether a figure is named or left to the type's own documented performance, and
//! the operation the pair arrives through (the create, the copy, the modify and the launch,
//! whose block device mapping provisions the same figures for the volumes it creates) — so no
//! row is the specification.

use service_com_amazonaws_ec2_amazonec2::state::{
    volume_iops_per_gib_maximum, PROVISIONED_IOPS_VOLUME_TYPES,
};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, filters, indexed};
use super::launch_root_block_device::{
    held_counts, launch, mapping, root_device_of_a_launch, UNHELD_AMI,
};
use super::volume_lifecycle::{p, required_iops, zone_name, REGION};

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// The refusal EC2 words for a throughput above what the IOPS provisioned can carry, written
/// out here — from the sentence AWS answers for that class — rather than taken from the code
/// under test: the fixed `Throughput (MiBps) to iops ratio of `, the ratio the request asked
/// for, ` is too high; maximum is `, the bound, and ` MiBps per iops`, the ratio and the bound
/// both to six decimal places.
fn throughput_ratio_message(throughput: i64, iops: i64) -> String {
    let ratio = throughput as f64 / iops as f64;
    format!(
        "Throughput (MiBps) to iops ratio of {ratio:.6} is too high; \
         maximum is 0.250000 MiBps per iops"
    )
}

/// The refusal EC2 words for IOPS above what one GiB of the volume may carry, written out the
/// same way: the fixed `Iops to volume size ratio of `, the ratio to six decimal places, and
/// ` is too high; maximum is ` followed by the type's published ratio as a BARE INTEGER — the
/// sentence ends there, with no unit clause after the maximum.
fn iops_ratio_message(iops: i64, size: i64, maximum: i64) -> String {
    let ratio = iops as f64 / size as f64;
    format!("Iops to volume size ratio of {ratio:.6} is too high; maximum is {maximum}")
}

/// What a row expects of the call it drives.
enum Expected {
    /// The configuration holds together: the volume is provisioned with it.
    Provisioned,
    /// The configuration is refused, with this sentence.
    Refused(String),
}

/// One row: the configuration a request provisions, and what must come of it.
struct Row {
    /// What this row is a case of, named in every assertion of it.
    case: &'static str,
    /// The volume type the configuration is for.
    volume_type: &'static str,
    /// The size in GiB.
    size: i64,
    /// The `Iops` the request names, or `None` where it names none.
    iops: Option<i64>,
    /// The `Throughput` the request names, or `None` where it names none.
    throughput: Option<i64>,
    /// The outcome the configuration earns.
    expected: Expected,
}

/// The rows every operation below is driven with: both ratios, each on a pair exactly at the
/// bound and a pair one step past it, across the types that provision each figure and the
/// types that provision neither.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "gp3 throughput at exactly a quarter of its IOPS",
            volume_type: "gp3",
            size: 1,
            iops: Some(3_000),
            throughput: Some(750),
            expected: Expected::Provisioned,
        },
        Row {
            case: "gp3 throughput one MiB/s past a quarter of its IOPS",
            volume_type: "gp3",
            size: 1,
            iops: Some(3_000),
            throughput: Some(751),
            expected: Expected::Refused(throughput_ratio_message(751, 3_000)),
        },
        Row {
            // The IOPS the relation is measured against are the ones the volume really gets,
            // which for a request that names none is the type's own documented default.
            case: "gp3 throughput past a quarter of the IOPS its type defaults to",
            volume_type: "gp3",
            size: 1,
            iops: None,
            throughput: Some(1_000),
            expected: Expected::Refused(throughput_ratio_message(1_000, 3_000)),
        },
        Row {
            case: "gp3 at the top of its throughput range on the fewest IOPS",
            volume_type: "gp3",
            size: 400,
            iops: Some(3_000),
            throughput: Some(2_000),
            expected: Expected::Refused(throughput_ratio_message(2_000, 3_000)),
        },
        Row {
            case: "gp3 at the top of its throughput range on the IOPS it needs",
            volume_type: "gp3",
            size: 400,
            iops: Some(8_000),
            throughput: Some(2_000),
            expected: Expected::Provisioned,
        },
        Row {
            case: "gp3a throughput past a quarter of its IOPS",
            volume_type: "gp3a",
            size: 4,
            iops: Some(1_000),
            throughput: Some(251),
            expected: Expected::Refused(throughput_ratio_message(251, 1_000)),
        },
        Row {
            case: "io1 IOPS at exactly its published ratio per GiB",
            volume_type: "io1",
            size: 4,
            iops: Some(200),
            throughput: None,
            expected: Expected::Provisioned,
        },
        Row {
            case: "io1 IOPS one past its published ratio per GiB",
            volume_type: "io1",
            size: 4,
            iops: Some(201),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(201, 4, 50)),
        },
        Row {
            case: "io1 IOPS far past its published ratio per GiB",
            volume_type: "io1",
            size: 100,
            iops: Some(64_000),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(64_000, 100, 50)),
        },
        Row {
            case: "io2 IOPS at exactly its published ratio per GiB",
            volume_type: "io2",
            size: 4,
            iops: Some(4_000),
            throughput: None,
            expected: Expected::Provisioned,
        },
        Row {
            case: "io2 IOPS one past its published ratio per GiB",
            volume_type: "io2",
            size: 4,
            iops: Some(4_001),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(4_001, 4, 1_000)),
        },
        Row {
            case: "io2a IOPS past its published ratio per GiB",
            volume_type: "io2a",
            size: 8,
            iops: Some(8_001),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(8_001, 8, 1_000)),
        },
        Row {
            // gp3 publishes a ratio of its own (500:1), ON TOP OF the 3,000 IOPS every gp3
            // volume includes whatever its size — so the bound a volume is held to is the
            // greater of the two, and a volume exactly on it is provisioned.
            case: "gp3 IOPS at exactly its published ratio per GiB",
            volume_type: "gp3",
            size: 50,
            iops: Some(25_000),
            throughput: None,
            expected: Expected::Provisioned,
        },
        Row {
            case: "gp3 IOPS one past its published ratio per GiB",
            volume_type: "gp3",
            size: 50,
            iops: Some(25_001),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(25_001, 50, 500)),
        },
        Row {
            case: "gp3 IOPS far past its published ratio per GiB",
            volume_type: "gp3",
            size: 100,
            iops: Some(80_000),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(80_000, 100, 500)),
        },
        Row {
            // Below 6 GiB the ratio earns less than the baseline the type includes, so the
            // included 3,000 is the bound: a one-GiB volume takes them.
            case: "gp3 IOPS at the baseline its type includes at any size",
            volume_type: "gp3",
            size: 1,
            iops: Some(3_000),
            throughput: None,
            expected: Expected::Provisioned,
        },
        Row {
            case: "gp3 IOPS one past the baseline its type includes",
            volume_type: "gp3",
            size: 1,
            iops: Some(3_001),
            throughput: None,
            expected: Expected::Refused(iops_ratio_message(3_001, 1, 500)),
        },
        Row {
            case: "a type whose IOPS follow its size alone",
            volume_type: "gp2",
            size: 1,
            iops: None,
            throughput: None,
            expected: Expected::Provisioned,
        },
        Row {
            case: "a type that provisions neither figure",
            volume_type: "st1",
            size: 125,
            iops: None,
            throughput: None,
            expected: Expected::Provisioned,
        },
    ]
}

/// The `Iops` and `Throughput` parameters a row names, under the names the request spells.
fn performance_params(row: &Row) -> Params {
    let mut params = Vec::new();
    if let Some(iops) = row.iops {
        params.push(p("Iops", iops.to_string()));
    }
    if let Some(throughput) = row.throughput {
        params.push(p("Throughput", throughput.to_string()));
    }
    params
}

/// The ids `DescribeVolumes` reports, in the order it reported them.
async fn stored_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, REGION, "DescribeVolumes", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeVolumes, got {status} with body {body}"
    );
    elements(&body, "volumeId")
}

/// Assert that `body` carries the refusal `expected` under EC2's own code, and that `router`
/// stored nothing beyond `before`.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    status: u16,
    body: &str,
    expected: &str,
    before: &[String],
) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(body),
        "InvalidParameterValue",
        "case {case:?}: expected InvalidParameterValue, got body {body}"
    );
    assert_eq!(
        error_message(body),
        expected,
        "case {case:?}: expected the refusal {expected:?}, got body {body}"
    );
    let after = stored_ids(router, case).await;
    assert_eq!(
        after,
        before.to_vec(),
        "case {case:?}: a refused call must leave the store as it was, got {after:?}"
    );
}

/// The volume `volume_id` as the store reports it, as `(iops, throughput)`.
async fn reported_performance(
    router: &MultiServiceRouter,
    case: &str,
    volume_id: &str,
) -> (Option<String>, Option<String>) {
    let (status, body) = call(
        router,
        REGION,
        "DescribeVolumes",
        &indexed("VolumeId", &[volume_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeVolumes, got {status} with body {body}"
    );
    (element(&body, "iops"), element(&body, "throughput"))
}

/// Rule 1 and 2 on the CREATE: the configuration is provisioned when the figures hold
/// together and refused — with nothing stored — when either ratio is above its bound.
#[tokio::test]
async fn create_volume_holds_a_configuration_to_both_published_ratios() {
    for row in rows() {
        let router = emulator();
        let case = row.case;
        let before = stored_ids(&router, case).await;
        let mut params = vec![
            p("AvailabilityZone", zone_name(0)),
            p("VolumeType", row.volume_type),
            p("Size", row.size.to_string()),
        ];
        params.extend(performance_params(&row));
        let (status, body) = call(&router, REGION, "CreateVolume", &params).await;
        match &row.expected {
            Expected::Provisioned => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with body {body}"
                );
                let volume_id = element(&body, "volumeId").unwrap_or_default();
                let (iops, throughput) = reported_performance(&router, case, &volume_id).await;
                if let Some(expected) = row.iops {
                    assert_eq!(
                        iops.as_deref(),
                        Some(expected.to_string().as_str()),
                        "case {case:?}: expected the volume to report {expected} IOPS, got \
                         {iops:?}"
                    );
                }
                if let Some(expected) = row.throughput {
                    assert_eq!(
                        throughput.as_deref(),
                        Some(expected.to_string().as_str()),
                        "case {case:?}: expected the volume to report {expected} MiB/s, got \
                         {throughput:?}"
                    );
                }
            }
            Expected::Refused(expected) => {
                assert_refused(&router, case, status, &body, expected, &before).await;
            }
        }
    }
}

/// The same two rules on the MODIFY: a configuration the create refuses cannot be reached by
/// modifying a volume into it either, and the volume keeps the performance it had.
#[tokio::test]
async fn modify_volume_holds_the_target_configuration_to_the_same_ratios() {
    for row in rows() {
        let Expected::Refused(expected) = &row.expected else {
            // A configuration that holds together is covered by the create above; the modify
            // table drives the refusals, each from a volume that already holds together.
            continue;
        };
        let router = emulator();
        let case = row.case;
        // A volume of the row's type and size at the lowest IOPS its type takes — which every
        // size of that type admits — so the modification below is the only thing the refusal
        // can be about.
        let mut seed = vec![
            p("AvailabilityZone", zone_name(0)),
            p("VolumeType", row.volume_type),
            p("Size", row.size.to_string()),
        ];
        seed.extend(required_iops(row.volume_type));
        let (status, body) = call(&router, REGION, "CreateVolume", &seed).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 seeding the volume, got {status} with body {body}"
        );
        let volume_id = element(&body, "volumeId").unwrap_or_default();
        let before = reported_performance(&router, case, &volume_id).await;
        let stored = stored_ids(&router, case).await;

        let mut params = vec![p("VolumeId", volume_id.clone())];
        params.extend(performance_params(&row));
        let (status, body) = call(&router, REGION, "ModifyVolume", &params).await;
        assert_refused(&router, case, status, &body, expected, &stored).await;
        let after = reported_performance(&router, case, &volume_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused modification must leave the volume's performance as it \
             was, got {after:?}"
        );
    }
}

/// One row of the copy table: the case, the copy's volume type, its size in GiB, the `Iops`
/// and `Throughput` the request names, and the sentence it must be refused with — `None` for
/// a configuration that holds together.
type CopyRow = (
    &'static str,
    &'static str,
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

/// The same two rules on the COPY: a copy is a new volume, so the configuration it is
/// provisioned with holds together exactly as a created one's does.
#[tokio::test]
async fn copy_volumes_holds_the_copys_configuration_to_the_same_ratios() {
    let rows: [CopyRow; 4] = [
        (
            "a gp3 copy at the top of its throughput range on the fewest IOPS",
            "gp3",
            400,
            None,
            Some(2_000),
            Some(throughput_ratio_message(2_000, 3_000)),
        ),
        (
            "a gp3 copy at the top of its throughput range on the IOPS it needs",
            "gp3",
            400,
            Some(8_000),
            Some(2_000),
            None,
        ),
        (
            "an io1 copy past its published ratio per GiB",
            "io1",
            400,
            Some(20_001),
            None,
            Some(iops_ratio_message(20_001, 400, 50)),
        ),
        (
            "an io1 copy at its published ratio per GiB",
            "io1",
            400,
            Some(20_000),
            None,
            None,
        ),
    ];

    for (case, volume_type, size, iops, throughput, expected) in rows {
        let router = emulator();
        let (status, body) = call(
            &router,
            REGION,
            "CreateVolume",
            &[
                p("AvailabilityZone", zone_name(0)),
                p("VolumeType", "gp3"),
                p("Size", size.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 seeding the source volume, got {status} with body \
             {body}"
        );
        let source_id = element(&body, "volumeId").unwrap_or_default();
        let before = stored_ids(&router, case).await;

        let mut params = vec![
            p("SourceVolumeId", source_id.clone()),
            p("VolumeType", volume_type),
        ];
        if let Some(iops) = iops {
            params.push(p("Iops", iops.to_string()));
        }
        if let Some(throughput) = throughput {
            params.push(p("Throughput", throughput.to_string()));
        }
        let (status, body) = call(&router, REGION, "CopyVolumes", &params).await;
        match &expected {
            Some(expected) => {
                assert_refused(&router, case, status, &body, expected, &before).await;
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            ),
        }
    }
}

/// The device a row maps BESIDE the AMI's own root one.
const DATA_DEVICE: &str = "/dev/sdf";

/// The `(iops, throughput)` the volume the instance `instance_id` holds at `device` reports.
async fn attached_performance(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    device: &str,
) -> (Option<String>, Option<String>) {
    let (status, body) = call(
        router,
        REGION,
        "DescribeVolumes",
        &filters(&[
            ("attachment.instance-id", &[instance_id]),
            ("attachment.device", &[device]),
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeVolumes, got {status} with body {body}"
    );
    assert_eq!(
        elements(&body, "volumeArn").len(),
        1,
        "case {case:?}: the launch must hold exactly one volume at {device}, got {body}"
    );
    (element(&body, "iops"), element(&body, "throughput"))
}

/// One launch row: what it is a case of, whether its mapping names the AMI's own ROOT device
/// (and otherwise [`DATA_DEVICE`]), the Amazon EBS members it names, and the sentence it must
/// be refused with — `None` for a launch that is served.
type LaunchRow = (
    &'static str,
    bool,
    Vec<(&'static str, &'static str)>,
    Option<String>,
);

/// The same two rules on a LAUNCH: every Amazon EBS device a launch's block device mapping
/// would create is a volume of the account, so a configuration no create is served for cannot
/// be reached by launching an instance into it either — and a refused launch stores no instance
/// and no volume at all.
///
/// The launch itself, the mapping it carries, the AMI it runs from, the root device read off
/// the instance and the counts a refused launch must leave untouched are the crate's shared
/// launch helpers ([`super::launch_root_block_device`]), so the launch suites cannot drift on
/// what a launch or "stores nothing" means.
#[tokio::test]
async fn run_instances_holds_every_device_it_would_create_to_the_same_ratios() {
    let rows: Vec<LaunchRow> = vec![
        (
            "a root device at exactly a quarter of its IOPS",
            true,
            vec![
                ("VolumeType", "gp3"),
                ("VolumeSize", "8"),
                ("Iops", "3000"),
                ("Throughput", "750"),
            ],
            None,
        ),
        (
            "a root device one MiB/s past a quarter of its IOPS",
            true,
            vec![
                ("VolumeType", "gp3"),
                ("VolumeSize", "8"),
                ("Iops", "3000"),
                ("Throughput", "751"),
            ],
            Some(throughput_ratio_message(751, 3_000)),
        ),
        (
            "a data device whose throughput is past the IOPS its type defaults to",
            false,
            vec![
                ("VolumeType", "gp3"),
                ("VolumeSize", "4"),
                ("Throughput", "2000"),
            ],
            Some(throughput_ratio_message(2_000, 3_000)),
        ),
        (
            // 16 GiB is the smallest gp3 volume 8,000 IOPS holds together on: gp3 provisions
            // at most 500 IOPS per GiB above the 3,000 every gp3 volume includes, so a
            // SMALLER volume at these IOPS is refused by the IOPS rule before the throughput
            // one is read.
            "a data device at the top of its throughput range on the IOPS it needs",
            false,
            vec![
                ("VolumeType", "gp3"),
                ("VolumeSize", "16"),
                ("Iops", "8000"),
                ("Throughput", "2000"),
            ],
            None,
        ),
        (
            "a data device one IOPS past its type's published ratio per GiB",
            false,
            vec![("VolumeType", "io1"), ("VolumeSize", "4"), ("Iops", "201")],
            Some(iops_ratio_message(201, 4, 50)),
        ),
        (
            "a data device at its type's published ratio per GiB",
            false,
            vec![("VolumeType", "io1"), ("VolumeSize", "4"), ("Iops", "200")],
            None,
        ),
        (
            "a data device whose type provisions neither figure",
            false,
            vec![("VolumeType", "st1"), ("VolumeSize", "125")],
            None,
        ),
    ];

    for (case, on_root_device, members, expected) in rows {
        let router = emulator();
        let device = if on_root_device {
            root_device_of_a_launch(&router, case, UNHELD_AMI).await
        } else {
            DATA_DEVICE.to_string()
        };
        let before = held_counts(&router, case).await;
        let (status, body) = launch(&router, UNHELD_AMI, &mapping(&device, &members)).await;
        match &expected {
            Some(message) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with body {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "InvalidParameterValue",
                    "case {case:?}: expected InvalidParameterValue, got body {body}"
                );
                assert_eq!(
                    error_message(&body),
                    *message,
                    "case {case:?}: expected the refusal {message:?}, got body {body}"
                );
                let after = held_counts(&router, case).await;
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused launch must store no instance and no volume, \
                     held {after:?} where it held {before:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with body {body}"
                );
                let instance_id = element(&body, "instanceId").unwrap_or_else(|| {
                    panic!("case {case:?}: the launch must report its instance: {body}")
                });
                let (iops, throughput) =
                    attached_performance(&router, case, &instance_id, &device).await;
                // The volume the launch created reports the figures the mapping provisioned.
                for (name, reported) in [("Iops", &iops), ("Throughput", &throughput)] {
                    let Some(named) = members
                        .iter()
                        .find(|(member, _)| *member == name)
                        .map(|(_, value)| value)
                    else {
                        continue;
                    };
                    assert_eq!(
                        reported.as_deref(),
                        Some(*named),
                        "case {case:?}: expected the volume at {device} to report {name} \
                         {named}, got {reported:?}"
                    );
                }
            }
        }
    }
}

/// Every type that provisions IOPS outright publishes a ratio per GiB, so no such type is
/// left without one: the table the refusals above are read from cannot silently lose a type,
/// which would make a configuration AWS refuses acceptable again.
#[test]
fn every_type_that_provisions_iops_publishes_a_ratio_per_gib() {
    for volume_type in PROVISIONED_IOPS_VOLUME_TYPES {
        assert!(
            volume_iops_per_gib_maximum(volume_type).is_some_and(|maximum| maximum > 0),
            "case {volume_type:?}: a type whose IOPS a request provisions must publish a \
             maximum per GiB, got {:?}",
            volume_iops_per_gib_maximum(volume_type)
        );
    }
}
