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
//!    past it is refused until an interface is detached and gives its queues back — and a LAUNCH
//!    whose own interfaces would take one of its cards past that total is refused the same way,
//!    each card bounded on its own and an interface that names no count taking the queues the card
//!    gives one by default.
//! 4. A type whose queue count is FIXED (`NetworkInfo$FlexibleEnaQueuesSupport` `unsupported`)
//!    takes NO requested count at all: there is no configuration for a count to name, so a launch
//!    or an attach that names one is refused whatever the count.
//! 5. The queues an interface is given are configured on the device its instance boots with, so
//!    the count of an ATTACHED interface is written only while that instance is STOPPED; a change
//!    asked of a running instance is refused and writes nothing, and a RESIZE to a type whose card
//!    hands one interface fewer queues than an attached one holds is refused too.
//! 6. A launch TEMPLATE holds launch PARAMETERS rather than an instance, so a count it carries is
//!    held to what a count IS (a power of two) while the figures of the card it would land on are
//!    the reading of the LAUNCH that reads the template.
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
    indexed, launch_interface, poll_deadline, poll_until_instance_state, reported_network_cards,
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

/// How EC2 words a count asked for on a type whose queue count cannot be changed at all: fixed
/// text, worded one way by a LAUNCH and the other by an ATTACHMENT write.
const LAUNCH_TAKES_NO_QUEUE_COUNT: &str = "You cannot specify ENA queue counts if the instance \
                                           type does not support flexible ENA queues";
const ATTACH_TAKES_NO_QUEUE_COUNT: &str = "You can't specify ENA queue counts if the instance \
                                           type does not support flexible ENA queues";

/// The code EC2 answers when the state an instance is in does not admit the change asked for.
const INCORRECT_INSTANCE_STATE: &str = "IncorrectInstanceState";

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

/// Rule 4: a type whose ENA queue count is FIXED takes no requested count at all — on the launch
/// and on the attach alike, each in its own wording — while the same call without a count is
/// served.
///
/// The rows are three families of three hardware generations whose adapters hand their interfaces
/// a fixed number of queues, so what is asserted is the class of such types rather than one row of
/// the catalog: each publishes `unsupported`, and the count the request names is a power of two
/// well inside any ceiling, so the only thing wrong with it is the type it was asked of.
#[tokio::test]
async fn a_type_whose_queue_count_is_fixed_takes_no_requested_count() {
    let (router, _engine) = ec2_query::emulator();
    let subnet = default_subnet(&router).await;
    for instance_type in ["c5a.large", "m7i.large", "t3.micro"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let flexible = required_instance_type_member(
            case,
            &body,
            &["networkInfo", "flexibleEnaQueuesSupport"],
        );
        assert_eq!(
            flexible, "unsupported",
            "case {case:?}: this row stands for a type whose queue count is fixed, which reports \
             flexibleEnaQueuesSupport \"unsupported\", got {flexible:?}"
        );

        // The LAUNCH: refused for the count, and no instance is minted for it.
        let (status, body) = call(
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
                        ("EnaQueueCount", "1"),
                    ],
                )
                .into_iter()
                .collect(),
            ]
            .concat(),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a launch naming a queue count to be refused, got {status} \
             with body {body}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, LAUNCH_TAKES_NO_QUEUE_COUNT),
            "case {case:?}: expected the launch to be refused ({INVALID_PARAMETER_VALUE}, \
             {LAUNCH_TAKES_NO_QUEUE_COUNT:?}), got ({code:?}, {message:?})"
        );
        assert!(
            element(&body, "instanceId").is_none(),
            "case {case:?}: a refused launch minted an instance: {body}"
        );

        // And the ATTACH, onto an instance of that type the launch does serve when no count is
        // asked for: refused for the count in the attachment wording, served without one.
        let instance = launch(case, &router, instance_type, &subnet).await;
        let interface = create_interface(case, &router, &subnet).await;
        let (status, body) = attach(&router, &interface, &instance, 1, Some(1)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected an attach naming a queue count to be refused, got {status} \
             with body {body}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, ATTACH_TAKES_NO_QUEUE_COUNT),
            "case {case:?}: expected the attach to be refused ({INVALID_PARAMETER_VALUE}, \
             {ATTACH_TAKES_NO_QUEUE_COUNT:?}), got ({code:?}, {message:?})"
        );
        let (status, body) = attach(&router, &interface, &instance, 1, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the same attach without a queue count to be served, got \
             {status} with body {body}"
        );
    }
}

