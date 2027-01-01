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
    FlexCostAllocationOperationFailure, FlexCostAllocationPolicyAssociationDescription,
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

/// The id prefix every flex cost allocation policy ASSOCIATION id carries: `fcapassoc-`, from
/// `FlexCostAllocationPolicyAssociationId`'s own `@pattern` (`^fcapassoc-[a-f0-9]{17}$`,
/// `smithy_query(query="shape",shape="FlexCostAllocationPolicyAssociationId")`).
pub const FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX: &str = "fcapassoc";

/// The code EC2 answers for something that is not a flex cost allocation policy ASSOCIATION id
/// at all.
///
/// EC2 separates "not an id of this kind" from "no such resource" with a `.Malformed` code, and
/// this surface's associations carry the ASSOCIATION id family's own spelling rather than one
/// naming the resource kind — the same code family as the `InvalidAssociationID.NotFound` its
/// siblings answer ([`super::INVALID_ASSOCIATION_ID_NOT_FOUND`]), which is what EC2 clients key
/// their retry and skip logic on.
pub const INVALID_FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MALFORMED: &str =
    "InvalidAssociationID.Malformed";

/// The resource kind a flex cost allocation policy association id names, as EC2 words it in the
/// sentence that quotes one.
pub const FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_KIND: &str =
    "flex-cost-allocation-policy-association";

/// The sentence EC2 refuses a value that is no flex cost allocation policy association id at all
/// with, under [`INVALID_FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MALFORMED`] — the ONE
/// definition of it, so the refusal the request boundary gives for the MODELLED form of that id
/// (`crate::service::parameter_refusals`) and any later refusal of an id this service could never
/// have issued cannot be worded two ways.
///
/// The fixed text is AWS's, and the one variable part is the id the request sent, echoed the way
/// every refusal of this crate that quotes a caller-chosen value echoes one.
pub fn flex_cost_allocation_policy_association_id_malformed_message(
    fca_policy_association_id: &str,
) -> String {
    format!(
        "Invalid {FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_KIND} id: {}",
        echoed_resource_id(fca_policy_association_id)
    )
}

/// Refuse a request that named an association id the account holds no policy association for:
/// HTTP 400 [`super::INVALID_ASSOCIATION_ID_NOT_FOUND`], the code every association of this
/// service answers for an id that resolves to nothing, in the sentence EC2 words every
/// unresolvable resource id with ([`id_not_found_message`], naming this resource's own kind).
///
/// The `.NotFound` half of the pair whose `.Malformed` half is
/// [`INVALID_FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MALFORMED`]: the two together are what let
/// a caller tell an id of the wrong FORM from one naming nothing.
pub fn flex_cost_allocation_policy_association_id_not_found<E>(
    fca_policy_association_id: &str,
) -> Scaffolded<E> {
    id_not_found(
        INVALID_ASSOCIATION_ID_NOT_FOUND,
        FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_KIND,
        fca_policy_association_id,
    )
}

/// The `FailureCode` a batch item of this feature carries for a resource the call cannot act on:
/// "`InvalidResource` - ... (`DisassociateNetworkingFlexCostAllocationPolicy`) The association
/// doesn't exist or was already removed"
/// (`FlexCostAllocationOperationFailure$FailureCode`).
pub const FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE: &str = "InvalidResource";

/// "`direct` - The policy is associated with specific resources by resource ID"
/// (`FlexCostAllocationPolicyAssociationDescription$AssociationMode`); the whole modelled catalog
/// is [`crate::ops::types::FLEX_COST_ALLOCATION_ASSOCIATION_MODE_VALUES`], so neither word is
/// spelled twice.
pub const FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT: &str = "direct";

/// "`scope` - The policy is associated with a scope of resources in an account, Amazon VPC, or
/// subnet" (the same member).
pub const FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE: &str = "scope";

