// SPDX-License-Identifier: CC0-1.0

//! What a launch's network interfaces may ask ONE NETWORK CARD for, driven end to end over the
//! wire the service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! THE RULES under test, each a published fact of the card the interfaces sit on
//! (`DescribeInstanceTypes` is what publishes them, and every figure a case is held to is read
//! back off that call rather than written here):
//!
//! 1. the queues the interfaces of ONE card ask for TOGETHER are held to the pool that card hands
//!    out ("the maximum number of the ENA queues", `NetworkCardInfo$MaximumEnaQueueCount`) — an
//!    interface that names a count takes that count and one that names none takes the card's
//!    default ("the default number of the ENA queues for each interface",
//!    `$DefaultEnaQueueCountPerInterface`) — and a launch past it is refused for the parameter,
//!    naming the card and that total;
//! 2. how many interfaces a launch may name is the card's own count ("the maximum number of
//!    network interfaces for the network card", `$MaximumNetworkInterfaces`) PLUS the interfaces
//!    it takes beyond them for the case where their queue counts are given ("the number of
//!    additional network interfaces that can be attached to an instance when using flexible
//!    Elastic Network Adapter (ENA) queues. This number is in addition to the base number
//!    specified by `maximumNetworkInterfaces`", `$AdditionalFlexibleNetworkInterfaces`), the
//!    queues those interfaces then draw being rule 1's business;
//! 3. the count ONE interface asks for is held to what the card hands one ("the maximum number of
//!    the ENA queues for each interface", `$MaximumEnaQueueCountPerInterface`).
//!
//! Every refusal is read BEFORE the `DryRun` verdict — "if you have the required permissions, the
//! error response is DryRunOperation" (`RunInstancesRequest$DryRun`) says the request WOULD HAVE
//! SUCCEEDED — so each refused case is sent twice, with the flag and without it, and each case
//! that is within the published figures is answered the verdict. The rows differ along the
//! instance type and so along every figure the rule names: the pool, the default, the ceiling and
//! the interfaces of the card. Nothing here waits on a clock.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, described_instance_type, emulator, error_code, error_message, launch_interface,
    reported_network_cards, required_instance_type_member,
};
use super::wire::{param, Param};

/// The Region every call here is signed for: the account's default VPC and its default subnets
/// are seeded for it, so a launch that names no network of its own is still placed.
const REGION: &str = "us-east-1";

/// The AMI every launch here runs from.
const AMI: &str = "ami-0123456789abcdef0";

/// The status EC2 answers a refused launch with.
const REFUSED: u16 = 400;

/// The status the dry-run verdict is carried on.
const VERDICT_STATUS: u16 = 412;

/// What EC2 answers a dry run that would have gone on.
const VERDICT_CODE: &str = "DryRunOperation";

/// EC2's code for a value a parameter cannot hold.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for a request that would take a resource past the attachments it can hold.
const ATTACHMENT_LIMIT_EXCEEDED: &str = "AttachmentLimitExceeded";

/// The network card every launch below places its interfaces on: "the default is network card
/// index 0" (`InstanceNetworkInterfaceSpecification$NetworkCardIndex`).
const CARD: i64 = 0;

/// What the card [`CARD`] of one instance type publishes about its interfaces and their ENA
/// queues, read off `DescribeInstanceTypes` so no figure below is written twice.
#[derive(Debug, Clone, Copy)]
struct PublishedCard {
    /// `NetworkCardInfo$MaximumNetworkInterfaces`.
    interfaces: i64,
    /// `NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`.
    additional: i64,
    /// `NetworkCardInfo$MaximumEnaQueueCount`, the pool the card hands out.
    pool: i64,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    default_queues: i64,
    /// `NetworkCardInfo$MaximumEnaQueueCountPerInterface`.
    per_interface: i64,
}

impl PublishedCard {
    /// How many interfaces a launch of the type may name: the card's own count and the ones it
    /// takes beyond them once their queue counts are given.
    fn interface_ceiling(&self) -> i64 {
        self.interfaces + self.additional
    }
}