/// Rule 3, on the LAUNCH: the counts of the interfaces a launch gives one network card add up to
/// at most the queues that card publishes.
///
/// Every figure comes from what the type's own card publishes, so each row is held to its own
/// card's total: interfaces at the card's per-interface ceiling are launched while the pool serves
/// them, one more is refused with that total, and an interface that names NO count takes the
/// queues the card gives one by default, which counts against the same pool. The rows differ along
/// the figures themselves — a published row, a derived one, and a pool that is not a whole
/// multiple of the per-interface ceiling.
#[tokio::test]
async fn the_queue_counts_of_a_launchs_interfaces_are_held_to_the_cards_pool() {
    let (router, _engine) = ec2_query::emulator();
    let subnet = default_subnet(&router).await;
    for instance_type in ["m8id.4xlarge", "m8i.8xlarge", "m6i.16xlarge"] {
        let case = instance_type;
        let (default_queues, ceiling, pool) =
            card_queue_figures(case, &router, instance_type).await;
        let interfaces_on_card = card_interface_limit(case, &router, instance_type).await;
        // Interfaces at the card's ceiling the pool serves, and the one past them this row is
        // about.
        let fits = pool / ceiling;
        assert!(
            fits >= 1 && fits < interfaces_on_card,
            "case {case:?}: the published figures leave no room for this row (ceiling {ceiling}, \
             pool {pool}, {interfaces_on_card} interfaces on the card)"
        );
        let exhausted = format!(
            "The sum of ENA queue counts for all interfaces on network card 0 exceeds the \
             maximum allowed value of {pool}"
        );

        // (case, the count each interface of the launch asks for) — `None` takes the card's
        // default.
        let at_the_pool: Vec<Option<i32>> = (0..fits).map(|_| Some(ceiling)).collect();
        let one_interface_over: Vec<Option<i32>> =
            (0..fits + 1).map(|_| Some(ceiling)).collect();
        let with_a_default: Vec<Option<i32>> = at_the_pool
            .iter()
            .copied()
            .chain([None])
            .collect();
        for (row, counts) in [
            ("the interfaces the pool serves", at_the_pool),
            ("one interface more than it serves", one_interface_over),
            (
                "the interfaces the pool serves and one that names no count",
                with_a_default,
            ),
        ] {
            let case = format!("{case}: {row}");
            let asked: i32 = counts
                .iter()
                .map(|count| count.unwrap_or(default_queues))
                .sum();
            let mut params = vec![
                param("ImageId", AMI),
                param("InstanceType", instance_type),
                param("MinCount", "1"),
                param("MaxCount", "1"),
            ];
            for (position, count) in counts.iter().enumerate() {
                let device_index = position.to_string();
                let mut members = vec![
                    ("DeviceIndex", device_index.as_str()),
                    ("SubnetId", subnet.as_str()),
                ];
                let count = count.map(|count| count.to_string());
                if let Some(count) = count.as_deref() {
                    members.push(("EnaQueueCount", count));
                }
                params.extend(launch_interface(position + 1, &members));
            }
            let (status, body) = call(&router, REGION, "RunInstances", &params).await;
            if asked > pool {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected a launch asking for {asked} of the card's {pool} \
                     queues to be refused, got {status} with body {body}"
                );
                let (code, message) = (error_code(&body), error_message(&body));
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (INVALID_PARAMETER_VALUE, exhausted.as_str()),
                    "case {case:?}: expected ({INVALID_PARAMETER_VALUE}, {exhausted:?}), got \
                     ({code:?}, {message:?})"
                );
                assert!(
                    element(&body, "instanceId").is_none(),
                    "case {case:?}: a refused launch minted an instance: {body}"
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {case:?}: expected a launch asking for {asked} of the card's {pool} queues \
                 to be served, got {status} with body {body}"
            );
        }
    }
}

