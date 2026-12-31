// SPDX-License-Identifier: CC0-1.0

//! The sending AUTHORIZATION a send names: which identity of the account a message's
//! addresses are used under.
//!
//! `SendEmailRequest$FromEmailAddressIdentityArn` and its bulk twin are "used only for
//! sending authorization. It is the ARN of the identity that is associated with the
//! sending authorization policy that permits you to use the email address specified in the
//! FromEmailAddress parameter", and `…$FeedbackForwardingEmailAddressIdentityArn` says the
//! same of the address bounce and complaint notifications are forwarded to. So each member
//! NAMES the identity the address beside it is used under, and three readings follow from
//! it:
//!
//! * the request ASSERTS that the address falls under the identity it names, so a pairing
//!   whose address the named identity would not authorise contradicts itself and is a
//!   defect of the request's own form, read off its two values alone
//!   ([`alignment_defect`]) and ahead of anything the account holds;
//! * the address is weighed on THAT identity rather than on whichever identity of the
//!   account covers it, and the authority a nominated identity lends is its OWN completed
//!   verification — an identity still working through its own verification holds no policy
//!   to lend, whatever domain covers it ([`send_is_authorised`]);
//! * the identity the send REFERENCES is the nominated one, and for a send that nominates
//!   none it is the identity the sender resolves to
//!   ([`super::resolved_sending_identity`]) — which for an address a verified domain
//!   identity covers is that domain.
//!
//! Stated once here for both send paths and for the verification-mail path, so no two of
//! them can disagree about which identity a send is authorised by. Every item is
//! re-exported from [`crate::state`], so a handler reaches it as `crate::state::…`.

use super::{ComAmazonawsSesv2SimpleemailserviceV2State, EmailIdentityRecord, IdentityKind};

/// The resource type an email identity's own ARN carries
/// ([`super::TENANT_RESOURCE_TYPES`]), which is the only kind of resource a
/// sending-authorization member can name: the member is documented with
/// `arn:aws:ses:<region>:<account>:identity/<identity>`.
const IDENTITY_RESOURCE_TYPE: &str = "identity";

/// The sending-authorization identity a send nominates for each address it is weighed on:
/// the sending identity's and the one the feedback address is used under, each `None` when
/// the request nominates none and the address stands on the account's own identities.
#[derive(Debug, Clone, Copy, Default)]
pub struct SendAuthorities<'a> {
    /// `FromEmailAddressIdentityArn`: the identity the `From` address is used under.
    pub sender: Option<&'a str>,
    /// `FeedbackForwardingEmailAddressIdentityArn`: the identity the feedback-forwarding
    /// address is used under.
    pub feedback_forwarding: Option<&'a str>,
}

/// The identity the ARN `identity_arn` names, as the Region `region` holds it, and `None`
/// when the value names no email identity this account holds there.
///
/// SES addresses an email identity as `identity/<identity>` in the resource field of its
/// ARN ([`super::ses_resource_of`]), so a value that is no SES resource ARN, or one naming a
/// resource of another kind, addresses no identity at all. An email identity is a REGIONAL
/// resource, so the ARN has to name a resource of the Region the call executes in, and the
/// lookup within it is Region-scoped like every other identity lookup of this surface
/// ([`ComAmazonawsSesv2SimpleemailserviceV2State::identity_in`]): an identity of another
/// Region authorises nothing here.
pub fn identity_named_by_arn<'store>(
    store: &'store ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    identity_arn: &str,
) -> Option<&'store EmailIdentityRecord> {
    let (resource_type, identity) = super::ses_resource_of(identity_arn)?;
    if resource_type != IDENTITY_RESOURCE_TYPE {
        return None;
    }
    if ::service_common::arn::region_of(identity_arn, super::ARN_NAMESPACE) != Some(region) {
        return None;
    }
    store.identity_in(region, identity)
}

/// Whether the identity `record` authorises the use of the mailbox `address`.
///
/// An address identity authorises itself and nothing else; a domain identity authorises
/// every address in that domain and in any of its subdomains ([`super::domain_covers`]) —
/// the same reach every lookup of a sender's identity resolves over
/// ([`ComAmazonawsSesv2SimpleemailserviceV2State::sending_identity_in`]), stated here for
/// the identity a request NAMES rather than for the one a lookup finds.
pub fn identity_authorises(record: &EmailIdentityRecord, address: &str) -> bool {
    identity_of_kind_authorises(record.identity_kind, &record.name, address)
}

/// Whether the identity NAMED `identity` authorises the use of the mailbox `address`,
/// read off the two values alone.
///
/// The same reach as [`identity_authorises`] for an identity no record is held for: which
/// reading applies is decided by the classification an identity's NAME carries
/// ([`IdentityKind::of`]), the one this service classifies every identity it is handed by.
/// Needed by the ALIGNMENT reading below, which weighs the pairing a request states and
/// therefore looks nothing up.
pub fn identity_name_authorises(identity: &str, address: &str) -> bool {
    let identity = super::addr_spec(identity);
    identity_of_kind_authorises(IdentityKind::of(identity), identity, address)
}

/// The one reading of "this identity authorises this mailbox", for an identity of kind
/// `kind` named `identity`.
fn identity_of_kind_authorises(kind: IdentityKind, identity: &str, address: &str) -> bool {
    let mailbox = super::addr_spec(address);
    match kind {
        IdentityKind::EmailAddress => super::identity_key(identity) == super::identity_key(mailbox),
        IdentityKind::Domain => super::domain_covers(
            &super::domain_key(super::identity_domain(identity)),
            &super::domain_key(super::identity_domain(mailbox)),
        ),
    }
}

