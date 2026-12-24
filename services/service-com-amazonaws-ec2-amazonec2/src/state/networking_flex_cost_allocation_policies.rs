// SPDX-License-Identifier: CC0-1.0

//! Networking Flexible Cost Allocation (FCA) policies: what one is stored as, the words and
//! bounds its policy document takes, and the one writer that mints one.
//!
//! "Creates a flex cost allocation policy for Networking Flexible Cost Allocation (FCA), a
//! feature of Amazon Virtual Private Cloud" (`CreateNetworkingFlexCostAllocationPolicy`): a
//! policy is a RESOURCE of the account, held in
//! [`ComAmazonawsEc2Amazonec2State::flex_cost_allocation_policies`] as the modelled
//! [`FlexCostAllocationPolicyDescription`] shape the describe reports, beside the
//! [`FlexCostAllocationPolicyVersion`] list `GetNetworkingFlexCostAllocationPolicyVersions`
//! reports — so every member a writer sets round-trips without a field-by-field copy that can
//! silently drop one.
//!
//! A policy's own members are not all the caller's: the id is ALLOTTED out of the id space
//! ([`ComAmazonawsEc2Amazonec2State::mint_allotted_long_id`], which is the `fcap-` plus 17
//! lowercase hexadecimal digits `FlexCostAllocationPolicyId`'s own `@pattern` publishes), the
//! ARN is the canonical one this emulator builds for an EC2 resource, the owner is the account
//! this emulator answers for, and the policy is `account`-managed
//! ([`MANAGED_BY_ACCOUNT`]) because the account's own call is what created it — the enum's
//! other member names a policy an Organizations declarative policy created, which no operation
//! of this API can make.
//!
//! The document a policy carries is the one that matches its network resource type, and the
//! words each of its members takes are the ones the member's own documentation publishes
//! rather than the whole modelled enum: the reporting granularity set differs per resource
//! type, and only a NAT gateway policy can allocate data processing charges ("Policies can
//! allocate data transfer charges for all three types, and data processing charges for NAT
//! gateways", `CreateNetworkingFlexCostAllocationPolicy`). Those readings live here, once, so
//! the create and every later writer of a policy document cannot refuse one document two ways.
//!
//! A SUBMODULE of [`crate::state`], for the same reason [`super::image_usage_reports`] is one:
//! this surface grows as the sibling policy operations are implemented, and it grows here
//! rather than in the parts of `state.rs` the other resource kinds own. `pub use` keeps every
//! name reachable as `crate::state::<name>`, which is where each handler names it.

use super::*;

use crate::ops::types::{
    FlexCostAllocationCidrMapping, FlexCostAllocationCidrRangeSpecifications,
    FlexCostAllocationPolicyDescription, FlexCostAllocationPolicyVersion,
    InstanceFlexCostAllocationPolicyDocument, NatFlexCostAllocationPolicyDocument,
    PcxFlexCostAllocationPolicyDocument,
};

/// The id prefix every flex cost allocation policy id carries: `fcap-`, from
/// `FlexCostAllocationPolicyId`'s own `@pattern` (`^fcap-[a-f0-9]{17}$`,
/// `smithy_query(query="shape",shape="FlexCostAllocationPolicyId")`).
pub const FLEX_COST_ALLOCATION_POLICY_ID_PREFIX: &str = "fcap";

/// The code EC2 answers for something that is not a flex cost allocation policy id at all.
///
/// EC2 separates "not an id of this kind" from "no such resource" with the resource's own
/// `Invalid<Kind>.Malformed` code; this spelling is the one AWS answered
/// `AssociateNetworkingFlexCostAllocationPolicy` with for a value outside the id's form.
pub const INVALID_FLEX_COST_ALLOCATION_POLICY_ID_MALFORMED: &str =
    "InvalidFlexCostAllocationPolicyID.Malformed";

/// The code EC2 answers for a policy id the account holds no flex cost allocation policy for,
/// the `Invalid<Kind>.NotFound` half of the pair above.
pub const INVALID_FLEX_COST_ALLOCATION_POLICY_ID_NOT_FOUND: &str =
    "InvalidFlexCostAllocationPolicyID.NotFound";

/// The resource kind a flex cost allocation policy id names, as EC2 words it in the sentence
/// that quotes an id — `The flex-cost-allocation-policy ID '<id>' does not exist`.
pub const FLEX_COST_ALLOCATION_POLICY_ID_KIND: &str = "flex-cost-allocation-policy ID";

/// The `TagSpecification$ResourceType` a create may name when it tags the policy it creates:
/// the `fca-policy` member of the modelled `ResourceType` catalog
/// (`crate::ops::types::RESOURCE_TYPE_VALUES`). It is also the resource segment of a policy's
/// own ARN.
pub const FLEX_COST_ALLOCATION_POLICY_RESOURCE: &str = "fca-policy";