/// Rule 5: the queue count of an ATTACHED interface is written only while its instance is
/// STOPPED.
///
/// The change is asked of the same attachment three ways: on the running instance, where it is
/// refused and writes nothing; on the stopped instance, where it is written and read back off the
/// attachment; and on the stopped instance with counts the card cannot serve, which are still held
/// to the card's own bounds.
#[tokio::test]
async fn an_attached_interfaces_queue_count_is_written_only_while_the_instance_is_stopped() {
    let case = "the queue count of an attached interface";
    let instance_type = "m8i.2xlarge";
    let (router, _engine) = ec2_query::emulator();
    let (_default_queues, ceiling, _pool) =
        card_queue_figures(case, &router, instance_type).await;
    let subnet = default_subnet(&router).await;
    let instance = launch(case, &router, instance_type, &subnet).await;
    let interface = create_interface(case, &router, &subnet).await;
    let (status, body) = attach(&router, &interface, &instance, 1, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the attach to be served, got {status} with body {body}"
    );
    let attachment = element(&body, "attachmentId")
        .unwrap_or_else(|| panic!("case {case:?}: the attach reports its attachment: {body}"));
    let change = |count: i32| -> Vec<Param> {
        vec![
            param("NetworkInterfaceId", &interface),
            param("Attachment.AttachmentId", &attachment),
            param("Attachment.EnaQueueCount", &count.to_string()),
        ]
    };

    // On the RUNNING instance: refused for the state the change requires, and nothing written.
    poll_until_instance_state(case, &router, REGION, &instance, "running").await;
    let (status, body) = call(
        &router,
        REGION,
        "ModifyNetworkInterfaceAttribute",
        &change(ceiling),
    )
    .await;
    let not_stopped = format!("The instance '{instance}' is not in the 'stopped' state.");
    assert_eq!(
        status, 400,
        "case {case:?}: expected the change to be refused while the instance runs, got {status} \
         with body {body}"
    );
    let (code, message) = (error_code(&body), error_message(&body));
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INCORRECT_INSTANCE_STATE, not_stopped.as_str()),
        "case {case:?}: expected ({INCORRECT_INSTANCE_STATE}, {not_stopped:?}), got ({code:?}, \
         {message:?})"
    );
    let described = ok(
        case,
        &router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[interface.as_str()]),
    )
    .await;
    assert!(
        element(&described, "enaQueueCount").is_none(),
        "case {case:?}: the refused change wrote a queue count onto the attachment: {described}"
    );

    // STOPPED: the same change is served, and the attachment reads it back.
    ok(
        case,
        &router,
        "StopInstances",
        &indexed("InstanceId", &[instance.as_str()]),
    )
    .await;
    poll_until_instance_state(case, &router, REGION, &instance, "stopped").await;
    let (status, body) = call(
        &router,
        REGION,
        "ModifyNetworkInterfaceAttribute",
        &change(ceiling),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the change to be served once the instance was stopped, got \
         {status} with body {body}"
    );
    let described = ok(
        case,
        &router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[interface.as_str()]),
    )
    .await;
    assert_eq!(
        element(&described, "enaQueueCount"),
        Some(ceiling.to_string()),
        "case {case:?}: the attachment must read the written count back: {described}"
    );

    // And a stopped instance is no reason to take a count the card cannot serve: the two bounds
    // still hold, reported in the order an attachment write reports them.
    let over_the_maximum = format!(
        "The ENA queue count for an interface on network card 0 exceeds the maximum allowed \
         value of {ceiling}"
    );
    for (row, count, expected) in [
        ("a count that is no power of two", 3, NOT_A_POWER_OF_TWO),
        (
            "the power of two above the card's ceiling",
            ceiling * 2,
            over_the_maximum.as_str(),
        ),
    ] {
        let case = format!("{case}: {row}");
        let (status, body) = call(
            &router,
            REGION,
            "ModifyNetworkInterfaceAttribute",
            &change(count),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {count} queues to be refused, got {status} with body {body}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, expected),
            "case {case:?}: expected ({INVALID_PARAMETER_VALUE}, {expected:?}), got ({code:?}, \
             {message:?})"
        );
    }
}

