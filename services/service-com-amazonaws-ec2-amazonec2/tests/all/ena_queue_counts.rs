// SPDX-License-Identifier: CC0-1.0

//! What a network card publishes about its ENA QUEUES, and what a requested
//! `EnaQueueCount` is held to — driven over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rules under test:
//!
//! 1. A network card of an instance type whose ENA queue count can be CHANGED
//!    (`NetworkInfo$FlexibleEnaQueuesSupport` `supported`) publishes the two bounds that change
//!    is held to — the queues the whole card holds (`NetworkCardInfo$MaximumEnaQueueCount`) and
//!    the most one interface of it may be given
//!    (`$MaximumEnaQueueCountPerInterface`) — and a type whose queue count is fixed publishes
//!    neither. The ceiling climbs with the size, as the power of two its vCPUs reach, and stops
//!    at the adapter's own; the card's total is four queues for each of the size's vCPUs, or the
//!    queues its interfaces are given together where a size is too narrow for that many.
//! 2. An `EnaQueueCount` a request names has to be a count the hardware can be configured with:
//!    a power of two, and no more than the ceiling the named card publishes. Both bounds hold
//!    wherever a count is written — the attach and the launch alike — and a count at fault on
//!    both is reported for whichever the operation reports first: its own shape on an attachment
//!    write, the card's published ceiling on a launch.
//! 3. A card hands its queues out of a POOL: the counts of the interfaces attached to one card
//!    add up to at most the queues that card publishes, so an attach that would take the total
//!    past it is refused until an interface is detached and gives its queues back.
//!
//! The rows of each table differ along what its rule generalises over: the place of a size on
//! its ladder (a narrow size, a size whose vCPUs are not a power of two, the size that holds
//! half the host), whether the type's row is published or derived, whether its queue count is
//! configurable at all, and — for a requested count — whether it is a power of two, at the
//! ceiling, or past it (as a power of two and as a count that is not one).

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    self, POLL_INTERVAL, call, described_instance_type, element, error_code, error_message,
    indexed, launch_interface, poll_deadline, reported_network_cards,
    required_instance_type_member,
};
use super::wire::{Param, param};

/// The Region every call here is signed for: the emulator's own default Region, whose default
/// VPC and subnets a fresh account already holds. The published hardware of an instance type is
/// the same in every Region, so one Region covers the rules.
const REGION: &str = "us-east-1";

/// The image every launch names; which image an instance ran from has no bearing on the queues
/// its interfaces are given.
const AMI: &str = "ami-0123456789abcdef0";

/// The error code EC2 answers for a parameter value it cannot serve. The EC2 model declares no
/// error shapes at all, so the code is matched as the wire string the service answers with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// How EC2 words a queue count that is no queue set at all — fixed text, with no variable part.
const NOT_A_POWER_OF_TWO: &str = "The ENA queue count specified must be a power of 2";

/// One call that must be answered 200, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The account's first default subnet, over the wire.
async fn default_subnet(router: &MultiServiceRouter) -> String {
    let body = ok(
        "the default network",
        router,
        "DescribeSubnets",
        &ec2_query::filters(&[("default-for-az", &["true"])]),
    )
    .await;
    element(&body, "subnetId").expect("a fresh account has a default subnet per zone")
}

/// One instance of `instance_type` launched into `subnet_id`, as its id.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
    subnet_id: &str,
) -> String {
    let body = ok(
        case,
        router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("InstanceType", instance_type),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", subnet_id),
        ],
    )
    .await;
    element(&body, "instanceId").expect("a launch reports the instance it minted")
}

/// One `CreateNetworkInterface` in `subnet_id`, as the interface id it minted.
async fn create_interface(case: &str, router: &MultiServiceRouter, subnet_id: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[param("SubnetId", subnet_id)],
    )
    .await;
    element(&body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: no interface reported in {body}"))
}

/// One `AttachNetworkInterface` asking for `queues` ENA queues at `device_index`.
async fn attach(
    router: &MultiServiceRouter,
    network_interface_id: &str,
    instance_id: &str,
    device_index: i32,
    queues: Option<i32>,
) -> (u16, String) {
    let mut params = vec![
        param("NetworkInterfaceId", network_interface_id),
        param("InstanceId", instance_id),
        param("DeviceIndex", &device_index.to_string()),
    ];
    if let Some(queues) = queues {
        params.push(param("EnaQueueCount", &queues.to_string()));
    }
    call(router, REGION, "AttachNetworkInterface", &params).await
}

