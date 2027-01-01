// SPDX-License-Identifier: CC0-1.0

//! EC2's own code and sentence for a value outside the `@length`, `@pattern` or `@range` ONE
//! member publishes.
//!
//! The sibling of [`super::member_catalog_refusals`], which does the same for a value outside a
//! member's enum CATALOG. A value the model's rules reject is refused twice over in this
//! service: by the boundary's constraint walk, before a handler runs
//! (`crate::service::parameter_refusals`), and by the handler that resolves the member itself.
//! EC2 answers such a refusal with the code and the sentence it words for THAT PARAMETER — not
//! with a model-constraint code over a clause that states the bound — so the members whose
//! wording this service has recorded are named here, in the one place the boundary reads them,
//! and each answers through the SAME helper the handler answers with, so a caller reads one
//! refusal whichever side of dispatch found the value.
//!
//! ## What a refusal is keyed on
//!
//! The member, as the constraint walk PATHS it (lowerCamel, a nested member pathed through the
//! structure it sits in, a list element through its 1-based position), and — where a sentence
//! belongs to one surface rather than to the member's own type — the input shape being read.
//! Nothing here keys on the OPERATION that carried the value beyond that: every operation of
//! this model that names the same thing is refused in the same words.
//!
//! A member whose EC2 wording this service has not recorded is not named here at all, which
//! keeps the framework's own code and its request-built clause rather than inventing a second
//! dialect for a parameter whose EC2 words are not known.

use super::{
    FLEX_COST_ALLOCATION_DIMENSIONS_COUNT_REASON,
    FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_COUNT_REASON, FLEX_COST_ALLOCATION_RESOURCE_TYPE_EC2,
    FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW, FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX,
    INSTANCE_FCA_POLICY_DOCUMENT_MEMBER, NAT_FCA_POLICY_DOCUMENT_MEMBER,
    PCX_FCA_POLICY_DOCUMENT_MEMBER, flex_cost_allocation_cidr_range_reason,
    flex_cost_allocation_dimension_reason, flex_cost_allocation_granularity_reason,
    flex_cost_allocation_policy_document_member, flex_cost_allocation_policy_document_message,
    flex_cost_allocation_prefix_count_reason, flex_cost_allocation_prefixes_type_reason,
};

/// The paths the constraint walk reports a `FlexCostAllocationPolicyId` under: the member one
/// policy is named by (`AssociateNetworkingFlexCostAllocationPolicyRequest$FcaPolicyId`, and the
/// same member on the modify and the version read), and the LIST several are named by
/// (`$FcaPolicyIds`, whose elements the walk paths through their position).
///
/// Both spellings of the member as the walk paths them, so every operation of this model that
/// names a policy by id is refused an unreadable one in the same words.
const FLEX_COST_ALLOCATION_POLICY_ID_MEMBER_PATHS: &[&str] = &["fcaPolicyId", "fcaPolicyIds"];

/// Whether the member at `path` carries a flex cost allocation policy id.
///
/// The id publishes an `@length` of 22..22 and a `@pattern` of `^fcap-[a-f0-9]{17}$`
/// (`smithy_query(query="shape",shape="FlexCostAllocationPolicyId")`), which are two readings of
/// ONE rule — the value is an id EC2 could have issued — so a value outside either is refused
/// exactly as the handler refuses one it could never have issued
/// ([`super::invalid_flex_cost_allocation_policy_id`]).
pub fn is_flex_cost_allocation_policy_id_member(path: &str) -> bool {
    FLEX_COST_ALLOCATION_POLICY_ID_MEMBER_PATHS
        .iter()
        .any(|member| path == *member || path.starts_with(&format!("{member}.")))
}

/// The paths the constraint walk reports a `FlexCostAllocationPolicyAssociationId` under: the
/// member one association is named by, and an ELEMENT of the list several are named by (the
/// describe's `$FcaPolicyAssociationIds` and the disassociate's member of the same name, whose
/// elements the walk paths through their 1-based position).
///
/// Both spellings of the member as the walk paths them, so every operation of this model that
/// names a policy association by id is refused an unreadable one in the same words. The LIST's own
/// path is NOT one of them: a violation reported there is the rule about HOW MANY ids the request
/// named, which is no statement about any id's form.
const FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MEMBER: &str = "fcaPolicyAssociationId";
const FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_LIST_MEMBER: &str = "fcaPolicyAssociationIds";

