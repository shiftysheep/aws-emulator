// SPDX-License-Identifier: CC0-1.0

//! What this API holds a caller-supplied ARN to, read by every handler BEFORE it consults
//! `crate::state`.
//!
//! The modelled `Arn` shape bounds only the characters and the length of the value a member
//! carries — `@length 1..255`, `@pattern ^[A-Za-z0-9:.\/_-]*$`
//! (`smithy_query(query="shape", shape="Arn", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`)
//! — so a value that names no resource of this API at all satisfies it and reaches the
//! handler. Route 53 ARC decides whether the value IS an ARN of the resource the member
//! documents before it decides whether that resource exists: a value that is not one is a
//! permanent CALLER error, refused on the input with `ValidationException` (HTTP 400) and the
//! sentence the boundary refusal of the same member already states
//! ([`super::refusal::arn_message`]) — `Invalid <Resource> arn` for a value that addresses
//! that resource without being a well-formed ARN of one, and the fixed sentence for a
//! resource ARN that could not be read at all for everything else.
//!
//! It is never the not-found class: `ResourceNotFoundException` says a resource is missing,
//! which a client answers by re-resolving its control panel or failing over to another
//! cluster endpoint — a retry loop a caller bug must not enter. So the two refusals are kept
//! apart here, in front of every lookup, and only a value that names a resource of the right
//! KIND is looked up at all.
//!
//! Which values are read: every ARN-bearing member of this model, the same set the boundary
//! rewording covers ([`super::refusal`]) — `RoutingControlArn` on the get and both updates
//! and on a batch entry ([`ROUTING_CONTROL`]), the listing's `ControlPanelArn` filter
//! ([`CONTROL_PANEL`]), and each element of `SafetyRulesToOverride` ([`SAFETY_RULE`]). The
//! check runs where the boundary's would, in front of the quota and the authorization
//! decision, so a value that is not an ARN of the documented resource is refused in the same
//! place whether the modelled pattern catches it or not.
//!
//! Well-formedness itself is the tree's ONE ARN parse (`service_common::arn`), and the
//! vendor and the resource form are the control plane's: these are the ARNs IT mints, so
//! this service cannot disagree with it about what a routing control's ARN is.

use crate::ops::types::ValidationException;

/// The control plane that mints every ARN this API addresses.
use service_com_amazonaws_route53recoverycontrolconfig_route53recoverycontrolconfig as recovery_control_config;

/// The ARN vendor (third field) every recovery-control resource carries, as the control
/// plane that creates them mints it.
const VENDOR: &str = recovery_control_config::state::ARN_SERVICE;

/// The resource a member documents: the `<type>` segments its ARN's resource field is written
/// with, outermost first, and the name the refusal of a value that is not one of its ARNs
/// calls it by.
///
/// The control plane nests a resource under its parent by appending to the parent's resource
/// field, so the segments alternate `<type>/<id>`: a control panel is `controlpanel/<id>`,
/// and a routing control and a safety rule are that panel's field with their own
/// `<type>/<id>` appended (`src/ops/create_control_panel.rs`,
/// `create_routing_control.rs`, `create_safety_rule.rs` of
/// `service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    /// The type segments, outermost first.
    types: &'static [&'static str],
    /// What this API calls the resource when a refusal has to say which kind of ARN the
    /// member must carry: the one spelling this crate writes the resource's kind in.
    resource: &'static str,
}

/// A routing control: `arn:<partition>:route53-recovery-control:<region>:<account>:controlpanel/<panel id>/routingcontrol/<control id>`.
pub const ROUTING_CONTROL: Kind = Kind {
    types: &["controlpanel", "routingcontrol"],
    resource: crate::state::ROUTING_CONTROL_RESOURCE_TYPE,
};

/// A control panel: the same ARN without the nested routing control.
pub const CONTROL_PANEL: Kind = Kind {
    types: &["controlpanel"],
    resource: crate::state::CONTROL_PANEL_RESOURCE_TYPE,
};