/// Rule 6: a launch TEMPLATE holds launch PARAMETERS rather than an instance, so a queue count one
/// of its interfaces carries is held to what a count IS — a power of two — and to nothing a card
/// publishes; the card's own figures are read by the LAUNCH that reads the template.
///
/// The rows differ along what is wrong with the count: a value between two powers of two, a value
/// that is no queue set at all, a power of two ABOVE the named type's published ceiling (stored,
/// because that ceiling is the launch's reading — and the launch from it is then refused for it),
/// and the count the card serves. The create and the version create are held to the same reading.
#[tokio::test]
async fn a_launch_templates_queue_count_is_held_to_the_shape_of_a_queue_set() {
    let instance_type = "m8i.2xlarge";
    let (router, _engine) = ec2_query::emulator();
    let (_default_queues, ceiling, _pool) =
        card_queue_figures("the template's type", &router, instance_type).await;
    let subnet = default_subnet(&router).await;
    let template_data = |name: &str, queues: i32| -> Vec<Param> {
        vec![
            param("LaunchTemplateName", name),
            param("LaunchTemplateData.InstanceType", instance_type),
            param("LaunchTemplateData.NetworkInterface.1.DeviceIndex", "0"),
            param("LaunchTemplateData.NetworkInterface.1.SubnetId", &subnet),
            param(
                "LaunchTemplateData.NetworkInterface.1.EnaQueueCount",
                &queues.to_string(),
            ),
        ]
    };

    // A template the VERSION rows add to: its own parameters name no queue count, so what each
    // version is judged on is the count it carries itself.
    let base = "ena-queue-base-template";
    ok(
        "the base template",
        &router,
        "CreateLaunchTemplate",
        &[
            param("LaunchTemplateName", base),
            param("LaunchTemplateData.InstanceType", instance_type),
            param("LaunchTemplateData.NetworkInterface.1.DeviceIndex", "0"),
            param("LaunchTemplateData.NetworkInterface.1.SubnetId", &subnet),
        ],
    )
    .await;

    // (case, the count the template carries, the refusal the create must answer)
    let rows: [(&str, i32, Option<&str>); 4] = [
        (
            "a count between two powers of two",
            3,
            Some(NOT_A_POWER_OF_TWO),
        ),
        ("a count of zero", 0, Some(NOT_A_POWER_OF_TWO)),
        ("a power of two above the type's published ceiling", ceiling * 2, None),
        ("the count the card serves", ceiling, None),
    ];
    for (row, queues, refusal) in rows {
        let case = format!("a template carrying {row}");
        let name = format!("ena-queue-template-{queues}");
        let (status, body) = call(
            &router,
            REGION,
            "CreateLaunchTemplate",
            &template_data(&name, queues),
        )
        .await;
        let Some(expected) = refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the template to be created, got {status} with body \
                 {body}"
            );
            let stored = ok(
                &case,
                &router,
                "DescribeLaunchTemplateVersions",
                &[param("LaunchTemplateName", &name)],
            )
            .await;
            assert_eq!(
                element(&stored, "enaQueueCount"),
                Some(queues.to_string()),
                "case {case:?}: the stored version must carry the count it was created with: \
                 {stored}"
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} with body {body}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, expected),
            "case {case:?}: expected ({INVALID_PARAMETER_VALUE}, {expected:?}), got ({code:?}, \
             {message:?})"
        );
        let held = ok(&case, &router, "DescribeLaunchTemplates", &[]).await;
        assert!(
            !held.contains(name.as_str()),
            "case {case:?}: the refused create stored the template {name}: {held}"
        );
        // A VERSION of a template that already exists is held to the same reading.
        let (status, body) = call(
            &router,
            REGION,
            "CreateLaunchTemplateVersion",
            &[
                param("LaunchTemplateName", base),
                param("LaunchTemplateData.NetworkInterface.1.DeviceIndex", "0"),
                param(
                    "LaunchTemplateData.NetworkInterface.1.EnaQueueCount",
                    &queues.to_string(),
                ),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the version to be refused, got {status} with body {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the version to be refused {expected:?}, got {message:?}"
        );
    }

    // And the ceiling the template's count passed is the LAUNCH's reading: a launch from the
    // template that stored a count above it is refused for that card's published figure.
    let case = "a launch from the template whose count is above the card's ceiling";
    let (status, body) = call(
        &router,
        REGION,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param(
                "LaunchTemplate.LaunchTemplateName",
                &format!("ena-queue-template-{}", ceiling * 2),
            ),
        ],
    )
    .await;
    let over_the_maximum = format!(
        "The ENA queue count for an interface on network card 0 exceeds the maximum allowed \
         value of {ceiling}"
    );
    assert_eq!(
        status, 400,
        "case {case:?}: expected the launch to be refused, got {status} with body {body}"
    );
    let (code, message) = (error_code(&body), error_message(&body));
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER_VALUE, over_the_maximum.as_str()),
        "case {case:?}: expected ({INVALID_PARAMETER_VALUE}, {over_the_maximum:?}), got \
         ({code:?}, {message:?})"
    );
}