/// Whether the member at `path` carries a flex cost allocation policy ASSOCIATION id.
///
/// The id publishes an `@length` of 27..27 and a `@pattern` of `^fcapassoc-[a-f0-9]{17}$`
/// (`smithy_query(query="shape",shape="FlexCostAllocationPolicyAssociationId")`), which are two
/// readings of ONE rule — the value is an id EC2 could have issued — so a value outside either is
/// refused with this resource's own id-malformed code and sentence
/// ([`super::flex_cost_allocation_policy_association_id_malformed_message`]) rather than as a
/// model-constraint clause, which is what lets a caller tell "not an association id" from "no such
/// association".
///
/// The LIST's own path is NOT one of these: a violation reported there is the rule about HOW MANY
/// ids one request may name, which says nothing about any id's form and is stated in the sentence
/// recorded for that member ([`super::RECORDED_LIST_COUNT_REFUSALS`]).
pub fn is_flex_cost_allocation_policy_association_id_member(path: &str) -> bool {
    path == FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MEMBER
        || path.starts_with(&format!(
            "{FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MEMBER}."
        ))
        || path.starts_with(&format!(
            "{FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_LIST_MEMBER}."
        ))
}

/// The input shape of the operation that creates a Reachability Analyzer path, whose members
/// this surface's own sentence is keyed to.
const NETWORK_INSIGHTS_PATH_INPUT_SHAPE: &str = "CreateNetworkInsightsPathRequest";

/// Every member of that request the walk reports a PORT under, as it paths them: the port the
/// path's destination is reached on, and the two ends of each port range either filter scopes an
/// end by.
///
/// Each targets the modelled `Port`, whose `@range` is 0..65535
/// (`smithy_query(query="shape",shape="Port")`), and that range is the rule the surface holds the
/// member to — so a value outside it is refused in the same sentence as a value that is no
/// address under an address member ([`super::network_insights_invalid_member_message`]), rather
/// than as a model-constraint clause.
const NETWORK_INSIGHTS_PORT_MEMBER_PATHS: &[&str] = &[
    "destinationPort",
    "filterAtSource.sourcePortRange.fromPort",
    "filterAtSource.sourcePortRange.toPort",
    "filterAtSource.destinationPortRange.fromPort",
    "filterAtSource.destinationPortRange.toPort",
    "filterAtDestination.sourcePortRange.fromPort",
    "filterAtDestination.sourcePortRange.toPort",
    "filterAtDestination.destinationPortRange.fromPort",
    "filterAtDestination.destinationPortRange.toPort",
];

/// Whether the member at `path` of `input_shape` is one of those ports.
pub fn is_network_insights_port_member(input_shape: Option<&str>, path: &str) -> bool {
    input_shape == Some(NETWORK_INSIGHTS_PATH_INPUT_SHAPE)
        && NETWORK_INSIGHTS_PORT_MEMBER_PATHS.contains(&path)
}

/// Every port RANGE of that request, as the walk paths one: the range either filter scopes the
/// source end by and the range it scopes the destination end by.
///
/// A range is a STRUCTURE — `PathRequestFilter$SourcePortRange` and `$DestinationPortRange`
/// target `RequestFilterPortRange`, whose `FromPort` and `ToPort` are its two members
/// (`smithy_query(query="shape",shape="PathRequestFilter")`) — so a port of one is not a
/// parameter of the request on its own: it is an endpoint of the range the request stated, and
/// the range is the member whose value the service could not use
/// ([`super::network_insights_filter_port_range_message`]).
pub const NETWORK_INSIGHTS_FILTER_PORT_RANGE_PATHS: &[&str] = &[
    "filterAtSource.sourcePortRange",
    "filterAtSource.destinationPortRange",
    "filterAtDestination.sourcePortRange",
    "filterAtDestination.destinationPortRange",
];

/// The two members one port range carries, as the walk paths each of them inside the range.
const NETWORK_INSIGHTS_PORT_RANGE_ENDPOINTS: [&str; 2] = ["fromPort", "toPort"];