/// "`natgw` (NAT gateway)" — the `FlexCostAllocationNetworkResourceType` member a NAT gateway
/// policy carries (`CreateNetworkingFlexCostAllocationPolicyRequest$NetworkResourceType`).
pub const FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW: &str = "natgw";

/// "`pcx` (Amazon VPC peering connection)" — the same enum's peering member.
pub const FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX: &str = "pcx";

/// "`ec2` (EC2 instance)" — the same enum's instance member.
pub const FLEX_COST_ALLOCATION_RESOURCE_TYPE_EC2: &str = "ec2";

/// The `CreateNetworkingFlexCostAllocationPolicyRequest` member a NAT gateway policy's
/// document arrives under, as the model spells it.
pub const NAT_FCA_POLICY_DOCUMENT_MEMBER: &str = "NatFcaPolicyDocument";

/// The same member for an EC2 instance policy.
pub const INSTANCE_FCA_POLICY_DOCUMENT_MEMBER: &str = "InstanceFcaPolicyDocument";

/// The same member for an Amazon VPC peering connection policy.
pub const PCX_FCA_POLICY_DOCUMENT_MEMBER: &str = "PcxFcaPolicyDocument";

/// "`cidr`" — the one reporting granularity that takes CIDR range mappings: "specify this
/// value when `ReportingGranularity` is `cidr`, and omit it otherwise"
/// (`NatFlexCostAllocationPolicyDocument$CidrRangeSpecifications`).
pub const FLEX_COST_ALLOCATION_GRANULARITY_CIDR: &str = "cidr";

/// The reporting granularities a NAT gateway or EC2 instance policy takes: "valid values are
/// `eni`, `ec2`, `subnet`, `vpc`, `account`, and `cidr`"
/// (`NatFlexCostAllocationPolicyDocument$ReportingGranularity`,
/// `InstanceFlexCostAllocationPolicyDocument$ReportingGranularity`) — a documented SUBSET of
/// the modelled `FlexCostAllocationReportingGranularity` catalog
/// (`crate::ops::types::FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_VALUES`), which also carries
/// the peering member below.
pub const FLEX_COST_ALLOCATION_GRANULARITIES: &[&str] = &[
    "eni",
    "ec2",
    "subnet",
    "vpc",
    "account",
    FLEX_COST_ALLOCATION_GRANULARITY_CIDR,
];

/// The reporting granularities an Amazon VPC peering connection policy takes: the set above
/// plus `peering-id` ("valid values are `eni`, `ec2`, `subnet`, `vpc`, `account`,
/// `peering-id`, and `cidr`", `PcxFlexCostAllocationPolicyDocument$ReportingGranularity`).
pub const FLEX_COST_ALLOCATION_PCX_GRANULARITIES: &[&str] = &[
    "eni",
    "ec2",
    "subnet",
    "vpc",
    "account",
    "peering-id",
    FLEX_COST_ALLOCATION_GRANULARITY_CIDR,
];

/// "`data-transfer`" — the cost dimension every resource type can report.
pub const FLEX_COST_ALLOCATION_DIMENSION_DATA_TRANSFER: &str = "data-transfer";

/// "`data-processing`" — the cost dimension only a NAT gateway policy can report ("policies
/// can allocate data transfer charges for all three types, and data processing charges for NAT
/// gateways", `CreateNetworkingFlexCostAllocationPolicy`).
pub const FLEX_COST_ALLOCATION_DIMENSION_DATA_PROCESSING: &str = "data-processing";

/// The cost dimensions a NAT gateway policy takes: "valid values are `data-transfer` and
/// `data-processing`" (`NatFlexCostAllocationPolicyDocument$Dimensions`) — the whole modelled
/// `FlexCostAllocationCostDimension` catalog
/// (`crate::ops::types::FLEX_COST_ALLOCATION_COST_DIMENSION_VALUES`).
pub const FLEX_COST_ALLOCATION_NAT_DIMENSIONS: &[&str] = &[
    FLEX_COST_ALLOCATION_DIMENSION_DATA_TRANSFER,
    FLEX_COST_ALLOCATION_DIMENSION_DATA_PROCESSING,
];

/// The cost dimensions an EC2 instance or peering connection policy takes: "the only valid
/// value is `data-transfer`" (`InstanceFlexCostAllocationPolicyDocument$Dimensions`,
/// `PcxFlexCostAllocationPolicyDocument$Dimensions`), which is also the half of this
/// operation's own sentence that says data processing charges are allocated "for NAT gateways"
/// alone.
pub const FLEX_COST_ALLOCATION_DATA_TRANSFER_ONLY: &[&str] =
    &[FLEX_COST_ALLOCATION_DIMENSION_DATA_TRANSFER];