/// How long after a policy association is made it is expected to apply to network traffic:
/// "the date and time when the association is expected to apply to network traffic"
/// (`FlexCostAllocationPolicyAssociationDescription$ExpectedEffectiveAt`) — the association
/// counterpart of [`FLEX_COST_ALLOCATION_POLICY_EFFECTIVE_DELAY`], and CHOSEN for the same
/// reason: AWS publishes no span for it, so it is this emulator's one span for something the
/// clock still owes ([`TRANSITION_DELAY`]). It is never slept for.
pub const FLEX_COST_ALLOCATION_ASSOCIATION_EFFECTIVE_DELAY: Duration = TRANSITION_DELAY;

/// The `FailureCode` a batch item carries for a network resource that already answers to a
/// policy: "`ResourceAlreadyAssociated` - (`AssociateNetworkingFlexCostAllocationPolicy`) The
/// resource already has an active association"
/// (`FlexCostAllocationOperationFailure$FailureCode`).
pub const FLEX_COST_ALLOCATION_FAILURE_RESOURCE_ALREADY_ASSOCIATED: &str =
    "ResourceAlreadyAssociated";

/// How many network resources ONE association request may name: "A request can associate up to
/// 20 resources" (`AssociateNetworkingFlexCostAllocationPolicy`), counted over the resources
/// both of its members name together — "A request can include at most 20 distinct resources in
/// total" (`AssociateNetworkingFlexCostAllocationPolicyRequest$NetworkResourceIds`). Each member
/// carries at most 20 entries by its own `@length`, so this is the bound a request naming the
/// resource ids AND a scope is held to.
pub const MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES: usize = 20;

/// How many active associations ONE policy holds before a further association is refused: "A
/// policy can have up to 100 active associations"
/// (`AssociateNetworkingFlexCostAllocationPolicy`).
pub const MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS: usize = 100;

/// "`account`" — the `FlexCostAllocationNetworkResourceScopeType` member whose scope is defined
/// by account ids ("Valid values are `account`, `vpc`, and `subnet`",
/// `FlexCostAllocationNetworkResourceScope$ResourceType`); the whole modelled catalog is
/// [`crate::ops::types::FLEX_COST_ALLOCATION_NETWORK_RESOURCE_SCOPE_TYPE_VALUES`], so no word is
/// spelled twice.
pub const FLEX_COST_ALLOCATION_SCOPE_TYPE_ACCOUNT: &str = "account";

/// "`vpc`" — the same catalog's member whose scope is defined by Amazon VPC ids.
pub const FLEX_COST_ALLOCATION_SCOPE_TYPE_VPC: &str = "vpc";

/// "`subnet`" — the same catalog's member whose scope is defined by subnet ids.
pub const FLEX_COST_ALLOCATION_SCOPE_TYPE_SUBNET: &str = "subnet";

/// The batch item one requested association id the account holds no association under is
/// reported as: "`InvalidResource` ... The association doesn't exist or was already removed"
/// (`FlexCostAllocationOperationFailure$FailureCode`), in the sentence AWS answers for one —
/// `The association <id> does not exist or is not accessible to the caller.`
///
/// The ONE place that item is built, so every operation of this feature that reports a batch
/// item for an association it could not resolve words it the same way.
pub fn flex_cost_allocation_association_not_found(
    fca_policy_association_id: &str,
) -> FlexCostAllocationOperationFailure {
    FlexCostAllocationOperationFailure {
        resource_id: Some(fca_policy_association_id.to_string()),
        failure_code: Some(FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE.to_string()),
        failure_reason: Some(format!(
            "The association {fca_policy_association_id} does not exist or is not accessible to \
             the caller."
        )),
    }
}

