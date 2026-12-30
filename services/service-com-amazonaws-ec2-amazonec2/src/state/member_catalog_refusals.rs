// SPDX-License-Identifier: CC0-1.0

//! EC2's own code and sentence for a value outside the catalog ONE member publishes.
//!
//! A value the model's enum rules reject is refused twice over in this service: by the
//! boundary's constraint walk, before a handler runs (`crate::service::parameter_refusals`),
//! and by the handler itself for a member it resolves against a catalog
//! ([`super::requested_word`]). EC2 answers such a refusal with the code and the sentence it
//! words for THAT PARAMETER — not with a model-constraint code over a clause that states the
//! whole value set — so the code and the sentence live here, in the one place both sides of
//! dispatch read them, and a caller reads one refusal whichever side found the value.
//!
//! ## What a refusal is keyed on
//!
//! The parameter is named by its MEMBER together with the member's own value set: the walk
//! reports a refused enum value as the value set it failed rather than as the shape that
//! declared it, and several unrelated members of this model publish the same two words
//! (`optional | required` names an IMDS token requirement on one member and a key-exchange
//! requirement on another), so neither half identifies a parameter on its own. Keyed on the
//! pair, every member of this model that names the same thing — a launch's metadata options
//! and the modify of one instance's, a launch template's data and the launch that reads it —
//! is refused in the same words, and nothing here keys on the OPERATION that carried the
//! value.
//!
//! A member whose EC2 wording this service has not recorded answers `None`, which keeps the
//! framework's own code and its request-built clause rather than inventing a second dialect
//! for a parameter whose EC2 words are not known.
//!
//! ## Where the words come from
//!
//! The fixed text of each sentence is EC2's, the words a sentence OFFERS included: AWS does not
//! offer them in the order the model declares them in, so they are written out as EC2 words
//! them and held to the member's own generated catalog by this module's own test — a catalog
//! that gains or loses a word fails there rather than leaving a sentence that offers one the
//! service does not accept. Everything else variable comes from the request: the value the
//! caller sent, bounded by the one echo every refusal of this crate quotes a request value
//! through ([`super::echoed_resource_id`]).

use crate::ops::types::{
    AFFINITY_VALUES, AGGREGATION_STATUS_ENUM_VALUES, CAPACITY_UNIT_VALUES,
    COPY_TAGS_FROM_SOURCE_VALUES, DNS_RECORD_IP_TYPE_VALUES, ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES,
    EVENT_TYPE_VALUES, FILTER_BY_DIMENSION_VALUES, FLEET_EVENT_TYPE_VALUES, HOST_TENANCY_VALUES,
    HTTP_TOKENS_STATE_VALUES, INSTANCE_AUTO_RECOVERY_STATE_VALUES,
    INSTANCE_METADATA_ENDPOINT_STATE_VALUES, INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
    INSTANCE_METADATA_TAGS_STATE_VALUES, IP_SCOPE_ENUM_VALUES, IP_VERSION_ENUM_VALUES,
    LOCK_MODE_VALUES, MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES, NETWORK_PROTOCOL_ENUM_VALUES,
    PERMISSION_GROUP_VALUES, PLACEMENT_STRATEGY_VALUES, PROTOCOL_VALUES,
    SECONDARY_NETWORK_TYPE_VALUES, SPREAD_LEVEL_VALUES, TENANCY_VALUES, VOLUME_TYPE_VALUES,
};
use crate::scaffolded::Scaffolded;

use super::{
    COPY_TAGS_FROM_SOURCE_VOLUME, INVALID_PARAMETER, INVALID_PARAMETER_VALUE, INVALID_REQUEST,
    SECONDARY_NETWORK_TYPE_RDMA, echoed_resource_id, invalid_parameter_value, is_modelled_catalog,
    parameter_enum_value_set_message, parameter_path, unpublished_word_message,
};

/// The member an IMDS token requirement is named by, on every shape that carries one
/// (`ModifyInstanceMetadataOptionsRequest$HttpTokens`,
/// `InstanceMetadataOptionsRequest$HttpTokens`, and the launch template's own).
pub const HTTP_TOKENS_MEMBER: &str = "HttpTokens";

/// The member the HTTP metadata endpoint's state is named by (`$HttpEndpoint`).
pub const HTTP_ENDPOINT_MEMBER: &str = "HttpEndpoint";

/// The member the IPv6 endpoint's state is named by (`$HttpProtocolIpv6`).
pub const HTTP_PROTOCOL_IPV6_MEMBER: &str = "HttpProtocolIpv6";

/// The member access to an instance's tags from its metadata is named by
/// (`$InstanceMetadataTags`).
pub const INSTANCE_METADATA_TAGS_MEMBER: &str = "InstanceMetadataTags";

/// The member the affinity between an instance and the Dedicated Host it runs on is named by
/// (`ModifyInstancePlacementRequest$Affinity`).
pub const AFFINITY_MEMBER: &str = "Affinity";

/// The member an instance's automatic recovery behaviour is named by
/// (`InstanceMaintenanceOptionsRequest$AutoRecovery` and the modify's own).
pub const AUTO_RECOVERY_MEMBER: &str = "AutoRecovery";

/// The member the tenancy of the hardware a resource runs on is named by
/// (`Placement$Tenancy`, `ModifyInstancePlacementRequest$Tenancy`).
pub const TENANCY_MEMBER: &str = "Tenancy";

/// The member a placement group's strategy is named by
/// (`CreatePlacementGroupRequest$Strategy`).
pub const PLACEMENT_STRATEGY_MEMBER: &str = "Strategy";

/// The member the level a spread placement group spreads over is named by
/// (`CreatePlacementGroupRequest$SpreadLevel`).
pub const SPREAD_LEVEL_MEMBER: &str = "SpreadLevel";

/// The member an EBS volume's type is named by (`CreateVolumeRequest$VolumeType`,
/// `ModifyVolumeRequest$VolumeType`).
pub const VOLUME_TYPE_MEMBER: &str = "VolumeType";

/// EC2's error code for a tenancy the service cannot place a resource with — the code its
/// clients branch on for that condition, rather than a generic parameter code.
pub const INVALID_TENANCY: &str = "InvalidTenancy";

/// Refuse a request whose placement needs a tenancy the instance does not have, the way EC2
/// does: HTTP 400 [`INVALID_TENANCY`] with the sentence the operation words for the condition.
///
/// The one constructor for that code, so a tenancy refusal this crate answers from a handler
/// carries the same code the request boundary answers for a tenancy it cannot read.
pub fn invalid_tenancy<E>(message: impl Into<String>) -> Scaffolded<E> {
    Scaffolded::service_error(INVALID_TENANCY, 400, message)
}

/// EC2's error code for an affinity between an instance and a Dedicated Host that the service
/// cannot place it with.
///
/// Each of the two members of a placement EC2 reads a WORD for carries a code of its own,
/// formed on the member it belongs to, rather than a generic parameter code.
pub const INVALID_AFFINITY: &str = "InvalidAffinity";

