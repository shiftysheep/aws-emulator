// SPDX-License-Identifier: CC0-1.0

//! ENABLING the delegated RPKI setup of an IPAM internet registry association: the states that
//! move names, the messages they report, and the one writer that starts the move.
//!
//! "Enables Resource Public Key Infrastructure (RPKI) on an existing IPAM internet registry
//! association by providing BGP Public Key Infrastructure (BPKI) certificate details. After
//! enabling, you can create Route Origin Authorizations (ROAs) for prefixes registered with the
//! internet registry" (`EnableIpamInternetRegistryAssociation`): an association a create left
//! waiting ([`IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_PENDING_ENABLE`]) is handed the parent
//! handle and the parent BPKI trust anchor the registry answered the child request with, and the
//! setup then comes up — which is work AWS reports as under way, the
//! `IpamInternetRegistryAssociationState` catalog carrying both `enable-in-progress` and
//! `enable-complete`.
//!
//! So the enable leaves the association in the TRANSIENT state with the clock owing it the
//! terminal one, exactly as its creation does: a caller acting straight after the call still sees
//! `enable-in-progress`, and the ROA writes that need
//! [`IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_COMPLETE`] are refused with the state the
//! store actually holds it in until the move falls due.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// An association whose delegated RPKI setup is being brought up: the
/// `IpamInternetRegistryAssociationState` catalog's `enable-in-progress` member (the generated
/// catalog is `crate::ops::types::IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_VALUES`), the
/// TRANSIENT state `EnableIpamInternetRegistryAssociation` answers with.
pub const IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_IN_PROGRESS: &str =
    "enable-in-progress";

/// The `StateMessage` an association carries while its setup is being brought up — "a message
/// describing the current state of the internet registry association"
/// (`IpamInternetRegistryAssociation$StateMessage`), in this crate's own words.
pub const IPAM_INTERNET_REGISTRY_ASSOCIATION_ENABLE_IN_PROGRESS_MESSAGE: &str =
    "The delegated RPKI setup of the internet registry association is being enabled.";

/// The `StateMessage` an association carries once that setup is up, written by the clock that
/// owed the move ([`ComAmazonawsEc2Amazonec2State::materialize_due_transitions`], through
/// [`ipam_internet_registry_association_state_message`]).
pub const IPAM_INTERNET_REGISTRY_ASSOCIATION_ENABLE_COMPLETE_MESSAGE: &str =
    "The delegated RPKI setup of the internet registry association has been enabled.";

/// The `IpamInternetRegistryAssociationState`s an association's delegated RPKI setup may be
/// enabled FROM.
///
/// An association resting after its creation
/// ([`IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_PENDING_ENABLE`]) is the state the enable is
/// documented as acting on — "enables Resource Public Key Infrastructure (RPKI) on an existing
/// IPAM internet registry association" — and one whose enable did not take (`enable-failed`) is
/// the same request again, so both are admitted. Every other member of that catalog is either a
/// move still under way, a setup that is already up, or an association being disabled or
/// deleted, none of which this call can act on.
pub const ENABLEABLE_IPAM_INTERNET_REGISTRY_ASSOCIATION_STATES: &[&str] = &[
    IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_PENDING_ENABLE,
    IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_FAILED,
];

/// An association whose enable did not take: that catalog's `enable-failed` member. Nothing in
/// this emulator leaves one here — every enable it starts settles — but the state is one the API
/// publishes, so the set above names it rather than refusing a retry a real association could
/// make.
pub const IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_FAILED: &str = "enable-failed";

/// Whether an association in `state` can have its delegated RPKI setup enabled. See
/// [`ENABLEABLE_IPAM_INTERNET_REGISTRY_ASSOCIATION_STATES`].
pub fn ipam_internet_registry_association_state_is_enableable(state: &str) -> bool {
    ENABLEABLE_IPAM_INTERNET_REGISTRY_ASSOCIATION_STATES.contains(&state)
}

impl ComAmazonawsEc2Amazonec2State {
    /// Start enabling the delegated RPKI setup of the association `association_id` names, and
    /// answer it as the store then holds it — `None` when the account holds no such association
    /// and nothing was written.
    ///
    /// The ONE writer of that move, so what `EnableIpamInternetRegistryAssociation` answers is
    /// the stored record a later `DescribeIpamInternetRegistryAssociations` reports. The
    /// association is left in the NON-TERMINAL
    /// [`IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_IN_PROGRESS`] state with
    /// [`IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_COMPLETE`] owed one [`TRANSITION_DELAY`]
    /// later ([`PendingStateMove`], applied by [`Self::materialize_due_transitions`]), so nothing
    /// is slept for and the transient state is observable.
    ///
    /// The state message is stored text, so the one it replaces goes back to the store's byte
    /// budget and the new one is charged — the arrangement
    /// [`Self::begin_ipam_internet_registry_association_deletion`] keeps for the same member.
    pub fn begin_ipam_internet_registry_association_enablement(
        &mut self,
        association_id: &str,
    ) -> Option<IpamInternetRegistryAssociation> {
        let record = self
            .ipam_internet_registry_associations
            .get_mut(association_id)?;
        let message = IPAM_INTERNET_REGISTRY_ASSOCIATION_ENABLE_IN_PROGRESS_MESSAGE.to_string();
        let charged = message.len();
        let released = record.view.state_message.as_deref().map_or(0, str::len);
        record.view.state =
            Some(IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_IN_PROGRESS.to_string());
        record.view.state_message = Some(message);
        record.pending = Some(PendingStateMove::starting_now(
            IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_ENABLE_COMPLETE,
        ));
        let view = record.view.clone();
        self.release_stored_bytes(released);
        self.add_stored_bytes(charged);
        Some(view)
    }
}