/// The prefix kinds a CIDR range specification takes: "valid values are `source-prefixes` and
/// `destination-prefixes`" (`FlexCostAllocationCidrRangeSpecifications$PrefixesType`). The
/// member is a plain string in the model, so this is the only place those published words are
/// enforced.
pub const FLEX_COST_ALLOCATION_PREFIXES_TYPES: &[&str] = &["source-prefixes", "destination-prefixes"];

/// How many CIDR range mappings one policy document carries: "you can specify from 1 to 100
/// mappings" (`FlexCostAllocationCidrRangeSpecifications$Prefixes`), which the member's own
/// `@length` publishes as well.
pub const FLEX_COST_ALLOCATION_PREFIX_COUNT: (usize, usize) = (1, 100);

/// How long a policy description may be: "the description can be up to 1024 characters long"
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$Description`). The member is a plain
/// `String` in the model, so this is the only place that published bound is enforced.
pub const MAX_FLEX_COST_ALLOCATION_POLICY_DESCRIPTION_CHARS: usize = 1024;

/// How many flex cost allocation policies an account holds in a Region before a create is
/// refused: "you can have up to 100 policies per account in each Amazon Web Services Region"
/// (`CreateNetworkingFlexCostAllocationPolicy`) — the account's own policies, the published
/// quota. The three further policies the same sentence allows are "one additional policy per
/// network resource type created by a DECLARATIVE policy", which no operation of this API
/// creates.
pub const MAX_FLEX_COST_ALLOCATION_POLICIES: usize = 100;

/// Whether the showback reporting of a policy that names nothing is on: "Default: true"
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$ShowBackEnabled`).
pub const DEFAULT_FLEX_COST_ALLOCATION_SHOW_BACK_ENABLED: bool = true;

/// The first version number a created policy's document is stored under: "the version number"
/// (`FlexCostAllocationPolicyVersion$Version`), whose modelled `@range` starts at 1.
pub const FIRST_FLEX_COST_ALLOCATION_POLICY_VERSION: i32 = 1;

/// How long after a policy version is created it is expected to apply to network traffic:
/// "the date and time when the policy is expected to apply to network traffic"
/// (`CreateNetworkingFlexCostAllocationPolicyResult$ExpectedEffectiveAt`).
///
/// CHOSEN: AWS publishes no span for it, so the instant is this emulator's own one span for
/// something the clock still owes ([`TRANSITION_DELAY`]) rather than a figure invented for this
/// resource. It is never slept for: the create answers the instant and a reader derives nothing
/// from it.
pub const FLEX_COST_ALLOCATION_POLICY_EFFECTIVE_DELAY: Duration = TRANSITION_DELAY;

/// Whether `id` is a well-formed flex cost allocation policy id — one EC2 could have ISSUED.
///
/// `FlexCostAllocationPolicyId` publishes its own `@pattern`, `^fcap-[a-f0-9]{17}$`, so the
/// clause is that pattern rather than the 8-or-17-digit form
/// ([`prefixed_id_is_well_formed`]) this crate reads an id whose pattern the model does not
/// publish by: only the long form is an id of this kind.
pub fn flex_cost_allocation_policy_id_is_well_formed(id: &str) -> bool {
    id.strip_prefix(&format!("{FLEX_COST_ALLOCATION_POLICY_ID_PREFIX}-"))
        .is_some_and(|suffix| {
            suffix.len() == LONG_RESOURCE_ID_DIGITS
                && suffix.chars().all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase())
        })
}

/// Refuse a value the request sent that is not a flex cost allocation policy id at all: HTTP
/// 400 [`INVALID_FLEX_COST_ALLOCATION_POLICY_ID_MALFORMED`], in the sentence AWS answered for
/// one — `Invalid flex-cost-allocation-policy id: <id>`, with the id echoed the way every
/// refusal of this crate that quotes a caller-chosen value echoes one.
pub fn invalid_flex_cost_allocation_policy_id<E>(fca_policy_id: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_FLEX_COST_ALLOCATION_POLICY_ID_MALFORMED,
        400,
        format!(
            "Invalid flex-cost-allocation-policy id: {}",
            echoed_resource_id(fca_policy_id)
        ),
    )
}

/// Refuse a request that named a policy id the account holds no policy for: HTTP 400
/// [`INVALID_FLEX_COST_ALLOCATION_POLICY_ID_NOT_FOUND`], in the sentence EC2 words every
/// unresolvable resource id with ([`id_not_found_message`]) — the same sentence this resource's
/// BULK operations carry per item.
pub fn flex_cost_allocation_policy_id_not_found<E>(fca_policy_id: &str) -> Scaffolded<E> {
    id_not_found(
        INVALID_FLEX_COST_ALLOCATION_POLICY_ID_NOT_FOUND,
        FLEX_COST_ALLOCATION_POLICY_ID_KIND,
        fca_policy_id,
    )
}