/// EC2's error code for a volume type it publishes no volumes of.
pub const UNKNOWN_VOLUME_TYPE: &str = "UnknownVolumeType";

/// The one fixed sentence EC2 words a placement group's strategy specification being
/// unreadable with: it states neither the value the request sent nor the strategies EC2
/// offers, so nothing of the request is echoed into it.
pub const PLACEMENT_STRATEGY_REFUSAL_MESSAGE: &str = "The placement strategy is invalid.";

/// The option members of the instance metadata service, each with the catalog it publishes and
/// the words EC2's own sentence OFFERS for it: the members whose value EC2 refuses in ONE
/// wording ([`metadata_option_refusal_message`]).
///
/// The offered words are part of EC2's fixed text rather than a rendering of the catalog — AWS
/// offers a state's words with the enabling one first, which is neither the order the model
/// declares them in nor the order codegen sorts them in — so they are written out, and held to
/// the member's own catalog by this module's own test rather than by the sentence being built
/// from it.
///
/// The three endpoint-state catalogs publish the same two words, so the member is what tells
/// them apart; the catalogs the ACCOUNT-wide defaults publish are wider (they carry a word for
/// "no preference" these per-instance members do not), so a default's own refusal is not this
/// one and is not worded here.
const METADATA_OPTION_MEMBERS: [(&str, &[&str], &str); 4] = [
    (
        HTTP_TOKENS_MEMBER,
        HTTP_TOKENS_STATE_VALUES,
        "'optional' or 'required'",
    ),
    (
        HTTP_ENDPOINT_MEMBER,
        INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
        "'enabled' or 'disabled'",
    ),
    (
        HTTP_PROTOCOL_IPV6_MEMBER,
        INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
        "'enabled' or 'disabled'",
    ),
    (
        INSTANCE_METADATA_TAGS_MEMBER,
        INSTANCE_METADATA_TAGS_STATE_VALUES,
        "'enabled' or 'disabled'",
    ),
];

/// How EC2 states a metadata option outside the catalog its member publishes: `A value of
/// '<value>' is not valid for <Member>. Specify either '<word>' or '<word>' and try again.`
///
/// The one wording for the whole option set, which is how the operation that modifies them
/// words the refusal of its hop limit too — the same sentence with the member's published RANGE
/// where this one offers its words (`crate::ops::modify_instance_metadata_options`). `offered`
/// is the words EC2 offers for that member ([`METADATA_OPTION_MEMBERS`]), and the value is the
/// caller's own, bounded by the one echo every refusal of this crate quotes a request value
/// through.
pub fn metadata_option_refusal_message(member: &str, offered: &str, value: &str) -> String {
    format!(
        "A value of '{value}' is not valid for {member}. Specify either {offered} and try again.",
        value = echoed_resource_id(value),
    )
}

/// The words EC2's sentence offers for an auto recovery outside its catalog, as that sentence
/// quotes them. Fixed text, like every other offered word list here, and held to the member's
/// own catalog by this module's own test.
const AUTO_RECOVERY_OFFERED_WORDS: &str = "\"default\" or \"disabled\"";

/// How EC2 states an `AutoRecovery` outside the catalog the member publishes: `"<value>" is
/// an invalid option for auto recovery. Specify "default" or "disabled" and try again.`
///
/// EC2 names the SETTING in words here rather than the member, and quotes with double quotes
/// rather than single ones, so the sentence is its own rather than a rendering of a shared
/// template.
pub fn auto_recovery_refusal_message(value: &str) -> String {
    format!(
        "\"{value}\" is an invalid option for auto recovery. Specify \
         {AUTO_RECOVERY_OFFERED_WORDS} and try again.",
        value = echoed_resource_id(value),
    )
}

/// How EC2's parameter layer states a value it cannot read for one member: `Invalid value
/// '<value>' for <Member>.`
///
/// The sentence states no value set at all — which words a surface accepts differs between the
/// members that carry one — so only the value the request sent is interpolated, and the member
/// is named as the API spells it. This is the wording the members of a placement are refused
/// with: the tenancy of the hardware an instance runs on, and its affinity with the host it
/// runs on.
pub fn invalid_value_for_member_message(member: &str, value: &str) -> String {
    format!(
        "Invalid value '{value}' for {member}.",
        value = echoed_resource_id(value),
    )
}

/// How EC2 states a volume type it publishes no volumes of: `Unsupported volume type
/// '<type>' for volume creation.`
///
/// One sentence for the class wherever a volume type is read — the create, the copy and the
/// modify of a volume's type — which is how EC2 words it on each of them.
pub fn unknown_volume_type_message(value: &str) -> String {
    format!(
        "Unsupported volume type '{value}' for volume creation.",
        value = echoed_resource_id(value),
    )
}

/// The suffix the members that say whether a resource type's traffic is EXCLUDED from
/// encryption enforcement carry on the per-VPC modify
/// (`smithy_query(query="shape",shape="ModifyVpcEncryptionControlRequest")` — every one of them
/// is `<Resource>Exclusion`), which is what names that parameter class beside the catalog they
/// publish: other members of this model publish the same two words.
pub const EXCLUSION_MEMBER_SUFFIX: &str = "Exclusion";

/// The words EC2's sentence OFFERS for an exclusion state, as that sentence lists them: the
/// ENABLING word first.
///
/// Fixed text, like the other offered word lists here ([`METADATA_OPTION_MEMBERS`] records the
/// rule): AWS offers a state's words with the enabling one first, which is the order the model
/// declares them in (`smithy_query(query="shape",
/// shape="VpcEncryptionControlExclusionStateInput")` reports `enable` then `disable`) and not
/// the order codegen sorts the generated catalog into — so they are written out here and held to
/// the member's own catalog by this module's own test rather than rendered from it.
pub const EXCLUSION_STATE_OFFERED_WORDS: &str = "enable, disable";

/// How EC2 states an exclusion outside the catalog a PER-VPC configuration's members publish:
/// the fixed sentence `Exclusions must be one of: [<words>]`.
///
/// RECORDED, for both surfaces that carry those members — the configuration a VPC create takes
/// and `ModifyVpcEncryptionControl` — and NOT per member: the members that say whether one
/// resource type's traffic is excluded from encryption enforcement publish the catalog
/// `VpcEncryptionControlExclusionStateInput` holds, and EC2 states the rule for that parameter
/// CLASS, so the sentence names neither the member that broke the rule nor the value it
/// carried. That is also how the `Mode` beside them is refused
/// ([`crate::ops::create_vpc_encryption_control::vpc_encryption_controls::vpc_encryption_control_mode_refusal_message`]),
/// the other enumerated parameter of this surface. The words are the ones EC2 offers, in its
/// own order ([`EXCLUSION_STATE_OFFERED_WORDS`]).
///
/// The ONE definition of the sentence, read by the boundary's walk
/// ([`member_catalog_refusal`], keyed on [`EXCLUSION_MEMBER_SUFFIX`] and the catalog) and by
/// the handlers that resolve such a member themselves, so one class cannot be refused in two
/// wordings. The ACCOUNT-wide members are a different parameter and carry the per-member
/// sentence below.
pub fn exclusions_refusal_message() -> String {
    format!("Exclusions must be one of: [{EXCLUSION_STATE_OFFERED_WORDS}]")
}