/// What the type's card [`CARD`] publishes, as the service itself reports it.
async fn published_card(case: &str, router: &MultiServiceRouter, instance_type: &str) -> PublishedCard {
    let body = described_instance_type(case, router, REGION, instance_type).await;
    let cards = reported_network_cards(case, &body);
    let index = usize::try_from(CARD).expect("the default card index is not negative");
    let card = cards
        .get(index)
        .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no network card {CARD}"));
    let figure = |member: &str| -> i64 {
        let text = card.get(member).unwrap_or_else(|| {
            panic!("case {case:?}: {instance_type} publishes no <{member}> on card {CARD}, got {card:?}")
        });
        text.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: <{member}> of {instance_type} must be a number, got {text:?}")
        })
    };
    let published = PublishedCard {
        interfaces: figure("maximumNetworkInterfaces"),
        additional: figure("additionalFlexibleNetworkInterfaces"),
        pool: figure("maximumEnaQueueCount"),
        default_queues: figure("defaultEnaQueueCountPerInterface"),
        per_interface: figure("maximumEnaQueueCountPerInterface"),
    };
    // The instance's own published total is the same figure read over its cards, so a type whose
    // cards and whose instance disagree would hold a launch to two ceilings at once.
    let instance_total = required_instance_type_member(
        case,
        &body,
        &["networkInfo", "maximumNetworkInterfaces"],
    );
    assert!(
        instance_total
            .parse::<i64>()
            .is_ok_and(|total| total >= published.interfaces),
        "case {case:?}: {instance_type} publishes {instance_total:?} interfaces for the instance, \
         below the {} of its card {CARD}",
        published.interfaces
    );
    published
}

/// The members every launch below carries beside the interfaces its case is about.
fn launch(instance_type: &str, interfaces: &[Param]) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("InstanceType", instance_type),
    ];
    params.extend_from_slice(interfaces);
    params
}

/// `count` interface entries on the card [`CARD`], each at a device index of its own and each
/// asking for `queues` ENA queues — or, where `queues` is `None`, naming no count at all, so the
/// card's default answers for it.
fn interfaces(count: i64, queues: Option<i64>) -> Vec<Param> {
    interfaces_asking(&vec![queues; usize::try_from(count).unwrap_or(0)])
}

/// One interface entry on the card [`CARD`] per element of `queues`, each at a device index of
/// its own: an entry whose element names a count asks for it, and one whose element is `None`
/// names no count at all, so the card's default answers for it.
fn interfaces_asking(queues: &[Option<i64>]) -> Vec<Param> {
    queues
        .iter()
        .enumerate()
        .flat_map(|(position, queues)| {
            let device_index = position.to_string();
            let card = CARD.to_string();
            let mut members = vec![("DeviceIndex", device_index), ("NetworkCardIndex", card)];
            if let Some(queues) = queues {
                members.push(("EnaQueueCount", queues.to_string()));
            }
            let members: Vec<(&str, &str)> = members
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            launch_interface(position + 1, &members)
        })
        .collect()
}

/// Call `RunInstances` with `params`, with the flag and without it, and answer what each call
/// reported as `(status, code, message)`.
async fn both_ways(case: &str, params: &[Param]) -> [(u16, String, String); 2] {
    let mut answers = Vec::with_capacity(2);
    for dry_run in [false, true] {
        let (router, _engine) = emulator();
        let mut sent = params.to_vec();
        if dry_run {
            sent.push(param("DryRun", "true"));
        }
        let (status, body) = call(&router, REGION, "RunInstances", &sent).await;
        assert!(
            !body.is_empty(),
            "case {case:?} (DryRun={dry_run}): the call must be answered a body"
        );
        answers.push((status, error_code(&body), error_message(&body)));
    }
    [answers[0].clone(), answers[1].clone()]
}

/// Assert that both the probe and the real call were refused with `code` and `message`.
fn refused_both_ways(case: &str, answers: &[(u16, String, String); 2], code: &str, message: &str) {
    for (dry_run, (status, reported_code, reported_message)) in answers.iter().enumerate() {
        let probe = dry_run == 1;
        assert_eq!(
            *status, REFUSED,
            "case {case:?} (DryRun={probe}): expected HTTP {REFUSED}, got {status} with code \
             {reported_code:?} and message {reported_message:?}"
        );
        assert_eq!(
            reported_code, code,
            "case {case:?} (DryRun={probe}): expected {code}, got {reported_code:?} with message \
             {reported_message:?}"
        );
        assert_eq!(
            reported_message, message,
            "case {case:?} (DryRun={probe}): expected {message:?}, got {reported_message:?}"
        );
    }
}

