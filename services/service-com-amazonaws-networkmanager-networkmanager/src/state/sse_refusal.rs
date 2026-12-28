// SPDX-License-Identifier: CC0-1.0

//! How the SSE CONNECT surface words a request the framework refused against the MODEL's own
//! constraints, before any handler of this service ran.
//!
//! The rest of this service answers such a refusal in the clause envelope every AWS service
//! shares — `1 validation error detected: Value at '<member>' failed to satisfy constraint: …`,
//! which `crate::service::EmulatedService::override_refusal` states through
//! [`::service_common::validation_message`] — and the recorded refusals of the attachment and
//! peering surfaces show exactly that envelope. The SSE connect surface does NOT: its recorded
//! refusals are ONE sentence naming the member as the wire spells it and the form or the limit
//! the model declares, with no value of the request echoed back.
//!
//! So the two live side by side, and which one a violation gets is decided HERE, from the
//! violation alone:
//!
//! * a value outside the `@pattern` of one of the ids this surface mints
//!   ([`SSE_CONNECT_KIND`], [`SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX`]) is stated by
//!   [`invalid_sse_value`] over the FORM that pattern admits ([`admitted_id_form`]), whichever
//!   operation carried it and whether it travelled as a path label, a query parameter or a body
//!   member;
//! * a Region list shorter than its `@length` minimum is stated by [`too_few_sse_regions`] over
//!   that minimum;
//! * a member of this surface supplied EMPTY, where the shortest value the model admits for it is
//!   one character ([`SHORTEST_VALUE_ADMITTED`]), is stated by [`required_sse_parameter`]: the
//!   request supplied nothing for it, so the sentence states the member rather than a length;
//! * a member this surface declares `@required` and the request left out is stated by
//!   [`absent_sse_parameter`] over that member, as the MODEL declares it
//!   ([`SSE_SURFACE_MEMBERS`]).
//!
//! Everything else — every other member, every other constraint class, and a refusal mixing one
//! of these with one of them — keeps the envelope, so a refusal this module does not state
//! cannot lose a clause.

use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

use super::{
    FIELD_REGION_NAME, FIELD_SSE_CONNECT_ID, FIELD_SSE_REGIONS, FIELD_SSE_VENDOR,
    SSE_CONNECT_KIND, SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX,
};

/// The error code the sentences below are answered with: this service's own modelled
/// `ValidationException` (HTTP 400, required `Message`; `smithy_query shape=ValidationException`),
/// which is the code the framework would have answered too. Restated here because the refusal
/// seam replaces the code and the message TOGETHER.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The members the SSE CONNECT surface declares and no other surface of this service does,
/// as the constraint walk spells a member (lowerCamel:
/// `aws_smithy_schema_server::constraints::path`).
///
/// The whole set is read off the request shapes of this surface (`smithy_query
/// query="operation"
/// operation="CreateSseConnect,UpdateSseConnect,GetSseConnect,GetSseConnectRoutes,\
/// ListSSERegions,CreateSseConnectTransitGatewayAttachment,\
/// ListSseConnectTransitGatewayAttachments"`), minus the members those shapes share with the
/// rest of the service: `TransitGatewayArn` is declared `@required` by the transit gateway
/// registration, peering and context store surfaces too, and `CoreNetworkId` / `SseConnectArn`
/// by the core network ATTACHMENT surface, whose own recordings carry the clause envelope.
/// That is the same line [`admitted_id_form`] draws for the id patterns: a member this surface
/// shares with another is left to the envelope, so one surface's sentence cannot answer
/// another's refusal.
const SSE_SURFACE_MEMBERS: &[&str] = &[
    FIELD_SSE_CONNECT_ID,
    FIELD_SSE_REGIONS,
    FIELD_SSE_VENDOR,
    FIELD_REGION_NAME,
];

/// The run of hex digits an SSE connect id ends in, as the model's `@pattern`s write it
/// (`^sse-connect-[0-9a-f]{8,17}$`, `^sse-connect-tgw-attach-[0-9a-f]{17}$`; `smithy_query
/// shape=SseConnectId,SseConnectTransitGatewayAttachmentId`), up to the digit count that follows
/// it.
const HEX_RUN: &str = "[0-9a-f]{";

/// The length minimum a member carries when the model admits no EMPTY value for it and nothing
/// longer is required: one character (`SseVendor` is 1 to 64, `SseConnectId` 1 to 50,
/// `ExternalRegionCode` 1 to 63; `smithy_query shape=SseVendor,SseConnectId,ExternalRegionCode`).
/// A value below it carries nothing, which is what [`required_sse_parameter`] states.
const SHORTEST_VALUE_ADMITTED: i64 = 1;