/// How EC2 states an exclusion outside the catalog an ACCOUNT-WIDE member publishes: `Value
/// (<value>) for parameter <member> is invalid. Valid values are <words>`.
///
/// The account-wide configuration names each resource type with a member of its own
/// (`ModifyAccountVpcEncryptionControlRequest`), and that refusal names the parameter and the
/// value the request sent — unlike the per-VPC sentence above, which states the class.
/// `member` is the member as the REQUEST spells it, so each operation's own spelling is named
/// rather than one taken for the other.
pub fn exclusion_state_refusal_message(member: &str, value: &str) -> String {
    format!(
        "Value ({value}) for parameter {member} is invalid. Valid values are \
         {EXCLUSION_STATE_OFFERED_WORDS}",
        value = echoed_resource_id(value),
    )
}

/// The members of the APPLICATION STATUS CHECK surface that take a word from a catalog, each
/// with the catalog it publishes and the words EC2's own sentence OFFERS for it: the members
/// that surface refuses a value for in ONE wording
/// ([`application_status_check_refusal_message`]).
///
/// The offered words are part of EC2's fixed text rather than a rendering of the catalog — the
/// sentence offers them in the order the MODEL declares them
/// (`smithy_query(query="shape",shape="AggregationStatusEnum")` reports `included` then
/// `excluded`), which is not the order codegen sorts the generated catalog into — so they are
/// written out here and held to the member's own catalog by this module's own test rather than
/// rendered from it.
const APPLICATION_STATUS_CHECK_MEMBERS: [(&str, &[&str], &str); 4] = [
    (
        "Aggregation",
        AGGREGATION_STATUS_ENUM_VALUES,
        "included, excluded",
    ),
    ("Protocol", NETWORK_PROTOCOL_ENUM_VALUES, "http, https"),
    ("IpVersion", IP_VERSION_ENUM_VALUES, "ipv4, ipv6"),
    ("IpScope", IP_SCOPE_ENUM_VALUES, "private"),
];

/// How the application status check surface states a value outside the catalog one of its
/// members publishes: `Invalid value '<value>' for parameter <Member>. Allowed values:
/// [<words>].`
///
/// One wording for every word-valued member of that surface, with the member named as the API
/// spells it, the words EC2 offers for it ([`APPLICATION_STATUS_CHECK_MEMBERS`]) and the value
/// the caller sent, bounded by the one echo every refusal of this crate quotes a request value
/// through.
pub fn application_status_check_refusal_message(
    member: &str,
    offered: &str,
    value: &str,
) -> String {
    format!(
        "Invalid value '{value}' for parameter {member}. Allowed values: [{offered}].",
        value = echoed_resource_id(value),
    )
}

/// The member the UNIT a supportability score's capacity is asked in is named by
/// (`GetCapacityManagerSupportabilityScoresRequest$CapacityUnit`).
pub const CAPACITY_UNIT_MEMBER: &str = "CapacityUnit";

/// The words EC2's sentence offers for a capacity unit, as that sentence lists them: the order
/// the model declares the `CapacityUnit` catalog in
/// (`smithy_query(query="shape",shape="CapacityUnit")` reports `vcpus` then `instances`), which
/// is not the order codegen sorts the generated catalog into. Fixed text, held to the member's
/// own catalog by this module's own test.
pub const CAPACITY_UNIT_OFFERED_WORDS: &str = "vcpus, instances";

/// How EC2 states a `CapacityUnit` outside the catalog the member publishes: `The value
/// '<value>' for CapacityUnit isn't valid. Valid values: vcpus, instances.`
pub fn capacity_unit_refusal_message(value: &str) -> String {
    format!(
        "The value '{value}' for {CAPACITY_UNIT_MEMBER} isn't valid. Valid values: \
         {CAPACITY_UNIT_OFFERED_WORDS}.",
        value = echoed_resource_id(value),
    )
}

/// The member a capacity-manager report is NARROWED by one dimension of
/// (`DimensionCondition$Dimension`), which is what names that parameter beside the catalog it
/// publishes: the member that GROUPS a report publishes the same value set
/// ([`crate::ops::types::GROUP_BY_VALUES`]) and is refused as its own parameter.
pub const FILTER_BY_DIMENSION_MEMBER: &str = "Dimension";

/// How EC2 states a `FilterBy` dimension outside the catalog the member publishes: `The
/// FilterBy dimension(s) '<value>' aren't valid.`
///
/// The sentence names the REQUEST member the condition arrived under rather than the dimension
/// member itself, and states no value set at all, so only the value the caller sent is
/// interpolated — bounded by the one echo every refusal of this crate quotes a request value
/// through.
pub fn filter_by_dimension_refusal_message(value: &str) -> String {
    format!(
        "The FilterBy dimension(s) '{value}' aren't valid.",
        value = echoed_resource_id(value),
    )
}

/// The member the TYPE of a secondary network is named by
/// (`CreateSecondaryNetworkRequest$NetworkType`).
pub const SECONDARY_NETWORK_TYPE_MEMBER: &str = "NetworkType";

/// The secondary network types EC2 OFFERS a caller in the sentence below, in the order it
/// offers them.
///
/// RECORDED: the refusal AWS answers for a type it cannot read offers `rdma` alone — not the
/// whole modelled catalog ([`crate::ops::types::SECONDARY_NETWORK_TYPE_VALUES`], which also
/// publishes the virtual-edge type this emulator serves) — so the set is stated the way the
/// service states it, and each entry names a catalog member so a regenerated catalog that
/// renamed one fails this module's own test rather than offering a spelling the service does
/// not accept.
pub const SECONDARY_NETWORK_TYPES_OFFERED: &[&str] = &[SECONDARY_NETWORK_TYPE_RDMA];

/// How EC2 states a secondary network type it cannot read: `Invalid secondary network type
/// <value>. The secondary network type must be one of the following: [rdma]`.
///
/// The value the request sent is named UNQUOTED, as that sentence writes it, and echoed through
/// the one echo every refusal of this crate quotes a caller-chosen value through.
pub fn secondary_network_type_refusal_message(value: &str) -> String {
    format!(
        "Invalid secondary network type {}. The secondary network type must be one of the \
         following: [{}]",
        echoed_resource_id(value),
        SECONDARY_NETWORK_TYPES_OFFERED.join(", "),
    )
}

