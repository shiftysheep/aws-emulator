// SPDX-License-Identifier: CC0-1.0

//! The ENA QUEUES one network interface attachment is given: what the network card it sits on
//! publishes about them, and what a requested count is held to wherever one is written.
//!
//! "The number of ENA queues to be created with the instance"
//! (`AttachNetworkInterfaceRequest$EnaQueueCount`) is a count of hardware queues the card hands
//! the interface, so what the card publishes about its queues
//! (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`, `$MaximumEnaQueueCount` and
//! `$MaximumEnaQueueCountPerInterface`) is what any such count must fit: a power of two, no more
//! than one interface of that card may be given, and no more than the card still holds across
//! the interfaces attached to it.
//!
//! Every reading here comes off the ONE derivation of an instance type's facts
//! ([`instance_type_info`], which is what `DescribeInstanceTypes` publishes), so the ceiling a
//! request is refused by and the ceiling the describe publishes cannot disagree; and every
//! writer of a queue count — the attach, the launch and the attachment's own modify — asks
//! through [`validate_ena_queue_count`], so one rule answers for all three.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;
use crate::ops::types::RequestLaunchTemplateData;

/// The value `NetworkInfo$FlexibleEnaQueuesSupport` carries for a type whose queue count CAN be
/// changed — one of the two members of that enum, the one the catalog reports for such a type.
const FLEXIBLE_ENA_QUEUES_SUPPORTED: &str = "supported";

/// Every network card an instance of `instance_type` holds, or an empty list for a type this
/// service derives no facts for.
///
/// The ONE lookup the readings below project from, so a card's published figures are read in one
/// place rather than once per figure.
fn published_network_cards(instance_type: &str) -> Vec<NetworkCardInfo> {
    instance_type_info(instance_type)
        .and_then(|info| info.network_info)
        .and_then(|network| network.network_cards)
        .unwrap_or_default()
}

/// What the network card `network_card_index` of an instance of `instance_type` publishes, or
/// `None` for a type this service derives no facts for and for a card index the type has no
/// card at.
fn published_network_card(instance_type: &str, network_card_index: i32) -> Option<NetworkCardInfo> {
    published_network_cards(instance_type)
        .into_iter()
        .find(|card| card.network_card_index == Some(network_card_index))
}

/// How many network interfaces an instance of `instance_type` may hold, and how many MORE it may
/// hold once the ENA queue counts of those interfaces are given — or `None` for a type this
/// service derives no facts for.
///
/// Two published figures, read the way each is published. The interfaces of the instance are the
/// counts of its cards added up ("the maximum number of network interfaces for the network card",
/// `NetworkCardInfo$MaximumNetworkInterfaces`, a figure of ONE card: an interface is attached to
/// one card or another, so the cards' counts add up to the instance's). The additional ones are
/// "the number of additional network interfaces that can be attached to an INSTANCE when using
/// flexible Elastic Network Adapter (ENA) queues. This number is in addition to the base number
/// specified by `maximumNetworkInterfaces`" (`$AdditionalFlexibleNetworkInterfaces`) — a figure of
/// the INSTANCE, which every card of it reports alike, so the largest any card publishes IS that
/// figure and adding one card's to another's would count it twice.
///
/// The two are answered apart because only the second is conditional: the queues those interfaces
/// hold together are still the card's pool ([`ena_queue_pool_per_card`]), and the caller decides
/// whether the launch it is reading uses flexible queues at all.
///
/// A type whose cards publish no interface count of their own falls back to the instance's own
/// published total ([`network_interface_limit`]), the two being one figure read two ways.
pub fn published_network_interface_counts(instance_type: &str) -> Option<(i32, i32)> {
    let cards = published_network_cards(instance_type);
    let held = cards
        .iter()
        .filter_map(|card| card.maximum_network_interfaces)
        .fold(0, i32::saturating_add);
    let base = (held > 0)
        .then_some(held)
        .or_else(|| network_interface_limit(instance_type))?;
    let additional = cards
        .iter()
        .filter_map(|card| card.additional_flexible_network_interfaces)
        .max()
        .unwrap_or_default();
    Some((base, additional))
}

/// The most ENA queues ONE network interface on the network card `network_card_index` of an
/// instance of `instance_type` may be given, or `None` for a card that publishes no such
/// ceiling.
///
/// "The maximum number of the ENA queues for each interface"
/// (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`) is the figure AWS publishes for the
/// types whose queue count can be reconfigured at all (`NetworkInfo$FlexibleEnaQueuesSupport`),
/// and it is per CARD: the cards of one instance need not publish the same ceiling.
pub fn ena_queue_limit_per_interface(instance_type: &str, network_card_index: i32) -> Option<i32> {
    published_network_card(instance_type, network_card_index)?.maximum_ena_queue_count_per_interface
}