/// How the SSE connect surface states `refusal`, or `None` for one it does not state — which is
/// every refusal carrying a violation [`sse_surface_clause`] has no sentence for.
///
/// Claims a refusal only when EVERY violation it carries is one of this surface's, the way
/// [`::service_common::validation_message::parameter_pattern_refusal`] claims one: the sentence
/// names a single member, so a refusal faulting a member of this surface and one of another is
/// left to the envelope, which states a clause for each. The member it names is the first the
/// walk found.
pub fn sse_surface_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<String> = violations
        .iter()
        .map(sse_surface_clause)
        .collect::<Option<Vec<String>>>()?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: stated.into_iter().next()?,
    })
}

/// The sentence this surface states for `violation`, or `None` when it states none.
fn sse_surface_clause(violation: &Violation) -> Option<String> {
    match &violation.kind {
        // A value outside one of this surface's id patterns: the form that pattern admits.
        ViolationKind::Pattern(pattern) => {
            Some(invalid_sse_value(&violation.path, &admitted_id_form(pattern)?))
        }
        // The Region list itself below its minimum. An ELEMENT of that list below ITS own
        // minimum is a different member — the walk names it `sseRegions.<position>.member` —
        // and is not this sentence.
        ViolationKind::MinLength(least) if violation.path == FIELD_SSE_REGIONS => {
            Some(too_few_sse_regions(&violation.path, *least))
        }
        // A member of this surface supplied EMPTY, where the model admits no empty value: the
        // shortest value it declares is one character long, so nothing was supplied for it at
        // all and this surface states it as the member being required.
        ViolationKind::MinLength(SHORTEST_VALUE_ADMITTED)
            if SSE_SURFACE_MEMBERS.contains(&violation.path.as_str()) =>
        {
            Some(required_sse_parameter(&violation.path))
        }
        // A member of this surface the request left out. Stated for the surface's own members
        // ([`SSE_SURFACE_MEMBERS`]) rather than for every member of this service, whose
        // recorded refusals of an absent member carry the clause envelope.
        ViolationKind::MissingRequiredMember
            if SSE_SURFACE_MEMBERS.contains(&violation.path.as_str()) =>
        {
            Some(absent_sse_parameter(&declared_member_name(&violation.path)))
        }
        _ => None,
    }
}

/// What this surface says for a value outside the `@pattern` of one of its ids: the member the
/// value arrived in, as the wire spells it, and the `form` that pattern admits.
///
/// The value itself is WITHHELD, exactly as in the envelope this service states elsewhere: the
/// requirement is the form the member admits, not the one value that missed it, so the sentence
/// is the same whatever a caller submitted.
#[must_use]
pub fn invalid_sse_value(member: &str, form: &str) -> String {
    format!("Invalid value for '{member}': must match {form}")
}

/// What this surface says for a Region list shorter than its `@length` minimum: the member, and
/// the number of Regions it has to carry.
///
/// `least` is the model's own minimum (`SseRegionNameList` carries `@length` 2 to 30,
/// `smithy_query shape=SseRegionNameList`), so the limit the sentence states is the limit the
/// request was checked against.
#[must_use]
pub fn too_few_sse_regions(member: &str, least: i64) -> String {
    format!("{member} must contain at least {least} regions.")
}

/// What this surface says for a member of it supplied EMPTY where the model admits no empty
/// value: the member as the wire spells it, and that it is required.
///
/// A value shorter than the one character the member's shortest admitted value is carries nothing
/// at all, so the requirement this states is the member itself rather than a length — which is
/// why the sentence says nothing about the limit, and why nothing of the request is echoed. The
/// member is named as the WIRE spells it, the spelling the constraint walk reports and the one
/// the two sentences above also name.
#[must_use]
pub fn required_sse_parameter(member: &str) -> String {
    format!("{member} is required.")
}

/// What this surface says for a member it declares `@required` that the request left out: the
/// member, and what the caller has to do about it.
///
/// Entirely fixed text apart from `member`, which is the member the walk faulted as the MODEL
/// declares it ([`declared_member_name`]) — the spelling the sentences of this class name a
/// parameter by, and the one a caller has to send. Nothing of the request is echoed, exactly as
/// in the three sentences above.
#[must_use]
pub fn absent_sse_parameter(member: &str) -> String {
    format!(
        "The request must include the {member} parameter. Add the required parameter and retry \
         the request."
    )
}