/// The member the SOURCE a multi-volume snapshot copies its tags from is named by
/// (`CreateSnapshotsRequest$CopyTagsFromSource`).
pub const COPY_TAGS_FROM_SOURCE_MEMBER: &str = "CopyTagsFromSource";

/// How EC2 states a `CopyTagsFromSource` outside the catalog the member publishes:
/// `CopyTagsFromSource parameter must be volume.`
///
/// The catalog holds ONE word (`smithy_query(query="shape",shape="CopyTagsFromSource")`), and
/// the sentence states that word rather than a value set; nothing of the request is echoed into
/// it.
pub fn copy_tags_from_source_refusal_message() -> String {
    format!("{COPY_TAGS_FROM_SOURCE_MEMBER} parameter must be {COPY_TAGS_FROM_SOURCE_VOLUME}.")
}

/// The member the DNS records an endpoint's addresses are published as is named by
/// (`DnsOptionsSpecification$DnsRecordIpType`).
pub const DNS_RECORD_IP_TYPE_MEMBER: &str = "DnsRecordIpType";

/// EC2's own error code for a DNS record IP type it cannot read, the code a client branches on
/// for that refusal rather than a generic model-constraint one.
pub const INVALID_DNS_RECORD_IP_TYPE: &str = "InvalidDnsRecordIpType";

/// The record types EC2 OFFERS a caller in the sentence below, in the order it offers them —
/// neither the order codegen sorts the generated catalog into
/// ([`crate::ops::types::DNS_RECORD_IP_TYPE_VALUES`]) nor the order the model declares it in.
/// Fixed text, held to the member's own catalog by this module's own test.
pub const DNS_RECORD_IP_TYPES_OFFERED: &str = "ipv4, ipv6, dualstack, service-defined";

/// How EC2 states a `DnsRecordIpType` it cannot read: HTTP 400 [`INVALID_DNS_RECORD_IP_TYPE`]
/// with the value the request sent and the record types it accepts — `Unrecognized VPC Endpoint
/// Dns Record IP Type <value>, expected one of [ipv4, ipv6, dualstack, service-defined]`.
///
/// The sibling of the sentence EC2 words an unreadable endpoint TYPE with
/// ([`super::unrecognized_vpc_endpoint_type_message`]): the same surface, the same shape of
/// sentence, each under the code EC2 publishes for its own member.
pub fn unrecognized_dns_record_ip_type_message(value: &str) -> String {
    format!(
        "Unrecognized VPC Endpoint Dns Record IP Type {}, expected one of \
         [{DNS_RECORD_IP_TYPES_OFFERED}]",
        echoed_resource_id(value),
    )
}

/// The member the PROTOCOL a Reachability Analyzer path is analyzed for is named by
/// (`CreateNetworkInsightsPathRequest$Protocol`), as the API spells it.
pub const NETWORK_INSIGHTS_PROTOCOL_MEMBER: &str = "Protocol";

/// The member the TYPE of the events a fleet's history is narrowed to is named by
/// (`DescribeFleetHistoryRequest$EventType` and the Spot Fleet history's own `$EventType`).
pub const EVENT_TYPE_MEMBER: &str = "EventType";

/// How EC2 states an `EventType` outside the catalog its member publishes: `The EventType
/// <value> is invalid.`
///
/// The sentence names the member as the API spells it and the value the request sent — bounded
/// by the one echo every refusal of this crate quotes a request value through — and states no
/// value set at all, so the two history surfaces that carry this member are refused in it
/// whichever catalog of event types theirs publishes.
pub fn event_type_refusal_message(value: &str) -> String {
    format!(
        "The {EVENT_TYPE_MEMBER} {value} is invalid.",
        value = echoed_resource_id(value),
    )
}

/// The member the MODE a snapshot is locked in is named by (`LockSnapshotRequest$LockMode`).
pub const LOCK_MODE_MEMBER: &str = "LockMode";

/// The lock modes AWS's own validation clause states for that member, in the order it states
/// them: the governance mode first.
///
/// Fixed text, like every other offered word list here ([`METADATA_OPTION_MEMBERS`] records the
/// rule): the order is neither the one the model declares nor the one codegen sorts the
/// generated catalog into, so the words are written out and held to the member's own catalog by
/// this module's own test.
pub const LOCK_MODE_OFFERED_WORDS: &str = "governance, compliance";

/// How EC2 states a `LockMode` outside the catalog the member publishes: AWS's own validation
/// clause for a value outside a published value set
/// ([`super::parameter_enum_value_set_message`]), naming the member as the REQUEST spells it and
/// the modes it takes.
pub fn lock_mode_refusal_message(value: &str) -> String {
    parameter_enum_value_set_message(
        &parameter_path(LOCK_MODE_MEMBER),
        value,
        LOCK_MODE_OFFERED_WORDS,
    )
}

/// The member the disk image format of a VM EXPORT is named by
/// (`ExportImageRequest$DiskImageFormat`, and `ExportToS3TaskSpecification$DiskImageFormat` for
/// an instance's export): both are VM Import/Export's own surface, which refuses a format it
/// cannot read as a malformed parameter.
pub const DISK_IMAGE_FORMAT_MEMBER: &str = "DiskImageFormat";

/// The member whether a zone group is opted in to is named by
/// (`ModifyAvailabilityZoneGroupRequest$OptInStatus`).
pub const OPT_IN_STATUS_MEMBER: &str = "OptInStatus";

/// EC2's own error code for an opt-in status it cannot read — the code its clients branch on for
/// that condition, rather than a generic parameter code.
pub const INVALID_OPT_IN_STATUS: &str = "InvalidOptInStatus";

/// The opt-in statuses EC2 OFFERS in the sentence below, separated as that sentence separates
/// them (`/`) and in the order it offers them: the opting-IN word first.
///
/// Fixed text, held to the member's own catalog by this module's own test, for the reason
/// [`LOCK_MODE_OFFERED_WORDS`] records.
pub const OPT_IN_STATUS_OFFERED_WORDS: &str = "opted-in/not-opted-in";

/// How EC2 states an `OptInStatus` outside the catalog the member publishes: `Invalid opt-in
/// status provided, valid options are opted-in/not-opted-in.`
///
/// Fixed text end to end — the sentence names the setting in words rather than the member, and
/// echoes no part of the request at all.
pub fn opt_in_status_refusal_message() -> String {
    format!("Invalid opt-in status provided, valid options are {OPT_IN_STATUS_OFFERED_WORDS}.")
}

/// The member the GROUP a permission is granted to or taken from is named by
/// (`CreateVolumePermission$Group`, `LaunchPermission$Group`, `LoadPermissionRequest$Group`).
pub const PERMISSION_GROUP_MEMBER: &str = "Group";

/// The parameter EC2 names a grantee group back by in the sentence below: the name the WIRE
/// spells the flat list of them under, which every operation that takes one carries
/// (`ModifySnapshotAttributeRequest$GroupNames` and the AMI and FPGA image attribute modifies
/// each declare it with the xml name `UserGroup`).
pub const USER_GROUP_PARAMETER: &str = "UserGroup";