/// The batch item one network resource THIS call cannot act on is reported as: "`InvalidResource`
/// - (`AssociateNetworkingFlexCostAllocationPolicy`) The resource ID is malformed, the resource
/// type doesn't match the policy, or the scope is an account other than yours"
/// (`FlexCostAllocationOperationFailure$FailureCode`).
///
/// `reason` names which of those it was, so "the reason for the failure"
/// (`$FailureReason`) tells the caller what to fix. The ONE place that item is built.
pub fn flex_cost_allocation_invalid_resource(
    network_resource_id: &str,
    reason: impl ::std::fmt::Display,
) -> FlexCostAllocationOperationFailure {
    FlexCostAllocationOperationFailure {
        resource_id: Some(network_resource_id.to_string()),
        failure_code: Some(FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE.to_string()),
        failure_reason: Some(reason.to_string()),
    }
}

/// The batch item one network resource that already answers to a policy is reported as: "A network
/// resource can have only one active association, across all policies. If a resource is already
/// associated, the response includes it in the failures with the code
/// `ResourceAlreadyAssociated`" (`AssociateNetworkingFlexCostAllocationPolicy`).
///
/// The policy the resource is already associated with is named in the reason, because that is what
/// a caller has to disassociate before this request can be made again.
pub fn flex_cost_allocation_resource_already_associated(
    network_resource_id: &str,
    fca_policy_id: &str,
) -> FlexCostAllocationOperationFailure {
    FlexCostAllocationOperationFailure {
        resource_id: Some(network_resource_id.to_string()),
        failure_code: Some(FLEX_COST_ALLOCATION_FAILURE_RESOURCE_ALREADY_ASSOCIATED.to_string()),
        failure_reason: Some(format!(
            "The resource {network_resource_id} already has an active association with policy \
             {fca_policy_id}."
        )),
    }
}

/// The id prefix a network resource of `network_resource_type` carries: a NAT gateway's
/// ([`NAT_GATEWAY_ID_PREFIX`]), a peering connection's ([`VPC_PEERING_CONNECTION_ID_PREFIX`]) or
/// an instance's ([`INSTANCE_ID_PREFIX`]), for the three types a policy may apply to ("Valid
/// values are `natgw` (NAT gateway), `pcx` (Amazon VPC peering connection), and `ec2` (EC2
/// instance)", `FlexCostAllocationNetworkResourceType`).
///
/// `None` for a word outside that catalog, which no stored policy carries.
pub fn flex_cost_allocation_network_resource_id_prefix(
    network_resource_type: &str,
) -> Option<&'static str> {
    match network_resource_type {
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW => Some(NAT_GATEWAY_ID_PREFIX),
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX => Some(VPC_PEERING_CONNECTION_ID_PREFIX),
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_EC2 => Some(INSTANCE_ID_PREFIX),
        _ => None,
    }
}

/// Whether `network_resource_id` is an id of the kind a policy applying to
/// `network_resource_type` allocates the costs of — the one reading of "the resource ID is
/// malformed, the resource type doesn't match the policy"
/// (`FlexCostAllocationOperationFailure$FailureCode`), which are the two halves of this one
/// question: a value outside the EC2 id form ([`prefixed_id_is_well_formed`]) names no resource at
/// all, and one carrying another kind's prefix names a resource of a type this policy says
/// nothing about.
pub fn flex_cost_allocation_network_resource_matches(
    network_resource_type: &str,
    network_resource_id: &str,
) -> bool {
    flex_cost_allocation_network_resource_id_prefix(network_resource_type)
        .is_some_and(|prefix| prefixed_id_is_well_formed(prefix, network_resource_id))
}

/// Whether `resource_id` is one of "the IDs of the resources owned by you that define the scope"
/// of `scope_type` (`FlexCostAllocationNetworkResourceScope$ResourceIds`): this account's own id
/// for an `account` scope — the other half of "the scope is an account other than yours"
/// (`FlexCostAllocationOperationFailure$FailureCode`) — and an id of the named kind for an Amazon
/// VPC or a subnet scope.
pub fn flex_cost_allocation_scope_resource_is_own(scope_type: &str, resource_id: &str) -> bool {
    match scope_type {
        FLEX_COST_ALLOCATION_SCOPE_TYPE_ACCOUNT => resource_id == ::engine::emulator_account_id(),
        FLEX_COST_ALLOCATION_SCOPE_TYPE_VPC => prefixed_id_is_well_formed(VPC_ID_PREFIX, resource_id),
        FLEX_COST_ALLOCATION_SCOPE_TYPE_SUBNET => {
            prefixed_id_is_well_formed(SUBNET_ID_PREFIX, resource_id)
        }
        _ => false,
    }
}