/// Probe `params` and assert the launch was answered the verdict: nothing the service holds the
/// request to is at fault.
async fn answered_the_verdict(case: &str, router: &MultiServiceRouter, params: &[Param]) {
    let mut sent = params.to_vec();
    sent.push(param("DryRun", "true"));
    let (status, body) = call(router, REGION, "RunInstances", &sent).await;
    let code = error_code(&body);
    let message = error_message(&body);
    assert_eq!(
        status, VERDICT_STATUS,
        "case {case:?}: expected HTTP {VERDICT_STATUS}, got {status} with code {code:?} and \
         message {message:?}"
    );
    assert_eq!(
        code, VERDICT_CODE,
        "case {case:?}: expected {VERDICT_CODE}, got {code:?} with message {message:?}"
    );
}

/// The instance types these suites run over: every one publishes a card pool, a per-interface
/// ceiling and interfaces of its own, and they differ in all of them — two widths of one network
/// optimized family, one of its siblings, and a width whose card takes no additional interface at
/// all (the control for rule 2).
const TYPES: [&str; 4] = [
    "m6in.16xlarge",
    "m6in.12xlarge",
    "c6in.8xlarge",
    "m6in.4xlarge",
];

/// RULE 1: the ENA queues the interfaces of one card ask for TOGETHER are held to the pool that
/// card publishes — a launch at it is answered the verdict, and one past it is refused for the
/// parameter, with the card and the pool named, whether or not the flag is set.
#[tokio::test]
async fn the_queues_a_cards_interfaces_ask_for_together_are_held_to_its_published_pool() {
    for instance_type in TYPES {
        let case = format!("{instance_type}: the queues of one card");
        let (router, _engine) = emulator();
        let card = published_card(&case, &router, instance_type).await;
        // The interfaces the card's whole pool is handed to at the count it gives one interface
        // by default, which is what the published pool is the queues OF.
        let at_the_pool = card.pool / card.default_queues;
        assert_eq!(
            at_the_pool * card.default_queues,
            card.pool,
            "case {case:?}: the pool {} must be the queues of whole interfaces of {}",
            card.pool,
            card.default_queues
        );
        assert!(
            at_the_pool >= 2 && at_the_pool <= card.interface_ceiling(),
            "case {case:?}: the {at_the_pool} interfaces the pool is handed to must be at least \
             two and within the {} the card takes",
            card.interface_ceiling()
        );
        // The count that takes ONE of those interfaces past the card's share of the pool without
        // passing the ceiling one interface may be given: the set then asks the card for its pool
        // and one interface's default more.
        let over = card.default_queues * 2;
        assert!(
            over <= card.per_interface,
            "case {case:?}: twice the default {} must still be within the {} one interface may be \
             given",
            card.default_queues,
            card.per_interface
        );
        let past_the_pool = format!(
            "The sum of ENA queue counts for all interfaces on network card {CARD} exceeds the \
             maximum allowed value of {}",
            card.pool
        );

        // AT the pool: nothing is at fault, so the probe is answered the verdict.
        let case_at = format!("{case} at the pool");
        let params = launch(instance_type, &interfaces(at_the_pool, Some(card.default_queues)));
        answered_the_verdict(&case_at, &router, &params).await;

        // One interface of that same set asking for twice the default: the set is past the pool,
        // so it is refused for the parameter, with the card and its pool named.
        let case_past = format!("{case} one interface past the pool");
        let mut asked = vec![Some(card.default_queues); usize::try_from(at_the_pool).unwrap_or(0)];
        asked[0] = Some(over);
        let params = launch(instance_type, &interfaces_asking(&asked));
        let answers = both_ways(&case_past, &params).await;
        refused_both_ways(
            &case_past,
            &answers,
            INVALID_PARAMETER_VALUE,
            &past_the_pool,
        );

        // And the same set with NO count on the other entries: an interface that names none takes
        // the card's default out of the pool, so the sum is the same and so is the refusal.
        let case_default = format!("{case} one interface past the pool beside entries naming none");
        let mut asked = vec![None; usize::try_from(at_the_pool).unwrap_or(0)];
        asked[0] = Some(over);
        let params = launch(instance_type, &interfaces_asking(&asked));
        let answers = both_ways(&case_default, &params).await;
        refused_both_ways(
            &case_default,
            &answers,
            INVALID_PARAMETER_VALUE,
            &past_the_pool,
        );
    }
}