/// A safety rule: a control panel's ARN with the rule nested under it.
pub const SAFETY_RULE: Kind = Kind {
    types: &["controlpanel", "safetyrule"],
    resource: crate::state::SAFETY_RULE_RESOURCE_TYPE,
};

impl Kind {
    /// What this API calls a resource of this kind.
    #[must_use]
    pub const fn resource(self) -> &'static str {
        self.resource
    }

    /// Whether `value` is a well-formed ARN of a resource of this kind: the six
    /// colon-separated fields of an ARN, the recovery-control vendor, and a resource field
    /// that is exactly this kind's `<type>/<id>` segments with a non-empty id for each.
    ///
    /// The Region and the account fields are not read: AWS writes a partition-global
    /// resource with an empty Region (which is how these ARNs are minted), and WHOSE account
    /// a well-formed ARN names is an authorization question, not a well-formedness one.
    #[must_use]
    pub fn names(self, value: &str) -> bool {
        let Some(arn) = ::service_common::arn::parse_of(value, VENDOR) else {
            return false;
        };
        let mut segments = arn.resource.split('/');
        for expected in self.types {
            if segments.next() != Some(*expected) {
                return false;
            }
            if !segments.next().is_some_and(|id| !id.is_empty()) {
                return false;
            }
        }
        // Nothing may follow the kind's own id: a routing control's ARN is not a control
        // panel's, and a deeper path names a resource of some other kind again.
        segments.next().is_none()
    }

    /// Whether `value` ADDRESSES a resource of this kind at all: a resource ARN of the
    /// recovery-control vendor whose resource field names this kind's `<type>` segments, in
    /// order, at the positions a nested resource path writes them.
    ///
    /// Weaker than [`Kind::names`] on purpose: a value can say WHICH kind of resource it is
    /// about and still not be a well-formed ARN of one (an id that is empty, a path that runs
    /// on past it, a character the member's pattern excludes). That is the difference the two
    /// refusals of such a value turn on ([`super::refusal::arn_message`]): a value that
    /// addresses this resource is refused as an invalid ARN OF IT, and a value that addresses
    /// no resource of this API — another vendor's ARN, another resource type's, or no ARN at
    /// all — as a resource ARN that could not be read.
    #[must_use]
    pub fn addresses(self, value: &str) -> bool {
        let Some(arn) = ::service_common::arn::parse_of(value, VENDOR) else {
            return false;
        };
        let segments: Vec<&str> = arn.resource.split('/').collect();
        // A nested resource path alternates `<type>/<id>`, so the n-th type sits at 2n.
        self.types
            .iter()
            .enumerate()
            .all(|(depth, expected)| segments.get(depth * 2) == Some(expected))
    }
}

/// `Ok` when every value `arns` yields is a well-formed ARN of `kind`, and this API's
/// refusal of the FIRST value that is not.
///
/// Every value the request carries is read, not just the first, so a batch is refused for
/// any entry whose ARN names no routing control. The sentence names nothing of the request,
/// so WHICH value failed changes the answer only through what that value IS: a value that
/// addresses this kind of resource without being a well-formed ARN of one, and a value that
/// addresses no resource of this API at all, are two different refusals
/// ([`super::refusal::arn_message`]).
pub fn check<'a>(
    kind: Kind,
    arns: impl IntoIterator<Item = &'a str>,
) -> Result<(), ValidationException> {
    for value in arns {
        if !kind.names(value) {
            return Err(invalid_resource_arn(kind, value));
        }
    }
    Ok(())
}