/// Refuse a request naming more network resources than one call may associate
/// ([`MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES`]): HTTP 400 `InvalidParameterCombination`,
/// the code EC2 answers where no single parameter is wrong but the parameters cannot hold
/// together — each list is inside its own `@length` here, and it is the resources they name
/// TOGETHER that are too many.
pub fn too_many_flex_cost_allocation_resources<E>(named: usize) -> Scaffolded<E> {
    Scaffolded::invalid_parameter_combination(format!(
        "The request names {named} distinct network resources, above the maximum of \
         {MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES} a single request can associate"
    ))
}

/// Refuse a request that would take one policy past the associations it may hold
/// ([`MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS`]): HTTP 400 [`RESOURCE_LIMIT_EXCEEDED`], the
/// code this service answers for a ceiling with no code of its own — the association counterpart
/// of [`flex_cost_allocation_policy_limit_exceeded`].
///
/// A ceiling is a fact of the POLICY rather than of one resource, so it refuses the whole call
/// instead of being reported per item: the published failure codes name no such cause
/// (`FlexCostAllocationOperationFailure$FailureCode`).
pub fn flex_cost_allocation_policy_association_limit_exceeded<E>(
    fca_policy_id: &str,
    held: usize,
    wanted: usize,
) -> Scaffolded<E> {
    resource_limit_exceeded(format!(
        "Flex cost allocation policy {fca_policy_id} holds {held} of at most \
         {MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS} active associations, so it cannot be \
         associated with {wanted} more network resources"
    ))
}

/// What one `ClientToken` of an association request names: the REQUEST it was first given with —
/// the policy and the distinct network resources it asked for — and the associations that request
/// made.
///
/// "Unique, case-sensitive identifier that you provide to ensure the idempotency of the request"
/// (`AssociateNetworkingFlexCostAllocationPolicyRequest$ClientToken`) holds for a RETRY of the same
/// request, so the request itself is what a replay is judged against: a token replayed with any
/// other request — another policy, another set of resources, a wider or a narrower one, or the same
/// resources named another way — names associations the caller did not ask for, which EC2 refuses
/// instead of answering. The resources are held in the order the request named them, that order
/// being the order the answer reports them in, the way every other sequence a caller gives is part
/// of what was asked.
#[derive(Debug, Clone)]
pub struct FlexCostAllocationPolicyAssociationClaim {
    /// The `FcaPolicyId` the request associated the resources with.
    pub fca_policy_id: String,
    /// "The type of scope" (`FlexCostAllocationNetworkResourceScope$ResourceType`) the request
    /// named, and `None` for one naming no scope at all: the same ids define a different set of
    /// resources under a different scope type, so it is part of what was asked.
    pub network_resource_scope_type: Option<String>,
    /// The distinct network resources the request named, each with the mode it was named in, in the
    /// order it named them — a resource named directly and the same id defining a scope are two
    /// different requests.
    pub network_resources: Vec<(String, String)>,
    /// The `FcaPolicyAssociationId`s that request minted, in the order it made them.
    pub fca_policy_association_ids: Vec<String>,
}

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
        flex_cost_allocation_policy_id_malformed_message(fca_policy_id),
    )
}