/// The member name as the MODEL declares it, from the lowerCamel path the constraint walk
/// reports: `regionName` -> `RegionName`.
///
/// The walk spells a member in lowerCamel (`aws_smithy_schema_server::constraints::path`) while
/// this service's members are declared in PascalCase, so the first character of each dotted
/// segment is upper-cased and nothing else is touched. The two sentences above name the member
/// as the WIRE spells it instead, which is what their own recordings carry: which spelling a
/// sentence names is part of that sentence, not of the member.
fn declared_member_name(path: &str) -> String {
    path.split('.')
        .map(|segment| {
            let mut characters = segment.chars();
            match characters.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().chain(characters).collect::<String>(),
            }
        })
        .collect::<Vec<String>>()
        .join(".")
}

/// The form `pattern` admits, for the `@pattern` of one of the ids this surface mints — a fixed
/// id prefix followed by a run of hex digits and nothing else, which the sentence states as that
/// prefix and the widest run the pattern allows (`^sse-connect-[0-9a-f]{8,17}$` ->
/// `sse-connect-<17hex>`).
///
/// `None` for every other expression, which is what keeps the sentence to this surface: the id
/// shapes of the rest of this service wrap their hex run in a GROUP
/// (`^attachment-([0-9a-f]{8,17})$`, `smithy_query shape=AttachmentId`) and name a prefix this
/// service mints for another kind, so neither half of the check admits them and they keep the
/// clause envelope their own recordings show.
fn admitted_id_form(pattern: &str) -> Option<String> {
    let body = pattern.strip_prefix('^')?.strip_suffix('$')?;
    let (prefix, digits) = body.split_once(HEX_RUN)?;
    let minted = prefix.strip_suffix('-')?;
    if ![
        SSE_CONNECT_KIND,
        SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX,
    ]
    .contains(&minted)
    {
        return None;
    }
    // `{17}` is one width and `{8,17}` a range; an id of the widest run is what this service
    // mints and what the recorded sentences state, so the range is stated by its top.
    let widest: usize = digits.strip_suffix('}')?.split(',').next_back()?.parse().ok()?;
    Some(format!("{prefix}<{widest}hex>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id patterns of this surface, as the model writes them (`smithy_query
    /// shape=SseConnectId,SseConnectTransitGatewayAttachmentId`), state the form they admit;
    /// the id patterns of the rest of this service, and the free-form `@pattern` most of its
    /// strings carry, state none.
    #[test]
    fn only_the_sse_connect_ids_state_a_form() {
        let cases = [
            ("^sse-connect-[0-9a-f]{8,17}$", Some("sse-connect-<17hex>")),
            (
                "^sse-connect-tgw-attach-[0-9a-f]{17}$",
                Some("sse-connect-tgw-attach-<17hex>"),
            ),
            ("^attachment-([0-9a-f]{8,17})$", None),
            ("^peering-([0-9a-f]{8,17})$", None),
            ("^core-network-([0-9a-f]{8,17})$", None),
            ("^[\\s\\S]*$", None),
        ];
        for (pattern, expected) in cases {
            let stated = admitted_id_form(pattern);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {pattern:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// One violation, as the constraint walk reports it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a member of THIS surface the request left out is stated as the sentence of that
    /// class, naming the member as the model declares it; a member of another surface, and
    /// every other constraint class, keeps the clause envelope (stated as `None` here).
    ///
    /// The rows differ along what the rule generalises over: which member was left out (the
    /// Region of a routes read, the Region list and the vendor of a create, the connect id a
    /// body member carries), the surfaces that share a member with this one, and the other
    /// constraint classes this module states or declines.
    #[test]
    fn an_absent_member_of_this_surface_is_stated_as_the_parameter_the_request_must_include() {
        // (case, the violation, the sentence expected)
        let rows: Vec<(&str, Violation, Option<String>)> = vec![
            (
                "the Region a routes read is addressed at",
                violation(FIELD_REGION_NAME, ViolationKind::MissingRequiredMember, None),
                Some(absent_sse_parameter("RegionName")),
            ),
            (
                "the Region list of a create",
                violation(FIELD_SSE_REGIONS, ViolationKind::MissingRequiredMember, None),
                Some(absent_sse_parameter("SseRegions")),
            ),
            (
                "the vendor of a create",
                violation(FIELD_SSE_VENDOR, ViolationKind::MissingRequiredMember, None),
                Some(absent_sse_parameter("SseVendor")),
            ),
            (
                "the connect id a body member carries",
                violation(
                    FIELD_SSE_CONNECT_ID,
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                Some(absent_sse_parameter("SseConnectId")),
            ),
            (
                "a member the transit gateway surfaces declare required too",
                violation(
                    "transitGatewayArn",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                None,
            ),
            (
                "a member of the core network attachment surface",
                violation("coreNetworkId", ViolationKind::MissingRequiredMember, None),
                None,
            ),
            (
                "an absent member of another surface entirely",
                violation("globalNetworkId", ViolationKind::MissingRequiredMember, None),
                None,
            ),
            (
                "a Region list below its minimum, which is another sentence of this surface",
                violation(FIELD_SSE_REGIONS, ViolationKind::MinLength(2), Some("[]")),
                Some(too_few_sse_regions(FIELD_SSE_REGIONS, 2)),
            ),
            (
                "a member of this surface too long, a class this surface does not state",
                violation(FIELD_SSE_VENDOR, ViolationKind::MaxLength(64), Some("x")),
                None,
            ),
            (
                "the vendor of a create supplied empty",
                violation(FIELD_SSE_VENDOR, ViolationKind::MinLength(1), Some("")),
                Some(required_sse_parameter(FIELD_SSE_VENDOR)),
            ),
            (
                "the vendor a Region listing is addressed by, supplied empty",
                violation(FIELD_SSE_VENDOR, ViolationKind::MinLength(1), None),
                Some(required_sse_parameter(FIELD_SSE_VENDOR)),
            ),
            (
                "the Region a routes read is addressed at, supplied empty",
                violation(FIELD_REGION_NAME, ViolationKind::MinLength(1), Some("")),
                Some(required_sse_parameter(FIELD_REGION_NAME)),
            ),
            (
                "a connect id supplied empty",
                violation(FIELD_SSE_CONNECT_ID, ViolationKind::MinLength(1), Some("")),
                Some(required_sse_parameter(FIELD_SSE_CONNECT_ID)),
            ),
            (
                "an empty value of a member of another surface entirely",
                violation("globalNetworkId", ViolationKind::MinLength(1), Some("")),
                None,
            ),
            (
                "a connect id outside its pattern",
                violation(
                    FIELD_SSE_CONNECT_ID,
                    ViolationKind::Pattern("^sse-connect-[0-9a-f]{8,17}$".to_string()),
                    Some("sse-connect-zzz"),
                ),
                Some(invalid_sse_value(FIELD_SSE_CONNECT_ID, "sse-connect-<17hex>")),
            ),
        ];

        for (case, broken, expected) in rows {
            let stated = sse_surface_clause(&broken);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the clause {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the surface claims a refusal only when EVERY violation it carries is one it states,
    /// and states it under this service's modelled `ValidationException`. The rows differ along
    /// the number of violations, which violation comes first and whether one of them is another
    /// surface's.
    #[test]
    fn a_refusal_mixing_in_another_surfaces_violation_is_left_to_the_envelope() {
        let absent_region = violation(FIELD_REGION_NAME, ViolationKind::MissingRequiredMember, None);
        let short_list = violation(FIELD_SSE_REGIONS, ViolationKind::MinLength(2), Some("[]"));
        let other_surface = violation(
            "globalNetworkId",
            ViolationKind::MissingRequiredMember,
            None,
        );
        // (case, the violations, the message expected)
        let rows: Vec<(&str, Vec<Violation>, Option<String>)> = vec![
            (
                "one violation of this surface",
                vec![absent_region.clone()],
                Some(absent_sse_parameter("RegionName")),
            ),
            (
                "two violations of this surface, stated by the first",
                vec![absent_region.clone(), short_list.clone()],
                Some(absent_sse_parameter("RegionName")),
            ),
            (
                "the same two in the other order",
                vec![short_list, absent_region.clone()],
                Some(too_few_sse_regions(FIELD_SSE_REGIONS, 2)),
            ),
            (
                "one of this surface beside one of another",
                vec![absent_region, other_surface.clone()],
                None,
            ),
            ("another surface alone", vec![other_surface], None),
        ];

        for (case, violations, expected) in rows {
            let stated = sse_surface_refusal(&Refusal::Invalid(violations));
            assert_eq!(
                stated.as_ref().map(|refused| refused.message.clone()),
                expected,
                "case {case:?}: expected the refusal {expected:?}, got {stated:?}"
            );
            if let Some(refused) = stated {
                assert_eq!(
                    refused.code, VALIDATION_EXCEPTION,
                    "case {case:?}: this surface answers its modelled validation failure, got \
                     {refused:?}"
                );
            }
        }
    }
}
