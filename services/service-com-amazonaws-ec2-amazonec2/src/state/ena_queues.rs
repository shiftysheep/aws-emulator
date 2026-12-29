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

/// What the network card `network_card_index` of an instance of `instance_type` publishes, or
/// `None` for a type this service derives no facts for and for a card index the type has no
/// card at.
///
/// The ONE lookup every reading below projects from, so a card's published figures are read in
/// one place rather than once per figure.
fn published_network_card(instance_type: &str, network_card_index: i32) -> Option<NetworkCardInfo> {
    instance_type_info(instance_type)?
        .network_info?
        .network_cards?
        .into_iter()
        .find(|card| card.network_card_index == Some(network_card_index))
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
/// An operation names the order its own refusals are recorded taking, so the two readings of a
/// count are defined once and only the order is a fact of the caller.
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

/// Whether the ENA queue count `requested` is one an interface on the network card
/// `network_card_index` of an instance of `instance_type` may be given.
///
/// The ONE check of a requested count, asked by every operation that writes one — the attach,
/// the launch's interface entries and the attachment's own modify — so the three cannot hold a
/// count to different bounds. Two readings have to hold: the count is a power of two, because a
/// queue set is sized that way, and it is no larger than the queues the named card publishes for
/// one interface; a card that publishes no ceiling has none to hold the request to. Which of the
/// two is REPORTED when both are at fault is `reading`, the order that operation's own refusals
/// are recorded taking.
pub fn validate_ena_queue_count<E>(
    instance_type: &str,
    network_card_index: i32,
    requested: i32,
    reading: EnaQueueCountReading,
) -> Result<(), Scaffolded<E>> {
    // "The number of ENA queues": a queue set is sized in powers of two, so a count that is not
    // one — and a count of zero or below, which is no queue set either — names a configuration
    // the adapter cannot have.
    let count_shape = || {
        (requested < 1 || requested.count_ones() != 1)
            .then(ena_queue_count_not_a_power_of_two::<E>)
    };
    // And a card hands ONE interface at most the queues it publishes for one ("the maximum number
    // of the ENA queues for each interface").
    let card_ceiling = || {
        let maximum = ena_queue_limit_per_interface(instance_type, network_card_index)?;
        (requested > maximum).then(|| ena_queue_count_exceeds_maximum(network_card_index, maximum))
    };
    let refusal = match reading {
        EnaQueueCountReading::CountShape => count_shape().or_else(card_ceiling),
        EnaQueueCountReading::CardCeiling => card_ceiling().or_else(count_shape),
    };
    match refusal {
        Some(refusal) => Err(refusal),
        None => Ok(()),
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
        let default = card_default_ena_queue_count(instance_type, network_card_index);
        self.attached_network_interface_records(instance_id)
            .into_iter()
            .filter_map(|interface| interface.attachment.as_ref())
            .filter(|attachment| {
                attachment.network_card_index.unwrap_or(DEFAULT_NETWORK_CARD_INDEX)
                    == network_card_index
            })
            .map(|attachment| attachment.ena_queue_count.or(default).unwrap_or_default())
            .fold(0, i32::saturating_add)
    }
}