/// The ENA queues that whole network card holds across the interfaces attached to it, or `None`
/// for a card that publishes no total of its own.
///
/// "The maximum number of the ENA queues" (`NetworkCardInfo$MaximumEnaQueueCount`) is the POOL a
/// card hands its interfaces out of: an interface is given queues from it and gives them back
/// when it is detached, so the counts of the interfaces one card holds add up to no more than
/// this.
pub fn ena_queue_pool_per_card(instance_type: &str, network_card_index: i32) -> Option<i32> {
    published_network_card(instance_type, network_card_index)?.maximum_ena_queue_count
}

/// The ENA queues one interface of that card is given when nothing asks for a count, or `None`
/// for a card this service derives no facts for.
///
/// "The default number of the ENA queues for each interface"
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`), which is what an attachment that named
/// no count takes out of the card's pool.
pub fn card_default_ena_queue_count(instance_type: &str, network_card_index: i32) -> Option<i32> {
    published_network_card(instance_type, network_card_index)?.default_ena_queue_count_per_interface
}

/// How EC2 refuses a queue count asked for on a type whose queue count cannot be changed: fixed
/// text with NO variable part — what is wrong is that a count was given at all for a type whose
/// adapter takes none, rather than the count itself or anything the type publishes.
///
/// WHICH fixed text is a fact of the caller, the way the order of the two readings below is: a
/// LAUNCH is recorded answering this in the `cannot` wording and an ATTACHMENT write in the
/// `can't` one, so the sentence is chosen by `reading` and defined once here.
pub fn ena_queue_count_not_configurable<E>(reading: EnaQueueCountReading) -> Scaffolded<E> {
    invalid_parameter_value(match reading {
        EnaQueueCountReading::CountShape => {
            "You can't specify ENA queue counts if the instance type does not support flexible \
             ENA queues"
        }
        EnaQueueCountReading::CardCeiling => {
            "You cannot specify ENA queue counts if the instance type does not support flexible \
             ENA queues"
        }
    })
}

/// How EC2 refuses an interface whose ENA queue count is above what one interface on that
/// network card may be given: fixed text around the CARD the interface sits on and the ceiling
/// that card publishes, naming neither the interface nor the count the request asked for.
///
/// The ONE definition of that sentence, so the attach, the launch and every later writer of an
/// attachment's queue count word the same refusal; both variable parts come from the request and
/// from the instance type's published facts ([`ena_queue_limit_per_interface`]), so a type whose
/// ceiling differs is refused with its own figure.
pub fn ena_queue_count_exceeds_maximum<E>(network_card_index: i32, maximum: i32) -> Scaffolded<E> {
    invalid_parameter_value(format!(
        "The ENA queue count for an interface on network card {network_card_index} exceeds the \
         maximum allowed value of {maximum}"
    ))
}

/// And how it refuses a RESIZE to a type whose cards cannot carry the queues an interface the
/// instance already holds was given: what is wrong is the pairing of the stored count with the type
/// the request asks for, so the sentence names that type beside the card and the figure it
/// publishes.
///
/// A sentence of its own rather than the one above: the request that earns this names no queue
/// count at all, the count being one an earlier attach or launch wrote, so the refusal is about the
/// instance type the resize asks for. Both figures come from the request and from that type's
/// published facts.
pub fn ena_queue_count_above_instance_type_maximum<E>(
    network_card_index: i32,
    maximum: i32,
    instance_type: &str,
) -> Scaffolded<E> {
    invalid_parameter_value(format!(
        "The ENA queue count configured for an interface on network card {network_card_index} \
         exceeds the maximum allowed value of {maximum} for instance type '{instance_type}'"
    ))
}

/// And how it refuses a count the hardware cannot be configured with at all: an ENA queue count
/// is a power of two, so a count between two of them names a queue set no interface could be
/// given.
///
/// Fixed text with NO variable part: what is wrong is the count itself rather than anything the
/// card or the interface publishes, so the sentence names neither — and it is the same wherever
/// a queue count is written.
pub fn ena_queue_count_not_a_power_of_two<E>() -> Scaffolded<E> {
    invalid_parameter_value("The ENA queue count specified must be a power of 2")
}