/// Rule 7: the queues an attached interface was given are a configuration of the card the
/// instance's TYPE publishes, so a RESIZE to a type whose card hands one interface fewer queues
/// than an attached one holds is refused — and a resize to a type that can serve the count is made.
///
/// The rows differ along the target type's own published ceiling, each read from
/// DescribeInstanceTypes rather than written here: a type whose ceiling is below the stored count,
/// one whose ceiling is above it, and (the control) the count being one the attachment never named,
/// which takes the new type's default and bounds nothing.
#[tokio::test]
async fn a_resize_below_an_attached_interfaces_queue_count_is_refused() {
    let case = "a resize under an attached interface's queue count";
    let instance_type = "m8i.8xlarge";
    let (router, _engine) = ec2_query::emulator();
    let (_default_queues, ceiling, _pool) = card_queue_figures(case, &router, instance_type).await;
    let subnet = default_subnet(&router).await;
    let instance = launch(case, &router, instance_type, &subnet).await;
    let interface = create_interface(case, &router, &subnet).await;
    let (status, body) = attach(&router, &interface, &instance, 1, Some(ceiling)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the attach to be served, got {status} with body {body}"
    );
    // An instance type is written only on a stopped instance, which is where every row below asks
    // for the change.
    ok(
        case,
        &router,
        "StopInstances",
        &indexed("InstanceId", &[instance.as_str()]),
    )
    .await;
    poll_until_instance_state(case, &router, REGION, &instance, "stopped").await;

    // Narrower first, so the served row is the one that leaves the instance resized.
    for target in ["m8i.large", "m8i.12xlarge"] {
        let case = format!("{case}: to {target}");
        let target_ceiling = card_queue_figures(&case, &router, target).await.1;
        let (status, body) = call(
            &router,
            REGION,
            "ModifyInstanceAttribute",
            &[
                param("InstanceId", &instance),
                param("InstanceType.Value", target),
            ],
        )
        .await;
        if target_ceiling < ceiling {
            let expected = format!(
                "The ENA queue count configured for an interface on network card 0 exceeds the \
                 maximum allowed value of {target_ceiling} for instance type '{target}'"
            );
            assert_eq!(
                status, 400,
                "case {case:?}: expected a resize to a card serving {target_ceiling} queues to be \
                 refused while an interface holds {ceiling}, got {status} with body {body}"
            );
            let (code, message) = (error_code(&body), error_message(&body));
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER_VALUE, expected.as_str()),
                "case {case:?}: expected ({INVALID_PARAMETER_VALUE}, {expected:?}), got \
                 ({code:?}, {message:?})"
            );
            // Nothing was written: the instance still reports the type it was launched as.
            let described = ok(
                &case,
                &router,
                "DescribeInstances",
                &indexed("InstanceId", &[instance.as_str()]),
            )
            .await;
            assert_eq!(
                element(&described, "instanceType"),
                Some(instance_type.to_string()),
                "case {case:?}: the refused resize wrote the instance type: {described}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected a resize to a card serving {target_ceiling} queues to be made \
             while an interface holds {ceiling}, got {status} with body {body}"
        );
        let described = ok(
            &case,
            &router,
            "DescribeInstances",
            &indexed("InstanceId", &[instance.as_str()]),
        )
        .await;
        assert_eq!(
            element(&described, "instanceType"),
            Some(target.to_string()),
            "case {case:?}: the resize must be read back off the instance: {described}"
        );
    }
}

/// How many interfaces the first network card of `instance_type` may hold
/// (`NetworkCardInfo$MaximumNetworkInterfaces`).
async fn card_interface_limit(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> i32 {
    let body = described_instance_type(case, router, REGION, instance_type).await;
    let cards = reported_network_cards(case, &body);
    let card = cards
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no network card"));
    card.get("maximumNetworkInterfaces")
        .unwrap_or_else(|| {
            panic!("case {case:?}: {instance_type} card 0 reports no maximumNetworkInterfaces")
        })
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: maximumNetworkInterfaces must be a number"))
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