/// EC2's own error code for an item of an attribute whose value the service cannot use.
pub const INVALID_AMI_ATTRIBUTE_ITEM_VALUE: &str = "InvalidAMIAttributeItemValue";

/// How EC2 states a permission group outside the catalog the member publishes: `UserGroup
/// <value>`.
///
/// Terse: the parameter as the wire spells the list of groups and the value the request sent,
/// bounded by the one echo every refusal of this crate quotes a request value through. Neither
/// the value set nor a reason is stated, so nothing of the model is written into it.
pub fn permission_group_refusal_message(value: &str) -> String {
    format!(
        "{USER_GROUP_PARAMETER} {value}",
        value = echoed_resource_id(value),
    )
}

/// The member encryption support for a transit gateway is named by
/// (`ModifyTransitGatewayOptions$EncryptionSupport` and the create's own options).
pub const ENCRYPTION_SUPPORT_MEMBER: &str = "EncryptionSupport";

/// Whether `member` publishing `catalog` is a parameter EC2 refuses under its own
/// [`INVALID_PARAMETER_VALUE`] over AWS's OWN validation clause for the value.
///
/// The one shape of refusal this module cannot word, because the clause is built from the
/// violation the constraint walk reports rather than from the member and the value alone: the
/// CODE is EC2's and the sentence is AWS's, so the boundary states the code and leaves the
/// clause whole (`crate::service::parameter_refusals`). RECORDED for the member a transit
/// gateway's encryption support is named by, whose refusal carries exactly that clause.
///
/// Keyed on the member together with its value set, the way every refusal here is: the two words
/// that catalog publishes are published by many other members of this model, so neither half
/// names the parameter on its own.
pub fn catalog_refused_as_parameter_value_over_the_clause<S: AsRef<str>>(
    member: &str,
    catalog: &[S],
) -> bool {
    member == ENCRYPTION_SUPPORT_MEMBER
        && is_modelled_catalog(catalog, ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES)
}