/// And how it refuses an attachment the card has no queues left for: the counts of the
/// interfaces one card holds add up to at most the queues that card publishes
/// ([`ena_queue_pool_per_card`]), so an attachment that would take the total past it is refused
/// until an interface gives its queues back.
///
/// The same sentence as the per-interface ceiling above, about the CARD rather than about one
/// interface of it: what is exceeded is the pool the card hands out, so the card and the total
/// it publishes are the two variable parts.
pub fn ena_queue_pool_exhausted<E>(network_card_index: i32, maximum: i32) -> Scaffolded<E> {
    invalid_parameter_value(format!(
        "The sum of ENA queue counts for all interfaces on network card {network_card_index} \
         exceeds the maximum allowed value of {maximum}"
    ))
}

/// WHICH of the two readings of a requested queue count answers when both hold: a count that is
/// above the card's ceiling AND is no power of two is refused for one of the two, and the
/// operations that write a count do not pick the same one.
///
/// An operation names the order its own refusals are recorded taking — and, with it, the wording
/// its refusal of a type that takes no count at all carries
/// ([`ena_queue_count_not_configurable`]) — so the readings of a count are defined once and only
/// the order is a fact of the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnaQueueCountReading {
    /// What the count IS, first: an attachment write (`AttachNetworkInterface`,
    /// `ModifyNetworkInterfaceAttribute`) reports a count that is no queue set for its shape
    /// even where it also passes the card's ceiling.
    CountShape,
    /// What the CARD publishes, first: a launch (`RunInstances`) reports the ceiling its network
    /// card hands one interface, a count above it being held to that figure whatever its shape.
    CardCeiling,
}

/// Whether `count` is a set of ENA queues an interface could be given at all.
///
/// "The number of ENA queues": a queue set is sized in powers of two, so a count that is not one —
/// and a count of zero or below, which is no queue set either — names a configuration the adapter
/// cannot have. The ONE reading of what a count IS, so the writers that check a card's figures too
/// and the launch template that checks nothing else cannot disagree about it.
fn is_a_queue_set(count: i32) -> bool {
    count >= 1 && count.count_ones() == 1
}

/// Whether the ENA queue count `requested` is one an interface on the network card
/// `network_card_index` of an instance of `instance_type` may be given.
///
/// One count, asked by the operations that write exactly one — the attach and the attachment's own
/// modify. The reading itself is [`validate_ena_queue_counts`] below, which answers for a SET of
/// them, so one count and many cannot be held to different bounds.
pub fn validate_ena_queue_count<E>(
    instance_type: &str,
    network_card_index: i32,
    requested: i32,
    reading: EnaQueueCountReading,
) -> Result<(), Scaffolded<E>> {
    validate_ena_queue_counts(
        instance_type,
        &[(network_card_index, Some(requested))],
        reading,
    )
}

/// Whether the ENA queue counts a request asks for across the interfaces it names are counts those
/// interfaces may be given.
///
/// `requested` is one entry per interface the request would give the instance, each the network
/// card it lands on and the count it asks for — `None` where the entry asks for none, which takes
/// the queues that card gives an interface by default ([`card_default_ena_queue_count`]).
///
/// The ONE check of a requested count, asked by every operation that writes one — the attach, the
/// launch's interface entries and the attachment's own modify — so none of them can hold a count to
/// different bounds. Two readings have to hold:
///
/// 1. the type's queue count is configurable at all ("indicates whether changing the number of ENA
///    queues is supported", `NetworkInfo$FlexibleEnaQueuesSupport`), there being no configuration
///    for a count to name otherwise;
/// 2. each count is a set of queues ([`is_a_queue_set`]) and is no larger than the queues the card
///    it lands on publishes for ONE interface — a card that publishes no ceiling has none to hold
///    the request to. Which of the two is REPORTED when both are at fault is `reading`, the order
///    that operation's own refusals are recorded taking.
///
/// What the counts of the entries on one card come to TOGETHER is the pool that card hands out
/// ([`ena_queue_pool_per_card`]), which the caller asks once every entry has been read, the
/// interfaces an entry takes being settled by then.
///
/// A request that asks for NO count writes none, so there is nothing to hold to a bound. Everything
/// the readings need is read off the type's published facts ONCE, whatever the length of
/// `requested`: the figures are the same for every entry, so the cost of this check is one
/// derivation plus one pass over the entries.
pub fn validate_ena_queue_counts<E>(
    instance_type: &str,
    requested: &[(i32, Option<i32>)],
    reading: EnaQueueCountReading,
) -> Result<(), Scaffolded<E>> {
    if requested.iter().all(|(_, count)| count.is_none()) {
        return Ok(());
    }
    let network = instance_type_info(instance_type).and_then(|info| info.network_info);
    // A type whose queues are FIXED takes no requested count at all: the pairing of the count with
    // the type is what is refused — before either bound below, neither of which such a type
    // publishes.
    let flexible = network
        .as_ref()
        .and_then(|network| network.flexible_ena_queues_support.as_deref())
        .is_some_and(|support| support == FLEXIBLE_ENA_QUEUES_SUPPORTED);
    if !flexible {
        return Err(ena_queue_count_not_configurable(reading));
    }
    let cards = network
        .and_then(|network| network.network_cards)
        .unwrap_or_default();
    let card = |network_card_index: i32| {
        cards
            .iter()
            .find(|card| card.network_card_index == Some(network_card_index))
    };
    for (network_card_index, count) in requested {
        let Some(count) = *count else {
            continue;
        };
        // What the count IS, through the one reading of that ([`is_a_queue_set`]).
        let count_shape = || (!is_a_queue_set(count)).then(ena_queue_count_not_a_power_of_two::<E>);
        // And a card hands ONE interface at most the queues it publishes for one ("the maximum
        // number of the ENA queues for each interface").
        let card_ceiling = || {
            let maximum = card(*network_card_index)?.maximum_ena_queue_count_per_interface?;
            (count > maximum)
                .then(|| ena_queue_count_exceeds_maximum(*network_card_index, maximum))
        };
        let refusal = match reading {
            EnaQueueCountReading::CountShape => count_shape().or_else(card_ceiling),
            EnaQueueCountReading::CardCeiling => card_ceiling().or_else(count_shape),
        };
        if let Some(refusal) = refusal {
            return Err(refusal);
        }
    }
    Ok(())
}