/// RULE 2: a launch may name every interface the card publishes PLUS the ones it takes beyond
/// them for interfaces whose queue counts are given — so a set of that many is answered the
/// verdict, and only one past it is refused, whether or not the entries name a count.
#[tokio::test]
async fn a_launch_may_name_the_cards_interfaces_and_its_additional_flexible_ones() {
    for instance_type in TYPES {
        let case = format!("{instance_type}: the interfaces of one card");
        let (router, _engine) = emulator();
        let card = published_card(&case, &router, instance_type).await;
        let ceiling = card.interface_ceiling();
        // One queue each, so the set is held to the interface count alone: the queues it asks the
        // card for together are far below the pool.
        let queues = 1;
        assert!(
            queues <= card.per_interface && ceiling * queues <= card.pool,
            "case {case:?}: one queue per interface must be within the ceiling {} and the pool {}",
            card.per_interface,
            card.pool
        );

        let case_at = format!("{case} at the published count");
        let params = launch(instance_type, &interfaces(ceiling, Some(queues)));
        answered_the_verdict(&case_at, &router, &params).await;

        let case_past = format!("{case} one interface past the published count");
        let params = launch(instance_type, &interfaces(ceiling + 1, Some(queues)));
        let answers = both_ways(&case_past, &params).await;
        refused_both_ways(
            &case_past,
            &answers,
            ATTACHMENT_LIMIT_EXCEEDED,
            &format!(
                "Interface count {} exceeds the limit for {instance_type}",
                ceiling + 1
            ),
        );

        // The same count of interfaces with no queue count on any of them: the additional
        // interfaces are the type's whether or not a launch names counts, so the ceiling is the
        // same — what the counts bear on is the POOL those interfaces draw from, which an entry
        // naming none takes the card's default out of (rule 1 above).
        if card.additional > 0 {
            let case_plain = format!("{case} at the published count with no queue counts named");
            let params = launch(instance_type, &interfaces(ceiling + 1, None));
            let answers = both_ways(&case_plain, &params).await;
            refused_both_ways(
                &case_plain,
                &answers,
                ATTACHMENT_LIMIT_EXCEEDED,
                &format!(
                    "Interface count {} exceeds the limit for {instance_type}",
                    ceiling + 1
                ),
            );
        }
    }
}

/// RULE 3: ONE interface is held to the queues its card hands one, on every family that
/// publishes that ceiling — including the sixth generation Intel memory optimized family, whose
/// adapter is the one its siblings on the same host publish.
///
/// The rows are four widths of that family, each held to its own published figure rather than to
/// one literal: the ceiling climbs with the size until it reaches the adapter's own.
#[tokio::test]
async fn one_interface_is_held_to_the_queues_its_card_hands_one() {
    for instance_type in ["r6i.large", "r6i.xlarge", "r6i.4xlarge", "r6i.16xlarge"] {
        let case = format!("{instance_type}: the queues of one interface");
        let (router, _engine) = emulator();
        let card = published_card(&case, &router, instance_type).await;

        // AT the published ceiling, on the one interface: within the pool too, so the probe is
        // answered the verdict.
        assert!(
            card.per_interface <= card.pool,
            "case {case:?}: the ceiling {} one interface may be given cannot exceed the card's \
             pool {}",
            card.per_interface,
            card.pool
        );
        let case_at = format!("{case} at the ceiling");
        let params = launch(instance_type, &interfaces(1, Some(card.per_interface)));
        answered_the_verdict(&case_at, &router, &params).await;

        // One queue above it: refused for the parameter, with the card and the ceiling named,
        // whether or not the flag is set.
        let case_above = format!("{case} one queue above the ceiling");
        let params = launch(instance_type, &interfaces(1, Some(card.per_interface + 1)));
        let answers = both_ways(&case_above, &params).await;
        refused_both_ways(
            &case_above,
            &answers,
            INVALID_PARAMETER_VALUE,
            &format!(
                "The ENA queue count for an interface on network card {CARD} exceeds the maximum \
                 allowed value of {}",
                card.per_interface
            ),
        );
    }
}