/// The port RANGE the member at `path` of `input_shape` is an endpoint of, as the walk paths the
/// range — `None` for every other member, the path's own `DestinationPort` included, which is a
/// port of the REQUEST rather than an endpoint of a range.
pub fn network_insights_filter_port_range(
    input_shape: Option<&str>,
    path: &str,
) -> Option<&'static str> {
    if input_shape != Some(NETWORK_INSIGHTS_PATH_INPUT_SHAPE) {
        return None;
    }
    NETWORK_INSIGHTS_FILTER_PORT_RANGE_PATHS
        .iter()
        .copied()
        .find(|range| {
            path.strip_prefix(range).is_some_and(|endpoint| {
                endpoint
                    .strip_prefix('.')
                    .is_some_and(|member| NETWORK_INSIGHTS_PORT_RANGE_ENDPOINTS.contains(&member))
            })
        })
}

/// The request members a flex cost allocation policy DOCUMENT arrives under, paired with the
/// path the constraint walk reports each of them at.
///
/// "Specify the policy document that matches the resource type: `NatFcaPolicyDocument` for
/// `natgw`, `InstanceFcaPolicyDocument` for `ec2`, or `PcxFcaPolicyDocument` for `pcx`"
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$NetworkResourceType`): the three documents
/// carry the same members and the same rules, so a rule of one is worded for whichever of them
/// the request carried.
const FLEX_COST_ALLOCATION_DOCUMENT_MEMBERS: [(&str, &str); 3] = [
    ("natFcaPolicyDocument", NAT_FCA_POLICY_DOCUMENT_MEMBER),
    (
        "instanceFcaPolicyDocument",
        INSTANCE_FCA_POLICY_DOCUMENT_MEMBER,
    ),
    ("pcxFcaPolicyDocument", PCX_FCA_POLICY_DOCUMENT_MEMBER),
];

/// The path the walk reports the reporting granularity of a document under, inside that
/// document.
const FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_PATH: &str = "reportingGranularity";

/// The rest of the paths the walk reports a document's members under, inside that document —
/// each one a member whose rule the handler that reads a document already states a reason for,
/// so a value the MODEL refuses first is refused in that same reason.
///
/// A list's own path is the count rule; an ELEMENT of it is pathed through its 1-based position
/// ([`element_of`]), which is the value rule.
const FLEX_COST_ALLOCATION_DIMENSIONS_PATH: &str = "dimensions";
const FLEX_COST_ALLOCATION_PREFIXES_TYPE_PATH: &str = "cidrRangeSpecifications.prefixesType";
const FLEX_COST_ALLOCATION_PREFIXES_PATH: &str = "cidrRangeSpecifications.prefixes";
const FLEX_COST_ALLOCATION_CIDR_RANGE_PATH: &str = "cidrRange";

/// Whether `path` names a member INSIDE one of those documents, at any depth — the reporting
/// granularity of a policy, a dimension of it, a CIDR mapping of it.
///
/// A policy document is the RECORD the call would write: the policy's own document, stored as the
/// request stated it and reported back by every reader of that policy. So a value of one is a value
/// of the record rather than a member of the request itself, however the request nests it — which is
/// what decides whether the value is read before the `DryRun` probe is answered
/// (`crate::service::dry_run`) — and the document member it arrived under is what a refusal of it
/// names ([`flex_cost_allocation_document_rule_message`]).
pub fn is_flex_cost_allocation_document_member(path: &str) -> bool {
    path.split_once('.').is_some_and(|(document, _)| {
        FLEX_COST_ALLOCATION_DOCUMENT_MEMBERS
            .iter()
            .any(|(pathed, _)| *pathed == document)
    })
}

/// The path inside the document with a list ELEMENT's position taken out, so a member carried
/// inside a list is read as the member it is: `dimensions.2.member` is `dimensions`'s element,
/// and `cidrRangeSpecifications.prefixes.7.member.cidrRange` is a mapping's range.
///
/// `None` when the path names no element at all, which is the list or the member itself.
fn element_of(path: &str) -> Option<String> {
    let (head, tail) = path.split_once(".member")?;
    let (list, position) = head.rsplit_once('.')?;
    position
        .chars()
        .all(|digit| digit.is_ascii_digit())
        .then(|| format!("{list}{tail}"))
}

/// EC2's sentence for a member INSIDE a flex cost allocation policy document whose own modelled
/// rule the request broke, or `None` for a member of a document whose reason this service has not
/// recorded.
///
/// A policy document is refused as a whole — `Value for parameter '<Document>' is not valid.
/// Reason: <reason>` ([`flex_cost_allocation_policy_document_message`]) — naming the request
/// member the document arrived under and the rule one of its members broke, which is how the
/// handler that reads a document refuses every rule it holds one to. The MODEL states one half of
/// several of those rules (the reporting granularity's count of exactly one, each list's bounds,
/// the catalogs its words come from, the width of a CIDR range), and the boundary answers that
/// half with the handler's own reason, so a caller reads one sentence whichever side of dispatch
/// found the fault.
///
/// `value` is what the request carried under the member, as the walk reports it; the reasons that
/// name no value ignore it.
pub fn flex_cost_allocation_document_rule_message(path: &str, value: &str) -> Option<String> {
    let (document, member) = path.split_once('.')?;
    let (_, named) = FLEX_COST_ALLOCATION_DOCUMENT_MEMBERS
        .iter()
        .find(|(pathed, _)| *pathed == document)?;
    // Which resource type the document belongs to is a fact of the member it arrived under
    // ("specify the policy document that matches the resource type"), and that type is what
    // decides the words its granularity and its dimensions take.
    let network_resource_type = flex_cost_allocation_document_resource_type(named)?;
    let element = element_of(member);
    let reason = match (member, element.as_deref()) {
        (FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_PATH, _) => {
            FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_COUNT_REASON.to_string()
        }
        (_, Some(FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_PATH)) => {
            flex_cost_allocation_granularity_reason(value, network_resource_type)
        }
        (_, Some(FLEX_COST_ALLOCATION_DIMENSIONS_PATH)) => {
            flex_cost_allocation_dimension_reason(value, network_resource_type)
        }
        (FLEX_COST_ALLOCATION_PREFIXES_TYPE_PATH, _) => {
            flex_cost_allocation_prefixes_type_reason(value)
        }
        (FLEX_COST_ALLOCATION_PREFIXES_PATH, _) => flex_cost_allocation_prefix_count_reason(),
        (_, Some(nested))
            if nested
                == format!("{FLEX_COST_ALLOCATION_PREFIXES_PATH}.{FLEX_COST_ALLOCATION_CIDR_RANGE_PATH}") =>
        {
            flex_cost_allocation_cidr_range_reason(value)
        }
        _ => return None,
    };
    Some(flex_cost_allocation_policy_document_message(named, reason))
}