/// Refuse a create that would take the account past [`MAX_FLEX_COST_ALLOCATION_POLICIES`]:
/// HTTP 400 [`RESOURCE_LIMIT_EXCEEDED`], the code this service answers for a ceiling with no
/// code of its own.
pub fn flex_cost_allocation_policy_limit_exceeded<E>(held: usize) -> Scaffolded<E> {
    resource_limit_exceeded(format!(
        "This account holds {held} of at most {MAX_FLEX_COST_ALLOCATION_POLICIES} flex cost \
         allocation policies in this Region, so it cannot create another one"
    ))
}

/// Refuse a policy document a member of it makes invalid: HTTP 400 `InvalidParameterValue`, in
/// the sentence AWS words such a document with — `Value for parameter '<member>' is not valid.
/// Reason: <reason>`.
///
/// `member` is the request member the document arrived under
/// ([`flex_cost_allocation_policy_document_member`]) and `reason` names the member of the
/// document at fault and the rule it broke, so both variable parts come from the request and
/// the published rule rather than from any one run. The ONE wording of this class, so the
/// create and every later writer of a policy document refuse one cause one way.
pub fn invalid_flex_cost_allocation_policy_document<E>(
    member: &str,
    reason: impl ::std::fmt::Display,
) -> Scaffolded<E> {
    Scaffolded::invalid_parameter_value(format!(
        "Value for parameter '{member}' is not valid. Reason: {reason}"
    ))
}