/// EC2's code and sentence for `value` outside the catalog `member` publishes, or `None` for
/// a parameter whose EC2 wording this service has not recorded.
///
/// `member` is the member as the API spells it — upper camel, the last segment of the path
/// the constraint walk reports ([`super::parameter_member_name`]) or the name a handler
/// resolves the member under — and `catalog` is the value set the member publishes, as the
/// walk reports it or as the generated catalog holds it. The pair is what names the
/// parameter: see this module's own documentation for why neither half does on its own.
pub fn member_catalog_refusal(
    member: &str,
    catalog: &[&str],
    value: &str,
) -> Option<(&'static str, String)> {
    // The instance metadata service's option set is refused in ONE wording across its
    // members, so it is read as the family it is rather than as four arms below.
    if let Some((named, _published, offered)) = METADATA_OPTION_MEMBERS
        .iter()
        .find(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            metadata_option_refusal_message(named, offered, value),
        ));
    }

    // The word-valued members of the application status check surface, refused in ONE wording
    // across the surface, so they are read as the family they are rather than as four arms
    // below.
    if let Some((named, _published, offered)) = APPLICATION_STATUS_CHECK_MEMBERS
        .iter()
        .find(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            application_status_check_refusal_message(named, offered, value),
        ));
    }

    match member {
        AUTO_RECOVERY_MEMBER
            if is_modelled_catalog(catalog, INSTANCE_AUTO_RECOVERY_STATE_VALUES) =>
        {
            Some((INVALID_PARAMETER_VALUE, auto_recovery_refusal_message(value)))
        }
        // The two tenancy catalogs of this model publish the same words, and a member named
        // `Tenancy` carries one of them whichever shape it sits on, so either spelling of the
        // catalog is the same parameter.
        TENANCY_MEMBER
            if [TENANCY_VALUES, HOST_TENANCY_VALUES]
                .iter()
                .any(|published| is_modelled_catalog(catalog, published)) =>
        {
            Some((
                INVALID_TENANCY,
                invalid_value_for_member_message(TENANCY_MEMBER, value),
            ))
        }
        // The affinity between an instance and its Dedicated Host is the other word-valued
        // member of a placement, refused in that same sentence under the code EC2 publishes
        // for THAT member, exactly as a tenancy is.
        AFFINITY_MEMBER if is_modelled_catalog(catalog, AFFINITY_VALUES) => Some((
            INVALID_AFFINITY,
            invalid_value_for_member_message(AFFINITY_MEMBER, value),
        )),
        // The strategy and the level it spreads over are two halves of ONE specification —
        // "determines how placement groups spread instances" is only read for a spread group
        // — and EC2 refuses either of them with the one sentence about that specification.
        PLACEMENT_STRATEGY_MEMBER if is_modelled_catalog(catalog, PLACEMENT_STRATEGY_VALUES) => {
            Some((
                INVALID_PARAMETER_VALUE,
                PLACEMENT_STRATEGY_REFUSAL_MESSAGE.to_string(),
            ))
        }
        SPREAD_LEVEL_MEMBER if is_modelled_catalog(catalog, SPREAD_LEVEL_VALUES) => Some((
            INVALID_PARAMETER_VALUE,
            PLACEMENT_STRATEGY_REFUSAL_MESSAGE.to_string(),
        )),
        VOLUME_TYPE_MEMBER if is_modelled_catalog(catalog, VOLUME_TYPE_VALUES) => Some((
            UNKNOWN_VOLUME_TYPE,
            unknown_volume_type_message(value),
        )),
        // The unit a supportability score's capacity is asked in, and the dimension a
        // capacity-manager report is narrowed by: the two word-valued members of the capacity
        // manager's read surface whose refusal AWS was recorded wording, each in its own
        // sentence.
        CAPACITY_UNIT_MEMBER if is_modelled_catalog(catalog, CAPACITY_UNIT_VALUES) => Some((
            INVALID_PARAMETER_VALUE,
            capacity_unit_refusal_message(value),
        )),
        FILTER_BY_DIMENSION_MEMBER if is_modelled_catalog(catalog, FILTER_BY_DIMENSION_VALUES) => {
            Some((
                INVALID_PARAMETER_VALUE,
                filter_by_dimension_refusal_message(value),
            ))
        }
        SECONDARY_NETWORK_TYPE_MEMBER
            if is_modelled_catalog(catalog, SECONDARY_NETWORK_TYPE_VALUES) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                secondary_network_type_refusal_message(value),
            ))
        }
        COPY_TAGS_FROM_SOURCE_MEMBER
            if is_modelled_catalog(catalog, COPY_TAGS_FROM_SOURCE_VALUES) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                copy_tags_from_source_refusal_message(),
            ))
        }
        // The DNS record type of an endpoint is the second member of the VPC endpoint surface
        // EC2 answers a code of its OWN for, beside the endpoint type itself.
        DNS_RECORD_IP_TYPE_MEMBER if is_modelled_catalog(catalog, DNS_RECORD_IP_TYPE_VALUES) => {
            Some((
                INVALID_DNS_RECORD_IP_TYPE,
                unrecognized_dns_record_ip_type_message(value),
            ))
        }
        // The disk image format a VM EXPORT writes its image in: that surface is VM
        // Import/Export's, which refuses a value it cannot read as the malformed PARAMETER it is
        // ([`invalid_vm_import_parameter_message`]). The SENTENCE is generalised from the
        // recorded `license-type` refusal of that same surface rather than recorded for this
        // member itself — the template is the one that surface words every unreadable parameter
        // with, and the member is named in it the way that service names the parameter.
        DISK_IMAGE_FORMAT_MEMBER
            if is_modelled_catalog(catalog, crate::ops::types::DISK_IMAGE_FORMAT_VALUES) =>
        {
            Some((
                INVALID_PARAMETER,
                super::invalid_vm_import_parameter_message(
                    super::VM_IMPORT_DISK_IMAGE_FORMAT_PARAMETER,
                    value,
                ),
            ))
        }
        // The protocol a Reachability Analyzer path is analyzed for: that surface states every
        // member whose value it cannot read in ONE sentence
        // ([`super::network_insights_invalid_member_message`]), which is what its address and id
        // members are refused with too, so the protocol is refused in it as well.
        NETWORK_INSIGHTS_PROTOCOL_MEMBER if is_modelled_catalog(catalog, PROTOCOL_VALUES) => {
            Some((
                INVALID_PARAMETER_VALUE,
                super::network_insights_invalid_member_message(
                    NETWORK_INSIGHTS_PROTOCOL_MEMBER,
                    value,
                ),
            ))
        }
        // The type of events a fleet's history is narrowed to. The two history surfaces of this
        // model publish DIFFERENT catalogs of event types under this one member — an EC2 Fleet's
        // and a Spot Fleet's — and EC2 refuses a value outside either of them by naming the
        // member and the value alone, so either catalog is the same parameter, the way either
        // tenancy catalog is above.
        EVENT_TYPE_MEMBER
            if [FLEET_EVENT_TYPE_VALUES, EVENT_TYPE_VALUES]
                .iter()
                .any(|published| is_modelled_catalog(catalog, published)) =>
        {
            Some((INVALID_PARAMETER, event_type_refusal_message(value)))
        }
        // The mode a snapshot is locked in is the one catalog refusal of this model EC2 answers
        // its generic invalid-request code for, over AWS's own validation clause for the value:
        // the clause is the sentence, and what this service states beside it is the ORDER that
        // clause offers the modes in ([`LOCK_MODE_OFFERED_WORDS`]).
        LOCK_MODE_MEMBER if is_modelled_catalog(catalog, LOCK_MODE_VALUES) => {
            Some((INVALID_REQUEST, lock_mode_refusal_message(value)))
        }
        // Whether a zone group is opted in to: EC2 answers a code of its OWN for that member
        // ([`INVALID_OPT_IN_STATUS`]) over the sentence it words for the setting, which offers
        // the statuses a caller may ask for and echoes no part of the request.
        OPT_IN_STATUS_MEMBER
            if is_modelled_catalog(catalog, MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES) =>
        {
            Some((INVALID_OPT_IN_STATUS, opt_in_status_refusal_message()))
        }
        // The group a permission is granted to or taken from, on every attribute whose items
        // name one — a snapshot's create volume permissions, an AMI's launch permissions, an
        // FPGA image's load permissions. EC2 answers the code it publishes for an attribute item
        // it cannot use ([`INVALID_AMI_ATTRIBUTE_ITEM_VALUE`]) over the terse sentence that
        // names the parameter as the wire spells the list of groups and the value the request
        // sent.
        PERMISSION_GROUP_MEMBER if is_modelled_catalog(catalog, PERMISSION_GROUP_VALUES) => Some((
            INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
            permission_group_refusal_message(value),
        )),
        // The exclusions of the VPC Encryption Control surface, whose members are the ones
        // SUFFIXED `Exclusion`: each says whether one resource type's traffic is excluded from
        // encryption enforcement, and they publish the one catalog
        // `VpcEncryptionControlExclusionStateInput` holds — a value set other members of this
        // model publish too, so the member's own name is what KEYS the refusal here, the way
        // every other one is keyed. The sentence itself names no member and no value: EC2
        // states the rule for the exclusion parameters as a CLASS
        // ([`exclusions_refusal_message`]).
        _ if member.ends_with(EXCLUSION_MEMBER_SUFFIX)
            && is_modelled_catalog(
                catalog,
                crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES,
            ) =>
        {
            Some((INVALID_PARAMETER_VALUE, exclusions_refusal_message()))
        }
        _ => None,
    }
}