/// The sentence [`invalid_flex_cost_allocation_policy_id`] carries, on its own — the ONE
/// definition of it, so the refusal the handler gives for an id it could never have issued and
/// the refusal the request boundary gives for the MODELLED form of that id
/// (`crate::service::parameter_refusals`) cannot be worded two ways.
pub fn flex_cost_allocation_policy_id_malformed_message(fca_policy_id: &str) -> String {
    format!(
        "Invalid flex-cost-allocation-policy id: {}",
        echoed_resource_id(fca_policy_id)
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
    Scaffolded::invalid_parameter_value(flex_cost_allocation_policy_document_message(
        member, reason,
    ))
}

/// The sentence [`invalid_flex_cost_allocation_policy_document`] carries, on its own — the ONE
/// definition of it, so the refusal a handler gives for a document rule and the refusal the
/// request boundary gives for the MODELLED half of that same rule cannot be worded two ways
/// ([`super::flex_cost_allocation_document_rule_message`], which is where the boundary reads it).
pub fn flex_cost_allocation_policy_document_message(
    member: &str,
    reason: impl ::std::fmt::Display,
) -> String {
    format!("Value for parameter '{member}' is not valid. Reason: {reason}")
}

/// The reason EC2 states for a document whose `ReportingGranularity` does not carry exactly one
/// value: "this parameter is required. Specify exactly one value"
/// (`NatFlexCostAllocationPolicyDocument$ReportingGranularity`), which the member's own modelled
/// `@length` of 1..1 states as well.
///
/// Named here because BOTH sides of dispatch answer it: the handler that reads a document, and
/// the request boundary for the `@length` half of the same rule.
pub const FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_COUNT_REASON: &str =
    "reportingGranularity is required and must contain exactly one value";

/// The reason EC2 states for a document carrying no cost dimension at all: "this parameter is
/// required" (`NatFlexCostAllocationPolicyDocument$Dimensions`), which the member's own modelled
/// `@required` states as well.
///
/// Named here for the same reason as the granularity's: both sides of dispatch answer it.
pub const FLEX_COST_ALLOCATION_DIMENSIONS_COUNT_REASON: &str =
    "dimensions is required and must contain at least one value";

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
            FLEX_COST_ALLOCATION_REPORTING_GRANULARITY_COUNT_REASON.to_string(),
        ));
    }
    let granularities = flex_cost_allocation_granularities(document.network_resource_type);
    let granularity = document.reporting_granularity[0].as_str();
    if !granularities.contains(&granularity) {
        return Err(refuse(flex_cost_allocation_granularity_reason(
            granularity,
            document.network_resource_type,
        )));
    }

    if document.dimensions.is_empty() {
        return Err(refuse(
            FLEX_COST_ALLOCATION_DIMENSIONS_COUNT_REASON.to_string(),
        ));
    }
    let dimensions = flex_cost_allocation_dimensions(document.network_resource_type);
    for dimension in document.dimensions {
        if !dimensions.contains(&dimension.as_str()) {
            return Err(refuse(flex_cost_allocation_dimension_reason(
                dimension,
                document.network_resource_type,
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
        return Err(refuse(flex_cost_allocation_prefixes_type_reason(
            &specifications.prefixes_type,
        )));
    }
    let (fewest, most) = FLEX_COST_ALLOCATION_PREFIX_COUNT;
    if !(fewest..=most).contains(&specifications.prefixes.len()) {
        return Err(refuse(flex_cost_allocation_prefix_count_reason()));
    }
    for prefix in &specifications.prefixes {
        if flex_cost_allocation_cidr_range(&prefix.cidr_range).is_none() {
            return Err(refuse(flex_cost_allocation_cidr_range_reason(
                &prefix.cidr_range,
            )));
        }
    }
    Ok(())
}

/// The reason EC2 states for a reporting granularity the document's own resource type does not
/// publish: the value, the resource type and the words that type takes
/// ([`flex_cost_allocation_granularities`]).
///
/// Named here because BOTH sides of dispatch answer it: the handler, for a word inside the
/// MODELLED catalog that the resource type does not take, and the request boundary, for a word
/// outside that catalog altogether ([`super::flex_cost_allocation_document_rule_message`]) — one
/// rule, so one sentence.
pub fn flex_cost_allocation_granularity_reason(value: &str, network_resource_type: &str) -> String {
    format!(
        "reportingGranularity {} is not valid for network resource type \
         {network_resource_type}. Valid values are {}",
        echoed_resource_id(value),
        flex_cost_allocation_granularities(network_resource_type).join(", "),
    )
}

/// How EC2 names a network resource type in the clause that refuses a cost dimension: the
/// resource FAMILY's own short name rather than the wire word the request sent — `natgw` is named
/// `NAT` and `pcx` `VPC Peering` in the recorded refusals of each, so the `ec2` document's is the
/// family name of an EC2 instance.
///
/// `None` for a word outside the modelled `FlexCostAllocationNetworkResourceType` catalog, which
/// the boundary validator refuses before any handler runs.
fn flex_cost_allocation_resource_family(network_resource_type: &str) -> Option<&'static str> {
    match network_resource_type {
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_NATGW => Some("NAT"),
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_PCX => Some("VPC Peering"),
        FLEX_COST_ALLOCATION_RESOURCE_TYPE_EC2 => Some("EC2"),
        _ => None,
    }
}

/// The reason EC2 states for a cost dimension the document's own resource type does not publish:
/// `Invalid dimension for <family>: '<value>'. Allowed: [<the dimensions that type takes>]`.
///
/// The fixed text is AWS's, from the recorded refusals of a NAT gateway and a peering connection
/// document alike; the variable parts are the rejected dimension, quoted and echoed verbatim from
/// the request (bounded the way every echo of a caller-chosen value in this crate is), the
/// resource family the type names ([`flex_cost_allocation_resource_family`]), and the set that
/// type publishes ([`flex_cost_allocation_dimensions`]), rendered as a bracketed list.
///
/// The comparison the reason reports on is case-sensitive, so a correctly-spelled but miscased
/// word is refused by this same sentence with the spelling the request sent.
pub fn flex_cost_allocation_dimension_reason(value: &str, network_resource_type: &str) -> String {
    format!(
        "Invalid dimension for {}: '{}'. Allowed: [{}]",
        flex_cost_allocation_resource_family(network_resource_type)
            .unwrap_or(network_resource_type),
        echoed_resource_id(value),
        flex_cost_allocation_dimensions(network_resource_type).join(", "),
    )
}

/// The reason EC2 states for a prefix kind outside the two words a CIDR range specification
/// publishes ([`FLEX_COST_ALLOCATION_PREFIXES_TYPES`]).
pub fn flex_cost_allocation_prefixes_type_reason(value: &str) -> String {
    format!(
        "prefixesType {} is not valid. Valid values are {}",
        echoed_resource_id(value),
        FLEX_COST_ALLOCATION_PREFIXES_TYPES.join(", ")
    )
}

/// The reason EC2 states for a mapping count outside the published range
/// ([`FLEX_COST_ALLOCATION_PREFIX_COUNT`], which is the `@length` the member carries as well).
pub fn flex_cost_allocation_prefix_count_reason() -> String {
    let (fewest, most) = FLEX_COST_ALLOCATION_PREFIX_COUNT;
    format!("prefixes must contain from {fewest} to {most} mappings")
}

/// The reason EC2 states for a mapping whose CIDR range is none
/// ([`flex_cost_allocation_cidr_range`]) — which the member's own `@length` states the width
/// half of.
pub fn flex_cost_allocation_cidr_range_reason(value: &str) -> String {
    format!(
        "cidrRange {} is not a valid CIDR range",
        echoed_resource_id(value)
    )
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

    /// Store one association between the policy `fca_policy_id` and the network resource
    /// `network_resource_id`, made at `associated_at`, and answer the `FcaPolicyAssociationId` it
    /// was minted with.
    ///
    /// The id is ALLOTTED out of the id space ([`Self::mint_allotted_long_id`]), which is the
    /// `fcapassoc-` plus 17 lowercase hexadecimal digits form
    /// `FlexCostAllocationPolicyAssociationId`'s own pattern publishes; the owner is the account
    /// this emulator answers for; the association is `account`-managed ([`MANAGED_BY_ACCOUNT`])
    /// because the account's own call is what made it — the enum's other member names an
    /// association an Organizations declarative policy created, which no operation of this API
    /// can make and which, per that member's own documentation, cannot be removed. The instant
    /// it is expected to apply to traffic is one span later
    /// ([`FLEX_COST_ALLOCATION_ASSOCIATION_EFFECTIVE_DELAY`]).
    ///
    /// `association_mode` is the mode the association was made in,
    /// [`FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT`] for one the request named the resource of
    /// and [`FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE`] for one a scope covers.
    pub fn insert_flex_cost_allocation_policy_association(
        &mut self,
        fca_policy_id: &str,
        network_resource_id: &str,
        association_mode: &str,
        associated_at: SystemTime,
    ) -> String {
        let fca_policy_association_id =
            self.mint_allotted_long_id(FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX);
        let associated = system_time_to_date_time(associated_at);
        let effective = associated_at
            .checked_add(FLEX_COST_ALLOCATION_ASSOCIATION_EFFECTIVE_DELAY)
            .map(system_time_to_date_time);
        self.flex_cost_allocation_policy_associations.insert(
            fca_policy_association_id.clone(),
            FlexCostAllocationPolicyAssociationDescription {
                fca_policy_association_id: Some(fca_policy_association_id.clone()),
                fca_policy_id: Some(fca_policy_id.to_string()),
                network_resource_id: Some(network_resource_id.to_string()),
                owner_account: Some(::engine::emulator_account_id().to_string()),
                associated_at: Some(associated),
                expected_effective_at: effective,
                association_mode: Some(association_mode.to_string()),
                managed_by: Some(MANAGED_BY_ACCOUNT.to_string()),
            },
        );
        fca_policy_association_id
    }

    /// The policy association `fca_policy_association_id` names, or `None` when the account holds
    /// none under that id.
    ///
    /// The ONE lookup of an association, so every operation that acts on one resolves it the same
    /// way.
    pub fn flex_cost_allocation_policy_association(
        &self,
        fca_policy_association_id: &str,
    ) -> Option<&FlexCostAllocationPolicyAssociationDescription> {
        self.flex_cost_allocation_policy_associations
            .get(fca_policy_association_id)
    }

    /// The ACTIVE association the network resource `network_resource_id` already answers to, under
    /// ANY policy, or `None` when it answers to none.
    ///
    /// "A network resource can have only one active association, across all policies"
    /// (`AssociateNetworkingFlexCostAllocationPolicy`), so the question is asked of the whole
    /// association slice rather than of one policy's share of it.
    pub fn flex_cost_allocation_resource_association(
        &self,
        network_resource_id: &str,
    ) -> Option<&FlexCostAllocationPolicyAssociationDescription> {
        self.flex_cost_allocation_policy_associations
            .values()
            .find(|association| {
                association.network_resource_id.as_deref() == Some(network_resource_id)
            })
    }

    /// How many active associations the policy `fca_policy_id` holds — what
    /// [`MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS`] is asked against before a further
    /// association is stored.
    pub fn flex_cost_allocation_policy_association_count(&self, fca_policy_id: &str) -> usize {
        self.flex_cost_allocation_policy_associations
            .values()
            .filter(|association| association.fca_policy_id.as_deref() == Some(fca_policy_id))
            .count()
    }

    /// Remove the policy association `fca_policy_association_id` names, answering it, or `None`
    /// when the account holds none under that id — which is what makes a second removal of one id
    /// report that it "was already removed"
    /// (`FlexCostAllocationOperationFailure$FailureCode`) rather than succeed twice.
    pub fn remove_flex_cost_allocation_policy_association(
        &mut self,
        fca_policy_association_id: &str,
    ) -> Option<FlexCostAllocationPolicyAssociationDescription> {
        self.flex_cost_allocation_policy_associations
            .remove(fca_policy_association_id)
    }
}
