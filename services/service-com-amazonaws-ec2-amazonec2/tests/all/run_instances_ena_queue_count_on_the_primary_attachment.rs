// SPDX-License-Identifier: CC0-1.0

//! What a LAUNCH does with the ENA queue count it names for its primary interface, driven end to
//! end over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! THE RULE under test: every call of the sequence a client drives to configure the queues of a
//! launch's interface is a synchronous control-plane call answered from stored state —
//!
//! 1. `DescribeInstanceTypes` publishes what one interface of the named card may be given ("the
//!    maximum number of the ENA queues for each interface",
//!    `NetworkCardInfo$MaximumEnaQueueCountPerInterface`), and `DescribeInstanceTypeOfferings`
//!    answers where that type is offered;
//! 2. a launch whose interface asks for more than that figure is REFUSED for the parameter, with
//!    the card and the published figure named, and leaves no instance behind;
//! 3. a launch AT that figure is served, and the count it asked for is what the instance's primary
//!    attachment reports back (`InstanceNetworkInterfaceAttachment$EnaQueueCount`) once the launch
//!    has settled.
//!
//! Neither half is a span of time: the refusal and the launch are answered from the published
//! facts and the store, and the only thing waited on is the launch's own move to `running`, which
//! is polled for the CONDITION through the harness's shared poll (a generous deadline, never a
//! fixed wait).
//!
//! The rows differ along the published figure the rule generalises over — the ceiling climbs from
//! one queue per interface to sixteen — and along the family that publishes it: four widths of one
//! flexible Intel family and one width of a flexible AMD family, so no row shares its figure with
//! another.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, described_instance_type, elements, emulator, error_code, error_message, filters,
    launch_interface, poll_until_instance_state, reported_network_cards,
};
use super::wire::{Param, child, child_text, document, param};

/// The Region every call here is signed for: a fresh account already holds a default VPC and a
/// default subnet per zone there, so a launch needs no network of its own.
const REGION: &str = "us-east-1";

/// The image every launch here runs from; which image an instance ran from has no bearing on the
/// queues its interfaces are given.
const AMI: &str = "ami-0123456789abcdef0";

/// The network card every interface below sits on: "the default is network card index 0"
/// (`InstanceNetworkInterfaceSpecification$NetworkCardIndex`).
const CARD: i64 = 0;

/// The device index of the PRIMARY interface of a launch — the one the instance boots with.
const PRIMARY_DEVICE_INDEX: &str = "0";

/// EC2's code for a value a parameter cannot hold.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The status EC2 answers a refused launch with.
const REFUSED: u16 = 400;

/// The instance types the rule is read over: each publishes a per-interface ENA queue ceiling of
/// its own, and they differ in that figure and in the hardware that publishes it.
const TYPES: [&str; 5] = [
    "m8i-flex.large",
    "m8i-flex.xlarge",
    "m8i-flex.2xlarge",
    "m8i-flex.8xlarge",
    "m8a.2xlarge",
];

/// One call that must be answered HTTP 200, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The account's first default subnet, over the wire.
async fn default_subnet(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(
        case,
        router,
        "DescribeSubnets",
        &filters(&[("default-for-az", &["true"])]),
    )
    .await;
    elements(&body, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: a fresh account holds a default subnet: {body}"))
}

/// What the card [`CARD`] of `instance_type` publishes about its ENA queues, as
/// `DescribeInstanceTypes` itself reports it: the ceiling one interface may be given and the pool
/// the whole card hands out.
async fn published_queue_figures(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> (i64, i64) {
    let body = described_instance_type(case, router, REGION, instance_type).await;
    let cards = reported_network_cards(case, &body);
    let index = usize::try_from(CARD).expect("the default card index is not negative");
    let card = cards
        .get(index)
        .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no network card {CARD}"));
    let figure = |member: &str| -> i64 {
        let text = card.get(member).unwrap_or_else(|| {
            panic!(
                "case {case:?}: {instance_type} publishes no <{member}> on card {CARD}, got \
                 {card:?}"
            )
        });
        text.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: <{member}> of {instance_type} must be a number, got {text:?}")
        })
    };
    (
        figure("maximumEnaQueueCountPerInterface"),
        figure("maximumEnaQueueCount"),
    )
}

/// A launch of `instance_type` into `subnet_id` whose one interface sits on card [`CARD`] at the
/// primary device index and asks for `queues` ENA queues.
fn launch(instance_type: &str, subnet_id: &str, queues: i64) -> Vec<Param> {
    let card = CARD.to_string();
    let queues = queues.to_string();
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("InstanceType", instance_type),
    ];
    params.extend(launch_interface(
        1,
        &[
            ("DeviceIndex", PRIMARY_DEVICE_INDEX),
            ("SubnetId", subnet_id),
            ("NetworkCardIndex", card.as_str()),
            ("EnaQueueCount", queues.as_str()),
        ],
    ));
    params
}