/// Refuse `value` for a `member` whose catalog does not hold it: EC2's own code and sentence
/// for that parameter where this service has recorded them ([`member_catalog_refusal`]), and
/// the generic per-parameter clause this crate words an unpublished value with otherwise
/// ([`super::unpublished_word_message`]).
///
/// The handler half of the boundary's own wording, so a value this service resolves against a
/// catalog itself is refused exactly as the constraint walk would have refused it.
pub fn unpublished_value_refusal<E>(
    member: &str,
    catalog: &'static [&'static str],
    value: &str,
) -> Scaffolded<E> {
    match member_catalog_refusal(member, catalog, value) {
        Some((code, message)) => Scaffolded::service_error(code, 400, message),
        None => invalid_parameter_value(unpublished_word_message(member, value, catalog)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence each recorded parameter is refused in, over a value outside its catalog:
    /// the fixed text is EC2's and the variable part is the caller's own.
    #[test]
    fn each_recorded_member_is_refused_in_ec2s_own_words() {
        // (the member, its catalog, a value outside it, the code, the sentence)
        let rows: [(&str, &[&str], &str, &str, &str); 26] = [
            (
                HTTP_TOKENS_MEMBER,
                HTTP_TOKENS_STATE_VALUES,
                "requires",
                INVALID_PARAMETER_VALUE,
                "A value of 'requires' is not valid for HttpTokens. Specify either 'optional' \
                 or 'required' and try again.",
            ),
            (
                HTTP_ENDPOINT_MEMBER,
                INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
                "enable",
                INVALID_PARAMETER_VALUE,
                "A value of 'enable' is not valid for HttpEndpoint. Specify either 'enabled' \
                 or 'disabled' and try again.",
            ),
            (
                HTTP_PROTOCOL_IPV6_MEMBER,
                INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
                "ipv6",
                INVALID_PARAMETER_VALUE,
                "A value of 'ipv6' is not valid for HttpProtocolIpv6. Specify either 'enabled' \
                 or 'disabled' and try again.",
            ),
            (
                INSTANCE_METADATA_TAGS_MEMBER,
                INSTANCE_METADATA_TAGS_STATE_VALUES,
                "on",
                INVALID_PARAMETER_VALUE,
                "A value of 'on' is not valid for InstanceMetadataTags. Specify either \
                 'enabled' or 'disabled' and try again.",
            ),
            (
                AUTO_RECOVERY_MEMBER,
                INSTANCE_AUTO_RECOVERY_STATE_VALUES,
                "enabled",
                INVALID_PARAMETER_VALUE,
                "\"enabled\" is an invalid option for auto recovery. Specify \"default\" or \
                 \"disabled\" and try again.",
            ),
            (
                TENANCY_MEMBER,
                HOST_TENANCY_VALUES,
                "shared",
                INVALID_TENANCY,
                "Invalid value 'shared' for Tenancy.",
            ),
            (
                AFFINITY_MEMBER,
                AFFINITY_VALUES,
                "sticky",
                INVALID_AFFINITY,
                "Invalid value 'sticky' for Affinity.",
            ),
            (
                PLACEMENT_STRATEGY_MEMBER,
                PLACEMENT_STRATEGY_VALUES,
                "clustered",
                INVALID_PARAMETER_VALUE,
                "The placement strategy is invalid.",
            ),
            (
                SPREAD_LEVEL_MEMBER,
                SPREAD_LEVEL_VALUES,
                "cabinet",
                INVALID_PARAMETER_VALUE,
                "The placement strategy is invalid.",
            ),
            (
                VOLUME_TYPE_MEMBER,
                VOLUME_TYPE_VALUES,
                "gp4",
                UNKNOWN_VOLUME_TYPE,
                "Unsupported volume type 'gp4' for volume creation.",
            ),
            (
                "EgressOnlyInternetGatewayExclusion",
                crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES,
                "maybe",
                INVALID_PARAMETER_VALUE,
                "Exclusions must be one of: [enable, disable]",
            ),
            (
                "Aggregation",
                AGGREGATION_STATUS_ENUM_VALUES,
                "partial",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'partial' for parameter Aggregation. Allowed values: [included, \
                 excluded].",
            ),
            (
                "IpScope",
                IP_SCOPE_ENUM_VALUES,
                "public",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'public' for parameter IpScope. Allowed values: [private].",
            ),
            (
                "IpVersion",
                IP_VERSION_ENUM_VALUES,
                "ipv5",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'ipv5' for parameter IpVersion. Allowed values: [ipv4, ipv6].",
            ),
            (
                "Protocol",
                NETWORK_PROTOCOL_ENUM_VALUES,
                "HTTP2",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'HTTP2' for parameter Protocol. Allowed values: [http, https].",
            ),
            (
                CAPACITY_UNIT_MEMBER,
                CAPACITY_UNIT_VALUES,
                "cores",
                INVALID_PARAMETER_VALUE,
                "The value 'cores' for CapacityUnit isn't valid. Valid values: vcpus, instances.",
            ),
            (
                FILTER_BY_DIMENSION_MEMBER,
                FILTER_BY_DIMENSION_VALUES,
                "instance-size",
                INVALID_PARAMETER_VALUE,
                "The FilterBy dimension(s) 'instance-size' aren't valid.",
            ),
            (
                SECONDARY_NETWORK_TYPE_MEMBER,
                SECONDARY_NETWORK_TYPE_VALUES,
                "efa",
                INVALID_PARAMETER_VALUE,
                "Invalid secondary network type efa. The secondary network type must be one of \
                 the following: [rdma]",
            ),
            (
                COPY_TAGS_FROM_SOURCE_MEMBER,
                COPY_TAGS_FROM_SOURCE_VALUES,
                "snapshot",
                INVALID_PARAMETER_VALUE,
                "CopyTagsFromSource parameter must be volume.",
            ),
            (
                DNS_RECORD_IP_TYPE_MEMBER,
                DNS_RECORD_IP_TYPE_VALUES,
                "ipv7",
                INVALID_DNS_RECORD_IP_TYPE,
                "Unrecognized VPC Endpoint Dns Record IP Type ipv7, expected one of [ipv4, ipv6, \
                 dualstack, service-defined]",
            ),
            (
                NETWORK_INSIGHTS_PROTOCOL_MEMBER,
                PROTOCOL_VALUES,
                "icmp",
                INVALID_PARAMETER_VALUE,
                "Protocol (icmp) is not valid",
            ),
            (
                EVENT_TYPE_MEMBER,
                FLEET_EVENT_TYPE_VALUES,
                "fleet-changes",
                INVALID_PARAMETER,
                "The EventType fleet-changes is invalid.",
            ),
            (
                EVENT_TYPE_MEMBER,
                EVENT_TYPE_VALUES,
                "fleet-change",
                INVALID_PARAMETER,
                "The EventType fleet-change is invalid.",
            ),
            (
                LOCK_MODE_MEMBER,
                LOCK_MODE_VALUES,
                "complianc",
                INVALID_REQUEST,
                "1 validation error detected: Value 'complianc' at 'lockMode' failed to satisfy \
                 constraint: Member must satisfy enum value set: [governance, compliance]",
            ),
            (
                OPT_IN_STATUS_MEMBER,
                MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES,
                "opt-in",
                INVALID_OPT_IN_STATUS,
                "Invalid opt-in status provided, valid options are opted-in/not-opted-in.",
            ),
            (
                PERMISSION_GROUP_MEMBER,
                PERMISSION_GROUP_VALUES,
                "everyone",
                INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
                "UserGroup everyone",
            ),
        ];

        for (member, catalog, value, code, message) in rows {
            let answered = member_catalog_refusal(member, catalog, value);
            assert_eq!(
                answered.as_ref().map(|(code, message)| (*code, message.as_str())),
                Some((code, message)),
                "case {member}={value:?}: expected {:?}, got {answered:?}",
                (code, message)
            );
        }
    }

    /// A member this service has recorded no wording for keeps the generic clause, and so
    /// does a member whose name is recorded but whose catalog is another parameter's: the
    /// pair is what names a parameter.
    #[test]
    fn an_unrecorded_member_or_catalog_is_not_worded_here() {
        assert_eq!(
            member_catalog_refusal("HostResourceGroupArn", &["default", "host"], "pinned"),
            None,
            "a member with no recorded wording keeps the generic clause"
        );
        assert_eq!(
            member_catalog_refusal(HTTP_TOKENS_MEMBER, SPREAD_LEVEL_VALUES, "cabinet"),
            None,
            "a recorded member name with another parameter's catalog is another parameter"
        );
        assert_eq!(
            member_catalog_refusal(TENANCY_MEMBER, &["dedicated", "default"], "host"),
            None,
            "a tenancy catalog of another surface is another parameter"
        );
        assert_eq!(
            member_catalog_refusal(
                HTTP_TOKENS_MEMBER,
                crate::ops::types::METADATA_DEFAULT_HTTP_TOKENS_STATE_VALUES,
                "mandatory"
            ),
            None,
            "the account-wide defaults publish a wider catalog, which is another parameter"
        );
    }

    /// The member whose refusal is EC2's CODE over AWS's own clause is recognised by the pair,
    /// and another member publishing the same two words is not.
    #[test]
    fn only_the_recorded_member_is_refused_over_awss_own_clause() {
        // (case, the member, its catalog, whether EC2's code is stated over AWS's clause)
        let rows: [(&str, &str, &[&str], bool); 3] = [
            (
                "a transit gateway's encryption support",
                ENCRYPTION_SUPPORT_MEMBER,
                ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES,
                true,
            ),
            (
                "another member publishing the same two words",
                "DnsSupport",
                ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES,
                false,
            ),
            (
                "the recorded member with another parameter's catalog",
                ENCRYPTION_SUPPORT_MEMBER,
                LOCK_MODE_VALUES,
                false,
            ),
        ];

        for (case, member, catalog, expected) in rows {
            let answered = catalog_refused_as_parameter_value_over_the_clause(member, catalog);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }

    /// Every word an offered-words sentence states is a word the member's own catalog
    /// publishes, and every word of that catalog is offered.
    ///
    /// The sentences state those words as EC2's fixed text — AWS does not offer them in the
    /// order the model declares them in — so this is what ties them to the model: a catalog
    /// that grows a word, or loses one, fails here rather than leaving a sentence that offers
    /// a word the service does not accept.
    #[test]
    fn every_offered_word_is_one_the_catalog_publishes() {
        // (the member, its catalog, the words its sentence offers, the quote they are in)
        let mut rows: Vec<(&str, &[&str], &str, char)> = METADATA_OPTION_MEMBERS
            .iter()
            .map(|(member, catalog, offered)| (*member, *catalog, *offered, '\''))
            .collect();
        rows.push((
            AUTO_RECOVERY_MEMBER,
            INSTANCE_AUTO_RECOVERY_STATE_VALUES,
            AUTO_RECOVERY_OFFERED_WORDS,
            '"',
        ));

        for (member, catalog, offered, quote) in rows {
            let stated: ::std::collections::BTreeSet<&str> = offered
                .split(quote)
                .filter(|word| catalog.contains(word))
                .collect();
            let published: ::std::collections::BTreeSet<&str> = catalog.iter().copied().collect();
            assert_eq!(
                stated, published,
                "case {member}: the sentence offers {offered:?}, which is not the catalog \
                 {catalog:?}"
            );
        }
    }

    /// The same rule for the opt-in statuses, whose sentence offers its words separated by a
    /// SLASH ([`OPT_IN_STATUS_OFFERED_WORDS`]): every word it states is one the member's catalog
    /// publishes, and every word of that catalog is stated.
    #[test]
    fn every_opt_in_status_offered_is_one_the_catalog_publishes() {
        let published: ::std::collections::BTreeSet<&str> =
            MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES
                .iter()
                .copied()
                .collect();
        let stated: ::std::collections::BTreeSet<&str> =
            OPT_IN_STATUS_OFFERED_WORDS.split('/').collect();
        assert_eq!(
            stated, published,
            "the sentence offers {OPT_IN_STATUS_OFFERED_WORDS:?}, which is not the catalog \
             {published:?}"
        );
    }

    /// The same rule for the EXCLUSION states, whose sentence offers its words UNQUOTED and
    /// comma-separated ([`EXCLUSION_STATE_OFFERED_WORDS`]): every word it states is one the
    /// member's catalog publishes, and every word of that catalog is stated.
    #[test]
    fn every_exclusion_state_offered_is_one_the_catalog_publishes() {
        let published: ::std::collections::BTreeSet<&str> =
            crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES
                .iter()
                .copied()
                .collect();
        let stated: ::std::collections::BTreeSet<&str> =
            EXCLUSION_STATE_OFFERED_WORDS.split(", ").collect();
        assert_eq!(
            stated, published,
            "the sentence offers {EXCLUSION_STATE_OFFERED_WORDS:?}, which is not the catalog \
             {published:?}"
        );
    }

    /// The same rule for the surfaces whose sentence offers its words comma-separated: every
    /// word each sentence states is one the member's own catalog publishes, and every word of
    /// that catalog is stated.
    #[test]
    fn every_comma_separated_offered_word_is_one_the_catalog_publishes() {
        // (what the sentence belongs to, its catalog, the words it offers)
        let mut rows: Vec<(&str, &[&str], &str)> = APPLICATION_STATUS_CHECK_MEMBERS
            .iter()
            .map(|(member, catalog, offered)| (*member, *catalog, *offered))
            .collect();
        rows.push((
            CAPACITY_UNIT_MEMBER,
            CAPACITY_UNIT_VALUES,
            CAPACITY_UNIT_OFFERED_WORDS,
        ));
        rows.push((
            DNS_RECORD_IP_TYPE_MEMBER,
            DNS_RECORD_IP_TYPE_VALUES,
            DNS_RECORD_IP_TYPES_OFFERED,
        ));
        rows.push((LOCK_MODE_MEMBER, LOCK_MODE_VALUES, LOCK_MODE_OFFERED_WORDS));

        for (member, catalog, offered) in rows {
            let stated: ::std::collections::BTreeSet<&str> = offered.split(", ").collect();
            let published: ::std::collections::BTreeSet<&str> = catalog.iter().copied().collect();
            assert_eq!(
                stated, published,
                "case {member}: the sentence offers {offered:?}, which is not the catalog \
                 {catalog:?}"
            );
        }
    }

    /// The two sentences that offer a SUBSET of the catalog their member publishes — the
    /// secondary network types AWS offers, and the one word a multi-volume snapshot copies its
    /// tags from — state only words that catalog holds.
    ///
    /// The converse does NOT hold for these two: AWS offers one secondary network type where
    /// the model publishes two, so this is what ties the written-out words to the model — a
    /// catalog that renamed the word fails here rather than leaving a sentence offering a
    /// spelling the service does not accept.
    #[test]
    fn every_offered_subset_word_is_one_the_catalog_publishes() {
        for offered in SECONDARY_NETWORK_TYPES_OFFERED {
            assert!(
                SECONDARY_NETWORK_TYPE_VALUES.contains(offered),
                "case {offered}: the sentence offers a secondary network type the catalog \
                 {SECONDARY_NETWORK_TYPE_VALUES:?} does not publish"
            );
        }
        assert!(
            COPY_TAGS_FROM_SOURCE_VALUES.contains(&COPY_TAGS_FROM_SOURCE_VOLUME),
            "the sentence states {COPY_TAGS_FROM_SOURCE_VOLUME:?}, which the catalog \
             {COPY_TAGS_FROM_SOURCE_VALUES:?} does not publish"
        );
    }
}