/// The `FlexCostAllocationNetworkResourceType` whose policy arrives under the request member — the inverse of
/// [`super::flex_cost_allocation_policy_document_member`], which is the reading the handler
/// takes.
fn flex_cost_allocation_document_resource_type(document_member: &str) -> Option<&'static str> {
    [
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW,
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_EC2,
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX,
    ]
    .into_iter()
    .find(|network_resource_type| {
        flex_cost_allocation_policy_document_member(network_resource_type)
            == Some(document_member)
    })
}

/// EC2's sentence for a member of a flex cost allocation policy document the request left out
/// altogether, or `None` for a member whose reason this service has not recorded.
///
/// The two members a document requires each state their own absence as part of the rule the
/// handler holds the document to — "reportingGranularity IS REQUIRED and must contain exactly one
/// value", "dimensions IS REQUIRED and must contain at least one value" — so an absent one is
/// refused as that DOCUMENT, in the same sentence as a count the member does not admit, rather
/// than as a missing parameter of its own.
pub fn flex_cost_allocation_absent_document_member_message(path: &str) -> Option<String> {
    let (document, member) = path.split_once('.')?;
    let (_, named) = FLEX_COST_ALLOCATION_DOCUMENT_MEMBERS
        .iter()
        .find(|(pathed, _)| *pathed == document)?;
    let reason = match member {
        FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_PATH => {
            FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_COUNT_REASON
        }
        FLEX_COST_ALLOCATION_DIMENSIONS_PATH => FLEX_COST_ALLOCATION_DIMENSIONS_COUNT_REASON,
        _ => return None,
    };
    Some(flex_cost_allocation_policy_document_message(named, reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both spellings of the policy-id member are recognised — the single id and an element of a
    /// list of them — and a member of another resource's id is not.
    #[test]
    fn the_policy_id_member_is_recognised_by_the_path_the_walk_reports() {
        // (the path the walk reports, whether it carries a policy id)
        let rows: [(&str, bool); 6] = [
            ("fcaPolicyId", true),
            ("fcaPolicyIds.1.member", true),
            ("fcaPolicyIds.20.member", true),
            ("fcaPolicyAssociationIds.1.member", false),
            ("networkResourceIds.1.member", false),
            ("clientToken", false),
        ];

        for (path, carries) in rows {
            let answered = is_flex_cost_allocation_policy_id_member(path);
            assert_eq!(
                answered, carries,
                "case {path:?}: expected {carries}, got {answered}"
            );
        }
    }

    /// Both spellings of the ASSOCIATION-id member are recognised — the single id and an element
    /// of a list of them — and the POLICY id's own member, whose refusal is another resource's,
    /// is not.
    #[test]
    fn the_association_id_member_is_recognised_by_the_path_the_walk_reports() {
        // (the path the walk reports, whether it carries a policy association id)
        let rows: [(&str, bool); 7] = [
            ("fcaPolicyAssociationId", true),
            ("fcaPolicyAssociationIds.1.member", true),
            ("fcaPolicyAssociationIds.1000.member", true),
            // The list's OWN path carries the rule about how many ids were named, not an id.
            ("fcaPolicyAssociationIds", false),
            ("fcaPolicyId", false),
            ("fcaPolicyIds.1.member", false),
            ("networkResourceIds.1.member", false),
        ];

        for (path, carries) in rows {
            let answered = is_flex_cost_allocation_policy_association_id_member(path);
            assert_eq!(
                answered, carries,
                "case {path:?}: expected {carries}, got {answered}"
            );
        }
    }

    /// Every port member of a Reachability Analyzer path is recognised, and only under the
    /// request that creates one.
    #[test]
    fn every_port_member_of_a_path_is_recognised_under_its_own_request() {
        for path in NETWORK_INSIGHTS_PORT_MEMBER_PATHS {
            assert!(
                is_network_insights_port_member(Some(NETWORK_INSIGHTS_PATH_INPUT_SHAPE), path),
                "case {path:?}: expected the port member to be recognised"
            );
            assert!(
                !is_network_insights_port_member(Some("CreateNetworkAclEntryRequest"), path),
                "case {path:?}: another request's member of the same name is another parameter"
            );
        }
        assert!(
            !is_network_insights_port_member(Some(NETWORK_INSIGHTS_PATH_INPUT_SHAPE), "sourceIp"),
            "an address member is not a port member"
        );
        assert!(
            !is_network_insights_port_member(None, "destinationPort"),
            "a refusal given before any input shape was read keeps the framework's own answer"
        );
    }

    /// Every port of a FILTER's range is read as an endpoint of that range, while the path's own
    /// destination port is a port of the request and belongs to no range.
    #[test]
    fn a_filters_port_is_read_as_an_endpoint_of_the_range_it_sits_in() {
        // (the path the walk reports, the range it is an endpoint of)
        let rows: [(&str, Option<&str>); 11] = [
            (
                "filterAtSource.sourcePortRange.fromPort",
                Some("filterAtSource.sourcePortRange"),
            ),
            (
                "filterAtSource.sourcePortRange.toPort",
                Some("filterAtSource.sourcePortRange"),
            ),
            (
                "filterAtSource.destinationPortRange.fromPort",
                Some("filterAtSource.destinationPortRange"),
            ),
            (
                "filterAtSource.destinationPortRange.toPort",
                Some("filterAtSource.destinationPortRange"),
            ),
            (
                "filterAtDestination.sourcePortRange.fromPort",
                Some("filterAtDestination.sourcePortRange"),
            ),
            (
                "filterAtDestination.sourcePortRange.toPort",
                Some("filterAtDestination.sourcePortRange"),
            ),
            (
                "filterAtDestination.destinationPortRange.fromPort",
                Some("filterAtDestination.destinationPortRange"),
            ),
            (
                "filterAtDestination.destinationPortRange.toPort",
                Some("filterAtDestination.destinationPortRange"),
            ),
            ("destinationPort", None),
            ("filterAtSource.sourcePortRange", None),
            ("filterAtSource.sourceAddress", None),
        ];

        for (path, expected) in rows {
            let answered =
                network_insights_filter_port_range(Some(NETWORK_INSIGHTS_PATH_INPUT_SHAPE), path);
            assert_eq!(
                answered, expected,
                "case {path:?}: expected {expected:?}, got {answered:?}"
            );
            assert_eq!(
                network_insights_filter_port_range(Some("CreateNetworkAclEntryRequest"), path),
                None,
                "case {path:?}: another request's member of the same name is another parameter"
            );
        }
    }

    /// Every member of a document whose reason the handler states is worded as that document,
    /// and a member whose reason is not recorded keeps the framework's own clause.
    #[test]
    fn a_documents_recorded_rule_is_worded_as_that_document() {
        // (the path the walk reports, the value it carried, the sentence EC2 answers)
        let rows: [(&str, &str, Option<&str>); 11] = [
            (
                "natFcaPolicyDocument.reportingGranularity",
                "2 items",
                Some(
                    "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: \
                     reportingGranularity is required and must contain exactly one value",
                ),
            ),
            (
                "instanceFcaPolicyDocument.reportingGranularity",
                "0 items",
                Some(
                    "Value for parameter 'InstanceFcaPolicyDocument' is not valid. Reason: \
                     reportingGranularity is required and must contain exactly one value",
                ),
            ),
            (
                "pcxFcaPolicyDocument.reportingGranularity",
                "3 items",
                Some(
                    "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: \
                     reportingGranularity is required and must contain exactly one value",
                ),
            ),
            (
                "natFcaPolicyDocument.reportingGranularity.1.member",
                "region",
                Some(
                    "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: \
                     reportingGranularity region is not valid for network resource type natgw. \
                     Valid values are eni, ec2, subnet, vpc, account, cidr",
                ),
            ),
            (
                "pcxFcaPolicyDocument.reportingGranularity.1.member",
                "region",
                Some(
                    "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: \
                     reportingGranularity region is not valid for network resource type pcx. \
                     Valid values are eni, ec2, subnet, vpc, account, peering-id, cidr",
                ),
            ),
            (
                "instanceFcaPolicyDocument.dimensions.2.member",
                "data-storage",
                Some(
                    "Value for parameter 'InstanceFcaPolicyDocument' is not valid. Reason: \
                     Invalid dimension for EC2: 'data-storage'. Allowed: [data-transfer]",
                ),
            ),
            (
                "natFcaPolicyDocument.cidrRangeSpecifications.prefixesType",
                "both-prefixes",
                Some(
                    "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: \
                     prefixesType both-prefixes is not valid. Valid values are source-prefixes, \
                     destination-prefixes",
                ),
            ),
            (
                "natFcaPolicyDocument.cidrRangeSpecifications.prefixes",
                "101 items",
                Some(
                    "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: prefixes \
                     must contain from 1 to 100 mappings",
                ),
            ),
            (
                "natFcaPolicyDocument.cidrRangeSpecifications.prefixes.7.member.cidrRange",
                "not-a-range",
                Some(
                    "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: cidrRange \
                     not-a-range is not a valid CIDR range",
                ),
            ),
            (
                "natFcaPolicyDocument.cidrRangeSpecifications.prefixes.1.member.cidrLabel",
                "a label",
                None,
            ),
            ("reportingGranularity", "2 items", None),
        ];

        for (path, value, expected) in rows {
            let answered = flex_cost_allocation_document_rule_message(path, value);
            assert_eq!(
                answered.as_deref(),
                expected,
                "case {path:?}={value:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// Each member a document requires states its own absence as part of its rule, and a member
    /// of one whose reason is not recorded keeps the framework's own answer.
    #[test]
    fn an_absent_required_document_member_is_worded_as_that_document() {
        // (the path the walk reports, the sentence EC2 answers)
        let rows: [(&str, Option<&str>); 4] = [
            (
                "natFcaPolicyDocument.reportingGranularity",
                Some(
                    "Value for parameter 'NatFcaPolicyDocument' is not valid. Reason: \
                     reportingGranularity is required and must contain exactly one value",
                ),
            ),
            (
                "pcxFcaPolicyDocument.dimensions",
                Some(
                    "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: dimensions \
                     is required and must contain at least one value",
                ),
            ),
            (
                "natFcaPolicyDocument.cidrRangeSpecifications.prefixesType",
                None,
            ),
            ("networkResourceType", None),
        ];

        for (path, expected) in rows {
            let answered = flex_cost_allocation_absent_document_member_message(path);
            assert_eq!(
                answered.as_deref(),
                expected,
                "case {path:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