/// Whether the ENA queue counts a LAUNCH TEMPLATE's parameters carry are counts an interface could
/// be given at all.
///
/// A template holds launch PARAMETERS rather than an instance, so what it is held to is what a
/// count IS: an ENA queue count is a power of two ([`ena_queue_count_not_a_power_of_two`]), and a
/// value that is no queue set at all could never be applied to any interface of any type. What a
/// count is held to by the CARD it would land on — the ceiling one interface may be given and the
/// pool that card hands out — is a fact of the instance the parameters are launched as, so it is
/// the LAUNCH that reads it: a template may hold a count a wide type serves and a narrow one does
/// not.
pub fn validate_launch_template_ena_queue_counts<E>(
    data: &RequestLaunchTemplateData,
) -> Result<(), Scaffolded<E>> {
    match data
        .network_interfaces
        .iter()
        .flatten()
        .filter_map(|interface| interface.ena_queue_count)
        .any(|count| !is_a_queue_set(count))
    {
        true => Err(ena_queue_count_not_a_power_of_two()),
        false => Ok(()),
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// The ENA queues the interfaces already attached to the network card `network_card_index`
    /// of the instance `instance_id` hold together.
    ///
    /// A READ ONLY. Each attachment holds the count it was made with, and one that named none
    /// holds the queues the card gives an interface by default
    /// ([`card_default_ena_queue_count`]) — AWS publishing that member for every instance type —
    /// so the pool a card has left is what it publishes less this. An attachment that has
    /// reached `detached` holds nothing and is not counted
    /// ([`Self::attached_network_interface_records`] is what says which interfaces an instance
    /// holds), which is how a detach gives its queues back.
    pub fn ena_queues_held_on_network_card(
        &self,
        instance_id: &str,
        instance_type: &str,
        network_card_index: i32,
    ) -> i32 {
        self.ena_queues_held_on_network_card_excluding(
            instance_id,
            instance_type,
            network_card_index,
            "",
        )
    }

    /// The same count with ONE interface left out: the queues the card holds BESIDE the ones
    /// `excluded_interface_id` holds.
    ///
    /// A READ ONLY. What an operation that REPLACES one interface's count needs: the interface
    /// being written gives its own queues back before it takes the new count, so the pool it is
    /// held to is the card's total less what every OTHER interface on that card holds.
    pub fn ena_queues_held_on_network_card_excluding(
        &self,
        instance_id: &str,
        instance_type: &str,
        network_card_index: i32,
        excluded_interface_id: &str,
    ) -> i32 {
        let default = card_default_ena_queue_count(instance_type, network_card_index);
        self.attached_network_interface_records(instance_id)
            .into_iter()
            .filter(|interface| {
                interface.network_interface_id.as_deref() != Some(excluded_interface_id)
            })
            .filter_map(|interface| interface.attachment.as_ref())
            .filter(|attachment| {
                attachment.network_card_index.unwrap_or(DEFAULT_NETWORK_CARD_INDEX)
                    == network_card_index
            })
            .map(|attachment| attachment.ena_queue_count.or(default).unwrap_or_default())
            .fold(0, i32::saturating_add)
    }
}