/// The request member the policy document of `network_resource_type` arrives under: "specify
/// the policy document that matches the resource type: `NatFcaPolicyDocument` for `natgw`,
/// `InstanceFcaPolicyDocument` for `ec2`, or `PcxFcaPolicyDocument` for `pcx`"
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$NetworkResourceType`).
///
/// `None` for a word outside the modelled `FlexCostAllocationNetworkResourceType` catalog,
/// which the boundary validator refuses before any handler runs.
pub fn flex_cost_allocation_policy_document_member(
    network_resource_type: &str,
) -> Option<&'static str> {
    match network_resource_type {
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW => Some(NAT_FCA_POLICY_DOCUMENT_MEMBER),
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_EC2 => Some(INSTANCE_FCA_POLICY_DOCUMENT_MEMBER),
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX => Some(PCX_FCA_POLICY_DOCUMENT_MEMBER),
        _ => None,
    }
}

/// The reporting granularities the document of `network_resource_type` takes — the documented
/// subset of the modelled catalog each document's own member publishes
/// ([`FLEX_COST_ALLOCATION_GRANULARITIES`], [`FLEX_COST_ALLOCATION_PCX_GRANULARITIES`]).
pub fn flex_cost_allocation_granularities(network_resource_type: &str) -> &'static [&'static str] {
    if network_resource_type == FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX {
        return FLEX_COST_ALLOCATION_PCX_GRANULARITIES;
    }
    FLEX_COST_ALLOCATION_GRANULARITIES
}

/// The cost dimensions the document of `network_resource_type` takes: both for a NAT gateway,
/// data transfer alone for the other two ([`FLEX_COST_ALLOCATION_NAT_DIMENSIONS`],
/// [`FLEX_COST_ALLOCATION_DATA_TRANSFER_ONLY`]).
pub fn flex_cost_allocation_dimensions(network_resource_type: &str) -> &'static [&'static str] {
    if network_resource_type == FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW {
        return FLEX_COST_ALLOCATION_NAT_DIMENSIONS;
    }
    FLEX_COST_ALLOCATION_DATA_TRANSFER_ONLY
}

/// One policy document as every rule written for all three of them reads it: the request member
/// it arrived under, the resource type whose published words it is held to, and its own three
/// members.
///
/// The three modelled document shapes carry the same members and the same rules, differing only
/// in which words those members take, so the rules are written once over this view rather than
/// three times over the shapes.
#[derive(Debug, Clone, Copy)]
pub struct FlexCostAllocationPolicyDocumentRef<'a> {
    /// The request member the document arrived under
    /// ([`flex_cost_allocation_policy_document_member`]), which every refusal about it names.
    pub member: &'static str,
    /// The `FlexCostAllocationNetworkResourceType` the document belongs to, whose published
    /// granularity and dimension sets it is held to.
    pub network_resource_type: &'a str,
    /// "The resource granularity level at which networking costs are allocated"
    /// (`$ReportingGranularity`).
    pub reporting_granularity: &'a [String],
    /// "The cost dimensions to report" (`$Dimensions`).
    pub dimensions: &'a [String],
    /// "The CIDR range mappings to use for cost allocation" (`$CidrRangeSpecifications`).
    pub cidr_range_specifications: Option<&'a FlexCostAllocationCidrRangeSpecifications>,
}

/// Hold one policy document to every rule its members publish, or refuse it with the sentence
/// AWS words such a document with ([`invalid_flex_cost_allocation_policy_document`]).
///
/// The rules, each from the member's own documentation:
///
/// * "This parameter is required. Specify exactly one value" (`$ReportingGranularity`), and the
///   value is one of the words the document's own resource type publishes
///   ([`flex_cost_allocation_granularities`]) — a narrower set than the modelled enum, which
///   carries every resource type's words at once.
/// * "This parameter is required" (`$Dimensions`), each entry one of that resource type's
///   published dimensions ([`flex_cost_allocation_dimensions`]).
/// * "Specify this value when `ReportingGranularity` is `cidr`, and omit it otherwise"
///   (`$CidrRangeSpecifications`), whose own `$PrefixesType` takes one of two published words
///   and whose `$Prefixes` carries from 1 to 100 mappings, each naming a CIDR RANGE
///   ([`flex_cost_allocation_cidr_range`]).
///
/// Every modelled constraint — the list lengths, the enum members, the label's pattern and
/// length — is already refused by the boundary validator before a handler runs; what is checked
/// here is what the model does not express.
pub fn require_flex_cost_allocation_policy_document<E>(
    document: FlexCostAllocationPolicyDocumentRef<'_>,
) -> Result<(), Scaffolded<E>> {
    let refuse = |reason: String| -> Scaffolded<E> {
        invalid_flex_cost_allocation_policy_document(document.member, reason)
    };

    if document.reporting_granularity.len() != 1 {
        return Err(refuse(
            "reportingGranularity is required and must contain exactly one value".to_string(),
        ));
    }
    let granularities = flex_cost_allocation_granularities(document.network_resource_type);
    let granularity = document.reporting_granularity[0].as_str();
    if !granularities.contains(&granularity) {
        return Err(refuse(format!(
            "reportingGranularity {granularity} is not valid for network resource type {}. \
             Valid values are {}",
            document.network_resource_type,
            granularities.join(", ")
        )));
    }

    if document.dimensions.is_empty() {
        return Err(refuse(
            "dimensions is required and must contain at least one value".to_string(),
        ));
    }
    let dimensions = flex_cost_allocation_dimensions(document.network_resource_type);
    for dimension in document.dimensions {
        if !dimensions.contains(&dimension.as_str()) {
            return Err(refuse(format!(
                "dimensions {dimension} is not valid for network resource type {}. Valid values \
                 are {}",
                document.network_resource_type,
                dimensions.join(", ")
            )));
        }
    }

    let Some(specifications) = document.cidr_range_specifications else {
        if granularity == FLEX_COST_ALLOCATION_GRANULARITY_CIDR {
            return Err(refuse(format!(
                "cidrRangeSpecifications is required when reportingGranularity is \
                 {FLEX_COST_ALLOCATION_GRANULARITY_CIDR}"
            )));
        }
        return Ok(());
    };
    if granularity != FLEX_COST_ALLOCATION_GRANULARITY_CIDR {
        return Err(refuse(format!(
            "cidrRangeSpecifications must be omitted when reportingGranularity is not \
             {FLEX_COST_ALLOCATION_GRANULARITY_CIDR}"
        )));
    }
    if !FLEX_COST_ALLOCATION_PREFIXES_TYPES.contains(&specifications.prefixes_type.as_str()) {
        return Err(refuse(format!(
            "prefixesType {} is not valid. Valid values are {}",
            echoed_resource_id(&specifications.prefixes_type),
            FLEX_COST_ALLOCATION_PREFIXES_TYPES.join(", ")
        )));
    }
    let (fewest, most) = FLEX_COST_ALLOCATION_PREFIX_COUNT;
    if !(fewest..=most).contains(&specifications.prefixes.len()) {
        return Err(refuse(format!(
            "prefixes must contain from {fewest} to {most} mappings"
        )));
    }
    for prefix in &specifications.prefixes {
        if flex_cost_allocation_cidr_range(&prefix.cidr_range).is_none() {
            return Err(refuse(format!(
                "cidrRange {} is not a valid CIDR range",
                echoed_resource_id(&prefix.cidr_range)
            )));
        }
    }
    Ok(())
}

/// The CIDR range `value` names, or `None` when it is not one a mapping may carry.
///
/// "The CIDR range" (`FlexCostAllocationCidrMapping$CidrRange`) is a plain string of at most 43
/// characters in the model — the width of an IPv6 prefix written out in full — so what a range
/// IS lives here. A range is a CIDR block of either family, read by the one reader of that
/// question in this crate ([`canonical_cidr_block`]), written in that family's OWN notation:
/// an IPv6 address carrying an embedded IPv4 one (`::ffff:192.0.2.0`) is in neither notation
/// and is not a range this member takes.
///
/// Answering the block rather than a bare `bool` is what lets a reader report the range it
/// stored, and keeps the one parse in one place.
pub fn flex_cost_allocation_cidr_range(value: &str) -> Option<String> {
    let (address, _prefix_length) = value.split_once('/')?;
    if address.contains(':') && address.contains('.') {
        return None;
    }
    canonical_cidr_block(value)
}

/// One stored flex cost allocation policy: the modelled [`FlexCostAllocationPolicyDescription`]
/// the describe reports, beside the version list the policy's own history is.
///
/// "The policy configuration in this response is from the latest version"
/// (`FlexCostAllocationPolicyDescription$VersionExpectedEffectiveAt`), so the description holds
/// the LATEST document and [`Self::versions`] every version that has existed, oldest first —
/// the order `GetNetworkingFlexCostAllocationPolicyVersions` reports them in. The two cannot
/// drift: every writer sets the description from the version it just added.
#[derive(Debug, Clone)]
pub struct FlexCostAllocationPolicyRecord {
    /// The policy as the model shapes it, carrying its latest document.
    pub view: FlexCostAllocationPolicyDescription,
    /// Every version of the policy's document, oldest first.
    pub versions: Vec<FlexCostAllocationPolicyVersion>,
}

/// What one flex cost allocation policy is created from: the members the request chooses, with
/// every documented default already filled in by the operation that took them.
#[derive(Debug, Clone, Default)]
pub struct FlexCostAllocationPolicySpec {
    /// "The type of network resource that the policy applies to" (`$NetworkResourceType`).
    pub network_resource_type: String,
    /// "The policy document that defines cost allocation for NAT gateways"
    /// (`$NatFcaPolicyDocument`) — set only for a `natgw` policy.
    pub nat_fca_policy_document: Option<NatFlexCostAllocationPolicyDocument>,
    /// "The policy document that defines cost allocation for EC2 instances"
    /// (`$InstanceFcaPolicyDocument`) — set only for an `ec2` policy.
    pub instance_fca_policy_document: Option<InstanceFlexCostAllocationPolicyDocument>,
    /// "The policy document that defines cost allocation for Amazon VPC peering connections"
    /// (`$PcxFcaPolicyDocument`) — set only for a `pcx` policy.
    pub pcx_fca_policy_document: Option<PcxFlexCostAllocationPolicyDocument>,
    /// "Specifies whether showback reporting is enabled for the policy. Default: true"
    /// (`$ShowBackEnabled`).
    pub show_back_enabled: bool,
    /// "A description for the policy" (`$Description`).
    pub description: Option<String>,
    /// "The tags to assign to the policy" (`$TagSpecifications`).
    pub tags: Vec<Tag>,
}

/// The caller-chosen bytes one stored policy holds: its document, its description and its tags,
/// beside the `ClientToken` the token map keeps for it. The id, the ARN, the owner and the
/// instants are this module's to decide, so they are fixed-size.
///
/// The ONE definition of that charge: a create asks it against the store's budget before the
/// write and charges exactly it.
pub fn flex_cost_allocation_policy_payload_bytes(
    spec: &FlexCostAllocationPolicySpec,
    client_token: Option<&str>,
) -> usize {
    tag_list_bytes(&spec.tags)
        .saturating_add(spec.network_resource_type.len())
        .saturating_add(spec.description.as_deref().map_or(0, str::len))
        .saturating_add(flex_cost_allocation_document_bytes(
            flex_cost_allocation_spec_document(spec),
        ))
        .saturating_add(client_token.map_or(0, str::len))
}

/// The caller-chosen bytes one policy document holds: its granularity, its dimensions, and the
/// prefix kind and every range and label of its CIDR range mappings.
fn flex_cost_allocation_document_bytes(
    document: Option<FlexCostAllocationPolicyDocumentRef<'_>>,
) -> usize {
    let Some(document) = document else {
        return 0;
    };
    let words: usize = document
        .reporting_granularity
        .iter()
        .chain(document.dimensions)
        .map(String::len)
        .sum();
    let mappings = document
        .cidr_range_specifications
        .map_or(0, |specifications| {
            specifications.prefixes.iter().fold(
                specifications.prefixes_type.len(),
                |bytes, prefix| {
                    bytes
                        .saturating_add(prefix.cidr_range.len())
                        .saturating_add(prefix.cidr_label.len())
                },
            )
        });
    words.saturating_add(mappings)
}

/// The document a spec carries, as every rule written for all three documents reads it, or
/// `None` for a spec carrying none at all.
///
/// The ONE reading of "which document is this policy's", so a writer, the byte charge and the
/// idempotency comparison cannot pick a different one.
pub fn flex_cost_allocation_spec_document(
    spec: &FlexCostAllocationPolicySpec,
) -> Option<FlexCostAllocationPolicyDocumentRef<'_>> {
    flex_cost_allocation_document_ref(
        &spec.network_resource_type,
        spec.nat_fca_policy_document.as_ref(),
        spec.instance_fca_policy_document.as_ref(),
        spec.pcx_fca_policy_document.as_ref(),
    )
}

/// The document a STORED policy carries, read the same way
/// ([`flex_cost_allocation_spec_document`]) — the latest version's, which is the one the
/// description holds.
pub fn flex_cost_allocation_policy_document(
    view: &FlexCostAllocationPolicyDescription,
) -> Option<FlexCostAllocationPolicyDocumentRef<'_>> {
    flex_cost_allocation_document_ref(
        view.network_resource_type.as_deref().unwrap_or_default(),
        view.nat_fca_policy_document.as_ref(),
        view.instance_fca_policy_document.as_ref(),
        view.pcx_fca_policy_document.as_ref(),
    )
}

/// The one of the three documents that is set, as the view every rule reads — the single place
/// a policy's document is picked out of the three members that can carry one.
fn flex_cost_allocation_document_ref<'a>(
    network_resource_type: &'a str,
    nat: Option<&'a NatFlexCostAllocationPolicyDocument>,
    instance: Option<&'a InstanceFlexCostAllocationPolicyDocument>,
    pcx: Option<&'a PcxFlexCostAllocationPolicyDocument>,
) -> Option<FlexCostAllocationPolicyDocumentRef<'a>> {
    if let Some(document) = nat {
        return Some(FlexCostAllocationPolicyDocumentRef {
            member: NAT_FCA_POLICY_DOCUMENT_MEMBER,
            network_resource_type,
            reporting_granularity: &document.reporting_granularity,
            dimensions: &document.dimensions,
            cidr_range_specifications: document.cidr_range_specifications.as_ref(),
        });
    }
    if let Some(document) = instance {
        return Some(FlexCostAllocationPolicyDocumentRef {
            member: INSTANCE_FCA_POLICY_DOCUMENT_MEMBER,
            network_resource_type,
            reporting_granularity: &document.reporting_granularity,
            dimensions: &document.dimensions,
            cidr_range_specifications: document.cidr_range_specifications.as_ref(),
        });
    }
    let document = pcx?;
    Some(FlexCostAllocationPolicyDocumentRef {
        member: PCX_FCA_POLICY_DOCUMENT_MEMBER,
        network_resource_type,
        reporting_granularity: &document.reporting_granularity,
        dimensions: &document.dimensions,
        cidr_range_specifications: document.cidr_range_specifications.as_ref(),
    })
}

/// Does the policy `stored` hold what the create `asked` for — every member a create takes from
/// the request, and nothing the service decides for itself (the id, the ARN, the owner, the
/// version and the instants)?
///
/// What an idempotency replay is judged on: "unique, case-sensitive identifier that you provide
/// to ensure the idempotency of the request"
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$ClientToken`) holds for a retry of the
/// same request, so a token reused for a different policy names a policy the caller did not ask
/// for, which EC2 refuses instead. The comparison is made against the STORED policy rather than
/// against a second copy of the request, so no path can hold two readings of what was asked. The
/// tags are compared as a set, the way [`same_tags`] compares any tag list; the granularity, the
/// dimensions and the mappings are sequences the caller gave, so their order is part of what was
/// asked. The modelled shapes carry no `PartialEq`, which is why the comparison is spelled out
/// here once.
pub fn same_flex_cost_allocation_policy_request(
    stored: &FlexCostAllocationPolicyDescription,
    asked: &FlexCostAllocationPolicySpec,
) -> bool {
    stored.network_resource_type.as_deref() == Some(asked.network_resource_type.as_str())
        && stored.show_back_enabled == Some(asked.show_back_enabled)
        && stored.description == asked.description
        && same_tags(stored.tags.as_deref().unwrap_or_default(), &asked.tags)
        && same_flex_cost_allocation_policy_document(
            flex_cost_allocation_policy_document(stored),
            flex_cost_allocation_spec_document(asked),
        )
}