/// The queue figures the first network card of `instance_type` publishes: the queues one
/// interface is given by default, the most one may be given, and the queues the whole card
/// holds.
async fn card_queue_figures(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> (i32, i32, i32) {
    let body = described_instance_type(case, router, REGION, instance_type).await;
    let cards = reported_network_cards(case, &body);
    let card = cards
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no network card"));
    let figure = |member: &str| -> i32 {
        card.get(member)
            .unwrap_or_else(|| {
                panic!("case {case:?}: {instance_type} card 0 reports no {member}: {card:?}")
            })
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number: {card:?}"))
    };
    (
        figure("defaultEnaQueueCountPerInterface"),
        figure("maximumEnaQueueCountPerInterface"),
        figure("maximumEnaQueueCount"),
    )
}

/// One row of the published-limits table: the queue bounds one instance type's card serves.
struct LimitRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$FlexibleEnaQueuesSupport`, as the enum member the type reports.
    flexible: &'static str,
    /// `NetworkCardInfo$MaximumEnaQueueCount` and `$MaximumEnaQueueCountPerInterface`, or `None`
    /// for a type whose queue count is fixed, which publishes neither.
    limits: Option<(&'static str, &'static str)>,
}

/// Rule 1: a card publishes the bounds of a queue count that can be changed, and nothing where
/// it cannot.
///
/// The figures are the published ladder of the Intel Xeon 6 host: a size is given one queue per
/// vCPU up to the eight its adapter hands out, one interface of it may be given the power of two
/// its vCPUs reach (never beyond the adapter's own 128), and the card holds four queues for each
/// of the size's vCPUs — the narrowest size instead holding the queues its interfaces are given
/// together. The family with a published row and the families derived off that same ladder are
/// asserted side by side at one width, so a derived row cannot drift from the published one.
#[tokio::test]
async fn a_card_publishes_the_bounds_of_a_configurable_queue_count() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [LimitRow; 8] = [
        LimitRow {
            case: "a published row of the Intel Xeon 6 host, at two vCPUs",
            instance_type: "m8id.large",
            flexible: "supported",
            limits: Some(("6", "2")),
        },
        LimitRow {
            case: "the same host's family with no published row, at that width",
            instance_type: "m8i.large",
            flexible: "supported",
            limits: Some(("6", "2")),
        },
        LimitRow {
            case: "the width the issue's recording names, published",
            instance_type: "m8id.2xlarge",
            flexible: "supported",
            limits: Some(("32", "8")),
        },
        LimitRow {
            case: "and the same width of the derived family",
            instance_type: "m8i.2xlarge",
            flexible: "supported",
            limits: Some(("32", "8")),
        },
        LimitRow {
            case: "a derived storage family one step down the ladder",
            instance_type: "m8idn.xlarge",
            flexible: "supported",
            limits: Some(("16", "4")),
        },
        LimitRow {
            case: "a size whose vCPUs are not a power of two, so the ceiling rounds up",
            instance_type: "m8i.12xlarge",
            flexible: "supported",
            limits: Some(("192", "64")),
        },
        LimitRow {
            case: "the size that holds half the host, where the ceiling stops at the adapter's",
            instance_type: "m8i.48xlarge",
            flexible: "supported",
            limits: Some(("768", "128")),
        },
        LimitRow {
            case: "a type whose queue count is fixed, which publishes no bound at all",
            instance_type: "c5a.large",
            flexible: "unsupported",
            limits: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let flexible = required_instance_type_member(
            case,
            &body,
            &["networkInfo", "flexibleEnaQueuesSupport"],
        );
        assert_eq!(
            flexible, row.flexible,
            "case {case:?}: expected {} to report flexibleEnaQueuesSupport {:?}, got {flexible:?}",
            row.instance_type, row.flexible
        );
        let cards = reported_network_cards(case, &body);
        let card = cards
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: {} reports no card", row.instance_type));
        for (member, expected) in [
            ("maximumEnaQueueCount", row.limits.map(|pair| pair.0)),
            (
                "maximumEnaQueueCountPerInterface",
                row.limits.map(|pair| pair.1),
            ),
        ] {
            let reported = card.get(member).map(String::as_str);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the card of {} to report {member} {expected:?}, got \
                 {reported:?}",
                row.instance_type
            );
        }
    }
}

/// Rule 2: what a requested count has to BE, asserted on the attach and on the launch, which
/// hold a count to the same two bounds.
///
/// The counts are read off the ceiling the type's own card publishes, so the table holds for any
/// type of a configurable adapter rather than for one recorded figure: the ceiling itself is
/// served, a count above it is refused for the ceiling, and a count that is no power of two is
/// refused for its shape. A count that is BOTH is reported for whichever of the two the
/// operation reports first — the count's own shape on an attachment write, the card's published
/// ceiling on a launch — so each row carries the refusal each of the two answers.
#[tokio::test]
async fn a_requested_queue_count_is_a_power_of_two_within_the_card_s_ceiling() {
    let instance_type = "m8i.2xlarge";
    let (router, _engine) = ec2_query::emulator();
    let (_default, ceiling, _pool) =
        card_queue_figures("the ceiling of the card", &router, instance_type).await;
    let subnet = default_subnet(&router).await;
    let instance = launch("the queue count table", &router, instance_type, &subnet).await;

    // Each row: the count asked for, the refusal the ATTACH must answer and the refusal the
    // LAUNCH must answer — `None` for a count the card can serve.
    let over_the_ceiling = ceiling * 2;
    let over_the_maximum = format!(
        "The ENA queue count for an interface on network card 0 exceeds the maximum allowed \
         value of {ceiling}"
    );
    let not_a_power_of_two = Some(NOT_A_POWER_OF_TWO.to_string());
    let rows: [(&str, i32, Option<String>, Option<String>); 5] = [
        (
            "a count that is no power of two, well inside the ceiling",
            3,
            not_a_power_of_two.clone(),
            not_a_power_of_two.clone(),
        ),
        (
            "a count of zero, which is no queue set either",
            0,
            not_a_power_of_two.clone(),
            not_a_power_of_two.clone(),
        ),
        (
            "a count above the ceiling that is no power of two either",
            ceiling + 1,
            not_a_power_of_two,
            Some(over_the_maximum.clone()),
        ),
        (
            "the power of two above the ceiling",
            over_the_ceiling,
            Some(over_the_maximum.clone()),
            Some(over_the_maximum),
        ),
        ("the ceiling itself", ceiling, None, None),
    ];

    for (case, queues, refusal, launch_refusal) in rows {
        let interface = create_interface(case, &router, &subnet).await;
        let (status, body) = attach(&router, &interface, &instance, 1, Some(queues)).await;
        match refusal {
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected {queues} queues to be refused, got {status} with \
                     body {body}"
                );
                let (code, message) = (error_code(&body), error_message(&body));
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (INVALID_PARAMETER_VALUE, expected.as_str()),
                    "case {case:?}: expected {queues} queues to be refused \
                     ({INVALID_PARAMETER_VALUE}, {expected:?}), got ({code:?}, {message:?})"
                );
                // Nothing is attached by a refused attach, so the interface is still free.
                let reported = ok(case, &router, "DescribeNetworkInterfaces", &indexed(
                    "NetworkInterfaceId",
                    &[interface.as_str()],
                ))
                .await;
                let held = element(&reported, "attachmentId");
                assert!(
                    held.is_none(),
                    "case {case:?}: a refused attach left the attachment {held:?}"
                );
                // And the launch path holds the same count to the same two bounds.
                let expected_launch = launch_refusal
                    .unwrap_or_else(|| panic!("case {case:?}: a refused count refuses a launch"));
                let (launch_status, launch_body) = call(
                    &router,
                    REGION,
                    "RunInstances",
                    &[
                        vec![
                            param("ImageId", AMI),
                            param("InstanceType", instance_type),
                            param("MinCount", "1"),
                            param("MaxCount", "1"),
                        ],
                        launch_interface(
                            1,
                            &[
                                ("DeviceIndex", "0"),
                                ("SubnetId", &subnet),
                                ("EnaQueueCount", &queues.to_string()),
                            ],
                        )
                        .into_iter()
                        .collect(),
                    ]
                    .concat(),
                )
                .await;
                assert_eq!(
                    launch_status, 400,
                    "case {case:?}: expected a launch asking for {queues} queues to be refused, \
                     got {launch_status} with body {launch_body}"
                );
                let launch_message = error_message(&launch_body);
                assert_eq!(
                    launch_message, expected_launch,
                    "case {case:?}: expected the launch to be refused {expected_launch:?}, got \
                     {launch_message:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected {queues} queues to be accepted, got {status} with \
                     body {body}"
                );
            }
        }
    }
}

/// Rule 3: the card's queue POOL, end to end — an attach that would take the interfaces of one
/// card past the queues it holds is refused, and the same attach goes through once an interface
/// has given its queues back.
///
/// Every figure comes from what the type's own card publishes, so the test asserts the rule
/// rather than one row of the catalog: interfaces are attached at the card's per-interface
/// ceiling while the pool can serve them, the next one is refused with the card's own total, and
/// after a detach completes — polled for, never waited out — it is accepted.
#[tokio::test]
async fn a_network_card_hands_its_queues_out_of_one_pool() {
    let case = "the queue pool of one network card";
    let instance_type = "m8i.8xlarge";
    let (router, _engine) = ec2_query::emulator();
    let (default_queues, ceiling, pool) = card_queue_figures(case, &router, instance_type).await;
    assert!(
        default_queues + ceiling <= pool,
        "case {case:?}: the published figures leave no room to attach at all \
         (default {default_queues}, ceiling {ceiling}, pool {pool})"
    );
    let subnet = default_subnet(&router).await;
    let instance = launch(case, &router, instance_type, &subnet).await;

    // The primary interface the launch made already holds the queues the card gives one by
    // default, so the pool starts there.
    let mut held = default_queues;
    let mut attached: Vec<String> = Vec::new();
    while held + ceiling <= pool {
        let interface = create_interface(case, &router, &subnet).await;
        let device_index = i32::try_from(attached.len()).expect("a handful of interfaces") + 1;
        let (status, body) = attach(
            &router,
            &interface,
            &instance,
            device_index,
            Some(ceiling),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {ceiling} queues to fit the {pool}-queue pool with {held} \
             held, got {status} with body {body}"
        );
        held += ceiling;
        attached.push(interface);
    }

    // The next interface at that ceiling would take the card past its pool.
    let one_too_many = create_interface(case, &router, &subnet).await;
    let device_index = i32::try_from(attached.len()).expect("a handful of interfaces") + 1;
    let (status, body) = attach(
        &router,
        &one_too_many,
        &instance,
        device_index,
        Some(ceiling),
    )
    .await;
    let expected = format!(
        "The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum \
         allowed value of {pool}"
    );
    assert_eq!(
        status, 400,
        "case {case:?}: expected the attach past the {pool}-queue pool ({held} held) to be \
         refused, got {status} with body {body}"
    );
    let (code, message) = (error_code(&body), error_message(&body));
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER_VALUE, expected.as_str()),
        "case {case:?}: expected the attach past the pool to be refused \
         ({INVALID_PARAMETER_VALUE}, {expected:?}), got ({code:?}, {message:?})"
    );

    // One interface gives its queues back, and the refused attach then goes through.
    let released = attached.first().expect("the pool took at least one interface");
    let detach = ok(
        case,
        &router,
        "DetachNetworkInterface",
        &[param("AttachmentId", &attachment_of(case, &router, released).await)],
    )
    .await;
    assert!(
        !detach.is_empty(),
        "case {case:?}: DetachNetworkInterface answered an empty body"
    );
    poll_until_interface_is_free(case, &router, released).await;
    let (status, body) = attach(
        &router,
        &one_too_many,
        &instance,
        device_index,
        Some(ceiling),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the attach to be served once {ceiling} queues were given back, \
         got {status} with body {body}"
    );
}

/// The id of the attachment that holds `network_interface_id`.
async fn attachment_of(case: &str, router: &MultiServiceRouter, interface: &str) -> String {
    let body = ok(
        case,
        router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[interface]),
    )
    .await;
    element(&body, "attachmentId")
        .unwrap_or_else(|| panic!("case {case:?}: {interface} reports no attachment in {body}"))
}

/// Look again until `interface` reports no attachment at all — what is waited on is the
/// CONDITION the detach brings about, never a span of time; the deadline only bounds a hang.
async fn poll_until_interface_is_free(
    case: &str,
    router: &MultiServiceRouter,
    interface: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let body = ok(
            case,
            router,
            "DescribeNetworkInterfaces",
            &indexed("NetworkInterfaceId", &[interface]),
        )
        .await;
        if element(&body, "attachmentId").is_none() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {interface} never gave its attachment up, last reported {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