/// The email identity a sending-authorization ARN NAMES, read off the value alone, and
/// `None` when the value addresses no email identity at all.
///
/// The member is documented as the ARN of an identity, which SES addresses as
/// `identity/<identity>` in the resource field of its ARN ([`super::ses_resource_of`]) —
/// so this is the name the request asserts its address is used under, whether or not any
/// account holds an identity under it.
fn identity_name_in_arn(identity_arn: &str) -> Option<&str> {
    let (resource_type, identity) = super::ses_resource_of(identity_arn)?;
    (resource_type == IDENTITY_RESOURCE_TYPE).then_some(identity)
}

/// How SES refuses an address a request pairs with a sending-authorization ARN that does
/// not name an identity the address falls under: the fixed text `The address '`,
/// `' does not align with the given ARN '` and `'.`, whose two variable parts are the
/// address and the ARN exactly as the request spelled them.
pub fn address_does_not_align(address: &str, identity_arn: &str) -> String {
    format!("The address '{address}' does not align with the given ARN '{identity_arn}'.")
}

/// What is wrong with the PAIRING of `address` and the sending-authorization ARN the
/// request states for it, or `None` when the two designate the same identity — a request
/// that nominates no identity for the address included.
///
/// A sending-authorization member is "the ARN of the identity that is associated with the
/// sending authorization policy that permits you to use the email address specified in the
/// FromEmailAddress parameter", so the request ASSERTS that the address falls under the
/// identity the ARN names ([`identity_name_authorises`]); an address the named identity
/// does not authorise makes the request contradict itself, which is a defect of its own
/// form. It is therefore read off the request's two values alone — no identity of any
/// account is looked up for it, since what the pairing says is wrong whatever either
/// account holds — and ahead of the verification check, which weighs identities the
/// account does hold ([`send_is_authorised`]).
pub fn alignment_defect(address: &str, identity_arn: Option<&str>) -> Option<String> {
    let identity_arn = identity_arn?;
    let identity = identity_name_in_arn(identity_arn)?;
    (!identity_name_authorises(identity, address))
        .then(|| address_does_not_align(address, identity_arn))
}

/// What is wrong with the pairings a SEND states between its addresses and the identities
/// it nominates for them, in the order the model lists the members, or `None` when every
/// pairing a request states holds ([`alignment_defect`]).
///
/// Both send paths read the same two pairings — the sending address with
/// `FromEmailAddressIdentityArn`, and the address feedback is forwarded to with
/// `FeedbackForwardingEmailAddressIdentityArn` — so the reading lives here once and
/// neither path can disagree with the other about which pairing a request may state. An
/// ARN nominated for an address the request does not name states no pairing at all, and
/// is weighed nowhere.
pub fn send_alignment_defect(
    sender: &str,
    authorities: SendAuthorities<'_>,
    feedback_forwarding: Option<&str>,
) -> Option<String> {
    alignment_defect(sender, authorities.sender).or_else(|| {
        alignment_defect(feedback_forwarding?, authorities.feedback_forwarding)
    })
}

/// The identity a send NOMINATES for `address`, and `None` when the ARN names no identity
/// of this Region that authorises the address.
///
/// The ARN states which identity's policy permits the address, so a value naming an
/// identity the address is not in permits nothing: the pairing of the two members is part of
/// what the request asserts ([`identity_authorises`]).
pub fn nominated_identity_in<'store>(
    store: &'store ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    address: &str,
    identity_arn: &str,
) -> Option<&'store EmailIdentityRecord> {
    identity_named_by_arn(store, region, identity_arn)
        .filter(|record| identity_authorises(record, address))
}

/// Whether this account may send `address` under the authority the request states for it.
///
/// Two readings of one rule, which is why the nominated and the unnominated address are
/// weighed differently:
///
/// * a send that NOMINATES an identity asserts that this identity's own policy permits the
///   address, so the authority weighed is that identity's OWN completed verification
///   ([`EmailIdentityRecord::verified_for_sending`]) — an identity whose own verification is
///   still running has no policy to lend, however it would itself be sendable from;
/// * a send that nominates none stands on the account's identities, where the authority is
///   the derived one every read and gate of this surface reports
///   ([`ComAmazonawsSesv2SimpleemailserviceV2State::verified_for_sending`]): an address
///   under a verified domain identity is sendable whatever the state of its own
///   verification.
pub fn send_is_authorised(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    address: &str,
    identity_arn: Option<&str>,
) -> bool {
    match identity_arn {
        Some(identity_arn) => nominated_identity_in(store, region, address, identity_arn)
            .is_some_and(|record| record.verified_for_sending),
        None => account_can_send_from(store, region, address),
    }
}

/// Whether this account may send mail from `address` on the authority of its OWN
/// identities, as the Region `region` holds them.
///
/// "You can only send email from verified email addresses or domains": the authority is
/// the identity of the account that covers the mailbox the value names
/// ([`ComAmazonawsSesv2SimpleemailserviceV2State::sending_identity_in`]) together with the
/// verification that identity holds
/// ([`ComAmazonawsSesv2SimpleemailserviceV2State::verified_for_sending`]) — so an address
/// identity stands on its own completed verification, a verified domain identity
/// authorises every mailbox in that domain and in its subdomains, an identity whose
/// verification was only asked for authorises nothing yet, and a mailbox no identity of
/// the account covers is not sendable at all. The value is read as the mailbox it names
/// ([`super::addr_spec`]), so a value carrying a display name is weighed on the address
/// inside it.
///
/// ONE reading of a verified sender, shared by every gate of this surface that asks
/// whether the account may send from an address, so a send, a template and a certificate
/// association cannot disagree about it.
pub fn account_can_send_from(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    address: &str,
) -> bool {
    store
        .sending_identity_in(region, super::addr_spec(address))
        .is_some_and(|record| store.verified_for_sending(record))
}