/// The modelled `ValidationException` (HTTP 400) `value`, which is not an ARN of the resource
/// the member documents, is refused with.
///
/// The sentence this API states for what the value IS and nothing else: no `Reason`, no
/// `Fields` and no value of the request, so a handler's refusal is the same answer on the wire
/// as the boundary's refusal of the same value.
#[must_use]
pub fn invalid_resource_arn(kind: Kind, value: &str) -> ValidationException {
    ValidationException {
        message: super::refusal::arn_message(kind, Some(value)),
        reason: None,
        fields: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real routing control ARN, as the control plane mints one.
    const CONTROL: &str =
        "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0";
    /// Its control panel's.
    const PANEL: &str = "arn:aws:route53-recovery-control::000000000000:controlpanel/p0";
    /// A safety rule of that panel.
    const RULE: &str =
        "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/safetyrule/s0";

    /// RULE: a member documented as the ARN of one kind of resource names one only when the
    /// value is a well-formed ARN of the recovery-control vendor whose resource field is that
    /// kind's own `<type>/<id>` path — so an ARN of another kind, of another vendor, or no
    /// ARN at all names nothing.
    #[test]
    fn each_kind_names_only_its_own_resource_form() {
        // (case, the value, which kinds it names)
        let rows: Vec<(&str, &str, Vec<Kind>)> = vec![
            ("a routing control ARN", CONTROL, vec![ROUTING_CONTROL]),
            ("a control panel ARN", PANEL, vec![CONTROL_PANEL]),
            ("a safety rule ARN", RULE, vec![SAFETY_RULE]),
            (
                "a cluster ARN",
                "arn:aws:route53-recovery-control::000000000000:cluster/c0",
                vec![],
            ),
            (
                "an ARN of another partition",
                "arn:aws-us-gov:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0",
                vec![ROUTING_CONTROL],
            ),
            (
                "an ARN carrying a Region",
                "arn:aws:route53-recovery-control:us-east-1:000000000000:controlpanel/p0",
                vec![CONTROL_PANEL],
            ),
            (
                "an ARN with no account",
                "arn:aws:route53-recovery-control:::controlpanel/p0",
                vec![CONTROL_PANEL],
            ),
            (
                "an ARN of another vendor",
                "arn:aws:route53:::controlpanel/p0/routingcontrol/r0",
                vec![],
            ),
            (
                "an ARN whose vendor differs in case",
                "arn:aws:Route53-Recovery-Control::000000000000:controlpanel/p0",
                vec![],
            ),
            (
                "a routing control ARN with a further path segment",
                "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0/x",
                vec![],
            ),
            (
                "a resource field whose id is empty",
                "arn:aws:route53-recovery-control::000000000000:controlpanel/",
                vec![],
            ),
            (
                "a resource field naming only a type",
                "arn:aws:route53-recovery-control::000000000000:controlpanel",
                vec![],
            ),
            ("a bare word", "not-an-arn", vec![]),
            ("one character", "a", vec![]),
            (
                "the characters the pattern admits, in no ARN form",
                "aZ0:./_-",
                vec![],
            ),
            ("an empty value", "", vec![]),
            (
                "a value whose first field is not arn",
                "urn:aws:route53-recovery-control::000000000000:controlpanel/p0",
                vec![],
            ),
            (
                "an ARN stopping before its resource field",
                "arn:aws:route53-recovery-control::000000000000",
                vec![],
            ),
        ];
        // (the kind, how a case names it)
        let kinds = [
            (ROUTING_CONTROL, "a routing control"),
            (CONTROL_PANEL, "a control panel"),
            (SAFETY_RULE, "a safety rule"),
        ];
        for (case, value, named) in rows {
            for (kind, label) in kinds {
                let expected = named.contains(&kind);
                let actual = kind.names(value);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected it to name {label}={expected}, got {actual}"
                );
            }
        }
    }

    /// RULE: a set of ARNs is accepted only when EVERY value in it names the kind asked for,
    /// and the refusal carries this API's sentence for what the offending value IS, alone:
    /// `Invalid <Resource> arn` for a value that addresses that resource without being a
    /// well-formed ARN of one, and the fixed sentence for a value that addresses no resource
    /// of this API.
    #[test]
    fn one_value_that_names_nothing_refuses_the_whole_set() {
        // The two sentences, spelled out rather than taken from the builder under test.
        let no_resource_addressed = "Missing or invalid resource arn";
        let this_resource = "Invalid RoutingControl arn";
        // A value that addresses a routing control without being a well-formed ARN of one:
        // the type segments are its own, the id under them is empty.
        let idless = CONTROL.replace("/r0", "/");
        // (case, the values, the sentence the set is refused with — `None` when accepted)
        let rows: Vec<(&str, Vec<&str>, Option<&str>)> = vec![
            ("no ARN at all", vec![], None),
            ("one routing control", vec![CONTROL], None),
            ("two routing controls", vec![CONTROL, CONTROL], None),
            (
                "one value that is no ARN",
                vec!["not-an-arn"],
                Some(no_resource_addressed),
            ),
            (
                "a routing control then a non-ARN",
                vec![CONTROL, "not-an-arn"],
                Some(no_resource_addressed),
            ),
            (
                "a non-ARN then a routing control",
                vec!["not-an-arn", CONTROL],
                Some(no_resource_addressed),
            ),
            (
                "a routing control then a panel",
                vec![CONTROL, PANEL],
                Some(no_resource_addressed),
            ),
            ("one safety rule ARN", vec![RULE], Some(no_resource_addressed)),
            (
                "a routing control ARN whose own id is empty",
                vec![&idless],
                Some(this_resource),
            ),
            (
                // The FIRST value that names nothing decides, so a set carrying both forms
                // reads as that value's refusal.
                "an id-less routing control ARN then a non-ARN",
                vec![&idless, "not-an-arn"],
                Some(this_resource),
            ),
        ];
        for (case, values, refused_with) in rows {
            let outcome = check(ROUTING_CONTROL, values.iter().copied());
            match (refused_with, &outcome) {
                (None, Ok(())) => {}
                (Some(expected), Err(refusal)) => {
                    assert_eq!(
                        (refusal.message.as_str(), refusal.reason.as_deref()),
                        (expected, None),
                        "case {case:?}: expected the refusal {expected:?} alone, got \
                         {refusal:?}"
                    );
                    assert!(
                        refusal.fields.is_none(),
                        "case {case:?}: the refusal names no member, got {:?}",
                        refusal.fields
                    );
                }
                _ => panic!(
                    "case {case:?}: expected refused_with={refused_with:?}, got {outcome:?}"
                ),
            }
        }
    }

    /// RULE: a value that ADDRESSES the resource a member documents, without being a
    /// well-formed ARN of one, is refused with the sentence naming that RESOURCE, while a
    /// value that addresses no resource of this API is refused with the one fixed sentence
    /// for that, whichever member it sat at.
    #[test]
    fn the_refusal_names_the_resource_the_member_documents() {
        // (case, the kind the member asks for, a value addressing that resource whose own id
        // is empty, a value addressing no resource of this API, the sentence this API states
        // for the first of them)
        let rows = [
            (
                "a member documenting a routing control",
                ROUTING_CONTROL,
                CONTROL.replace("/r0", "/"),
                PANEL.to_string(),
                "Invalid RoutingControl arn",
            ),
            (
                "a member documenting a control panel",
                CONTROL_PANEL,
                PANEL.replace("/p0", "/"),
                "arn:aws:route53-recovery-control::000000000000:cluster/c0".to_string(),
                "Invalid ControlPanel arn",
            ),
            (
                "a member documenting a safety rule",
                SAFETY_RULE,
                RULE.replace("/s0", "/"),
                CONTROL.to_string(),
                "Invalid SafetyRule arn",
            ),
        ];
        for (case, kind, addressed, unaddressed, expected) in rows {
            let refusal = check(kind, [addressed.as_str()])
                .expect_err("an id-less ARN is no well-formed ARN of the resource");
            assert_eq!(
                refusal.message, expected,
                "case {case:?}: expected message {expected:?}, got {:?}",
                refusal.message
            );
            // The same member handed a value addressing no resource of this API — an ARN of
            // another resource type, or no ARN at all — reads the other sentence, so the kind
            // decides only the first of the two.
            for other in [unaddressed.as_str(), "not-an-arn"] {
                let refusal = check(kind, [other])
                    .expect_err("a value addressing no resource of this kind");
                assert_eq!(
                    refusal.message, "Missing or invalid resource arn",
                    "case {case:?} with {other:?}: expected the fixed sentence for a value \
                     that addresses no resource, got {:?}",
                    refusal.message
                );
            }
        }
    }
}