/// The zones `DescribeInstanceTypeOfferings` reports `instance_type` as offered in, narrowed by
/// the filter a client knows the type by — the read a client makes before it launches.
async fn offered_in_zones(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> Vec<String> {
    let mut params = vec![param("LocationType", "availability-zone")];
    params.extend(filters(&[("instance-type", &[instance_type])]));
    let body = ok(case, router, "DescribeInstanceTypeOfferings", &params).await;
    let reported = elements(&body, "instanceType");
    assert!(
        !reported.is_empty() && reported.iter().all(|offered| offered == instance_type),
        "case {case:?}: the offerings of {instance_type} must be that type's alone, got {body}"
    );
    elements(&body, "location")
}

/// The instance ids `DescribeInstances` reports for `instance_type`, narrowed by the filter a
/// client knows the type by.
async fn instances_of_type(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeInstances",
        &filters(&[("instance-type", &[instance_type])]),
    )
    .await;
    elements(&body, "instanceId")
}

/// The `enaQueueCount` the PRIMARY attachment of `instance_id` reports — the attachment at device
/// index [`PRIMARY_DEVICE_INDEX`] of the interface the launch created — as `DescribeInstances`
/// answers it, or `None` where that attachment carries no count at all.
async fn primary_attachment_queue_count(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
) -> Option<String> {
    let body = ok(
        case,
        router,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    let parsed = document(case, &body);
    let attachment = parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "attachment")
        .find(|attachment| {
            child_text(*attachment, "deviceIndex").as_deref() == Some(PRIMARY_DEVICE_INDEX)
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: {instance_id} must report a primary attachment: {body}")
        });
    child(attachment, "enaQueueCount").map(|count| count.text().unwrap_or_default().to_string())
}

/// THE RULE: the published per-interface ceiling is what a launch's interface is held to, the
/// launch past it is refused and leaves nothing behind, and the launch at it reads its count back
/// off the primary attachment — every call answered from state, nothing polled but the launch's
/// own settling.
#[tokio::test]
async fn a_launchs_queue_count_is_refused_above_the_published_ceiling_and_read_back_at_it() {
    let (router, _engine) = emulator();
    let subnet = default_subnet("the default network", &router).await;

    // Every row is launched first, so the rows settle together rather than one after another.
    let mut launched: Vec<(String, i64, String)> = Vec::new();
    for instance_type in TYPES {
        let case = format!("{instance_type}: the queues of its primary interface");
        let (ceiling, pool) = published_queue_figures(&case, &router, instance_type).await;
        assert!(
            ceiling >= 1 && ceiling * 2 <= pool,
            "case {case:?}: the published ceiling {ceiling} must be a count the card serves, and \
             twice it must still be within the card's pool {pool}, so what refuses the row is the \
             per-interface ceiling alone"
        );

        // The read a client makes before it launches is answered too: the type is offered in the
        // zones of the Region this launch is placed in.
        let zones = offered_in_zones(&case, &router, instance_type).await;
        assert!(
            zones.iter().all(|zone| zone.starts_with(REGION)),
            "case {case:?}: {instance_type} must be offered in zones of {REGION}, got {zones:?}"
        );

        // ABOVE the ceiling: refused for the parameter, with the card and the published figure
        // named.
        let case_above = format!("{case} above the ceiling");
        let (status, body) = call(
            &router,
            REGION,
            "RunInstances",
            &launch(instance_type, &subnet, ceiling * 2),
        )
        .await;
        let expected = format!(
            "The ENA queue count for an interface on network card {CARD} exceeds the maximum \
             allowed value of {ceiling}"
        );
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            status, REFUSED,
            "case {case_above:?}: expected HTTP {REFUSED}, got {status} with code {code:?} and \
             message {message:?}"
        );
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, expected.as_str()),
            "case {case_above:?}: expected ({INVALID_PARAMETER_VALUE}, {expected:?}), got \
             ({code:?}, {message:?})"
        );
        let held = instances_of_type(&case_above, &router, instance_type).await;
        assert!(
            held.is_empty(),
            "case {case_above:?}: the refused launch left {held:?} behind"
        );

        // AT the ceiling: served, and the launch's own reply already carries the count it was
        // asked for on the attachment it made.
        let case_at = format!("{case} at the ceiling");
        let body = ok(
            &case_at,
            &router,
            "RunInstances",
            &launch(instance_type, &subnet, ceiling),
        )
        .await;
        let instance_id = elements(&body, "instanceId")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                panic!("case {case_at:?}: the launch must report an instance: {body}")
            });
        assert_eq!(
            elements(&body, "enaQueueCount"),
            vec![ceiling.to_string()],
            "case {case_at:?}: the launch must answer the count it was asked for on the \
             attachment it made, got {body}"
        );
        launched.push((instance_type.to_string(), ceiling, instance_id));
    }

    // ... and once each launch has settled, the count is what its primary attachment reports, the
    // one instance of that type being the one the served launch made.
    for (instance_type, ceiling, instance_id) in &launched {
        let case = format!("{instance_type}: the settled primary attachment of {instance_id}");
        poll_until_instance_state(&case, &router, REGION, instance_id, "running").await;
        let reported = primary_attachment_queue_count(&case, &router, instance_id).await;
        assert_eq!(
            reported.as_deref(),
            Some(ceiling.to_string().as_str()),
            "case {case:?}: expected the primary attachment to report {ceiling} ENA queues, got \
             {reported:?}"
        );
        let held = instances_of_type(&case, &router, instance_type).await;
        assert_eq!(
            held,
            vec![instance_id.clone()],
            "case {case:?}: the account must hold exactly the instance the served launch made"
        );
    }
}