/// Whether two policy documents say the same thing.
fn same_flex_cost_allocation_policy_document(
    stored: Option<FlexCostAllocationPolicyDocumentRef<'_>>,
    asked: Option<FlexCostAllocationPolicyDocumentRef<'_>>,
) -> bool {
    match (stored, asked) {
        (None, None) => true,
        (Some(stored), Some(asked)) => {
            stored.member == asked.member
                && stored.reporting_granularity == asked.reporting_granularity
                && stored.dimensions == asked.dimensions
                && same_flex_cost_allocation_cidr_ranges(
                    stored.cidr_range_specifications,
                    asked.cidr_range_specifications,
                )
        }
        _ => false,
    }
}

/// Whether two CIDR range specifications carry the same prefix kind and the same mappings, in
/// the same order.
fn same_flex_cost_allocation_cidr_ranges(
    stored: Option<&FlexCostAllocationCidrRangeSpecifications>,
    asked: Option<&FlexCostAllocationCidrRangeSpecifications>,
) -> bool {
    let mapping = |prefix: &FlexCostAllocationCidrMapping| {
        (prefix.cidr_range.clone(), prefix.cidr_label.clone())
    };
    match (stored, asked) {
        (None, None) => true,
        (Some(stored), Some(asked)) => {
            stored.prefixes_type == asked.prefixes_type
                && stored.prefixes.iter().map(mapping).collect::<Vec<_>>()
                    == asked.prefixes.iter().map(mapping).collect::<Vec<_>>()
        }
        _ => false,
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// Whether another flex cost allocation policy fits inside the account's published quota
    /// ([`MAX_FLEX_COST_ALLOCATION_POLICIES`]).
    ///
    /// A create must ask this BEFORE inserting and refuse with
    /// [`flex_cost_allocation_policy_limit_exceeded`] when it answers `false`.
    pub fn has_flex_cost_allocation_policy_capacity(&self) -> bool {
        self.flex_cost_allocation_policies.len() < MAX_FLEX_COST_ALLOCATION_POLICIES
    }

    /// Store one flex cost allocation policy created at `created_at` in `region`, and answer the
    /// `FcaPolicyId` it was minted with.
    ///
    /// The id is ALLOTTED out of the id space rather than counted
    /// ([`Self::mint_allotted_long_id`]), which is the form
    /// `FlexCostAllocationPolicyId`'s own pattern publishes; the ARN is the canonical ARN of an
    /// EC2 resource of this kind; the owner is the account this emulator answers for; and the
    /// policy is stored with its first version, whose document is the one the spec carries. The
    /// bytes the record retains are NOT charged here: the create asks
    /// [`flex_cost_allocation_policy_payload_bytes`] against the store's budget before it calls
    /// this, the way every other create of this crate does.
    pub fn insert_flex_cost_allocation_policy(
        &mut self,
        spec: FlexCostAllocationPolicySpec,
        region: &str,
        created_at: SystemTime,
    ) -> String {
        let fca_policy_id = self.mint_allotted_long_id(FLEX_COST_ALLOCATION_POLICY_ID_PREFIX);
        let created = system_time_to_date_time(created_at);
        let effective = created_at
            .checked_add(FLEX_COST_ALLOCATION_POLICY_EFFECTIVE_DELAY)
            .map(system_time_to_date_time);
        let version = FlexCostAllocationPolicyVersion {
            fca_policy_id: Some(fca_policy_id.clone()),
            version: Some(FIRST_FLEX_COST_ALLOCATION_POLICY_VERSION),
            network_resource_type: Some(spec.network_resource_type.clone()),
            nat_fca_policy_document: spec.nat_fca_policy_document.clone(),
            instance_fca_policy_document: spec.instance_fca_policy_document.clone(),
            pcx_fca_policy_document: spec.pcx_fca_policy_document.clone(),
            show_back_enabled: Some(spec.show_back_enabled),
            description: spec.description.clone(),
            expected_effective_at: effective,
            created_at: Some(created),
        };
        let view = FlexCostAllocationPolicyDescription {
            fca_policy_id: Some(fca_policy_id.clone()),
            fca_policy_arn: Some(::engine::emulator_arn(
                "ec2",
                region,
                &format!("{FLEX_COST_ALLOCATION_POLICY_RESOURCE}/{fca_policy_id}"),
            )),
            network_resource_type: Some(spec.network_resource_type),
            nat_fca_policy_document: spec.nat_fca_policy_document,
            instance_fca_policy_document: spec.instance_fca_policy_document,
            pcx_fca_policy_document: spec.pcx_fca_policy_document,
            show_back_enabled: Some(spec.show_back_enabled),
            owner_account: Some(::engine::emulator_account_id().to_string()),
            description: spec.description,
            latest_version: Some(FIRST_FLEX_COST_ALLOCATION_POLICY_VERSION),
            version_expected_effective_at: effective,
            policy_created_at: Some(created),
            updated_at: Some(created),
            // "`account` - The account that owns the policy created it"
            // (`FlexCostAllocationPolicyDescription$ManagedBy`).
            managed_by: Some(MANAGED_BY_ACCOUNT.to_string()),
            tags: Some(spec.tags),
        };
        self.flex_cost_allocation_policies.insert(
            fca_policy_id.clone(),
            FlexCostAllocationPolicyRecord {
                view,
                versions: vec![version],
            },
        );
        fca_policy_id
    }

    /// The flex cost allocation policy `fca_policy_id` names, or `None` when the account holds
    /// none under that id.
    ///
    /// The ONE lookup of a policy, so every operation that acts on one named policy resolves it
    /// the same way.
    pub fn flex_cost_allocation_policy(
        &self,
        fca_policy_id: &str,
    ) -> Option<&FlexCostAllocationPolicyRecord> {
        self.flex_cost_allocation_policies.get(fca_policy_id)
    }
}
