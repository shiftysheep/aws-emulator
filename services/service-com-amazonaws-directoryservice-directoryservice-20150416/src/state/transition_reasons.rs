// SPDX-License-Identifier: CC0-1.0

//! THE SENTENCES THIS SERVICE DESCRIBES A COMPLETED STATE CHANGE WITH: the wording a
//! `…StateReason` / `…StatusReason` member carries once the transition it describes has
//! been made.
//!
//! Directory Service models one of these members beside each status it reports and
//! documents it as what "describes a state change" for that resource
//! (`smithy_query(query="shape",shape="Certificate")` for the certificate's `StateReason`,
//! `smithy_query(query="shape",shape="LDAPSSettingInfo")` for `LDAPSStatusReason`). A
//! state change the service MADE is as much a state change as one that failed, so the
//! member is worded for the settled state too: a client that explains a resource's state to
//! an operator has the service's own sentence for it, and can tell a clean transition from
//! one it has to surface.
//!
//! Each sentence is FIXED text with no variable part, and is stated here once so the
//! transition that records it and the projection that reports it cannot disagree.

/// What `Certificate$StateReason` reports for a certificate the directory registered:
/// Directory Service's own sentence for the completed registration, carried beside the
/// settled `Registered` state ([`super::CERTIFICATE_STATE_REGISTERED`]).
pub const CERTIFICATE_REGISTERED_REASON: &str = "Certificate registered successfully.";

/// What `LDAPSSettingInfo$LDAPSStatusReason` reports for a setting an `EnableLDAPS`
/// activated: Directory Service's own sentence for the completed activation, carried beside
/// the settled `Enabled` status ([`super::LDAPS_STATUS_ENABLED`]).
pub const LDAPS_ENABLED_REASON: &str = "LDAPS is enabled successfully.";

/// What the same member reports for a setting a `DisableLDAPS` deactivated: Directory
/// Service's own sentence for the completed deactivation, carried beside the settled
/// `Disabled` status ([`super::LDAPS_STATUS_DISABLED`]).
///
/// Its text is the activation's with the other participle and WITHOUT a closing period,
/// which is how the service words this one: the two sentences are quoted here as the
/// service states each of them rather than regularised into one house style.
pub const LDAPS_DISABLED_REASON: &str = "LDAPS is disabled successfully";
