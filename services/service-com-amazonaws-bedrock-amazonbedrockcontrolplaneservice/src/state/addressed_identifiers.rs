// SPDX-License-Identifier: CC0-1.0

//! What this service reads an identifier a request ADDRESSES a resource by as, before it
//! consults the store, and the fixed sentence a value it could not resolve to a resource of
//! this endpoint is refused with.
//!
//! # The rule
//!
//! An identifier is READ before it is looked up. A value this endpoint cannot resolve to a
//! resource — an ARN whose partition is not the one this endpoint mints ARNs in, or a
//! resource id outside the form that resource's own ids take — names nothing the store could
//! hold, so it is refused with 400 `ValidationException` and that family's own fixed
//! sentence, and the 404 `ResourceNotFoundException` is kept for an identifier this service
//! COULD read that names no resource. The two say different things to a client: the first
//! reports a request to fix, the second a resource that may appear or may have gone, and a
//! client that branches on the status or the error code takes the wrong branch when one
//! arrives where the other belongs.
//!
//! WHICH values each family's read covers follows from the FORM its own ids take, which the
//! model states — `GuardrailId`'s `@length` for a guardrail, the `prompt-router/[a-z0-9]{12}`
//! `TaggableResourcesArn` spells for a router of the account — and from the catalogue this
//! service publishes for the resources it publishes itself. The sentences, and which families
//! are read this way, are RECORDED (`simparity-wire-aws-v1`) rather than modelled: nothing in
//! the model marks the difference, which is why each is stated here once and read by every
//! operation that resolves that family's identifier.
//!
//! The sentence a value OUTSIDE a member's own modelled form draws is
//! [`super::self_read_identifiers`]' rule, and the layer that answers it is
//! `crate::service`'s refusal seam: this module is about the values a member's form ADMITS,
//! which reach the operation.

use super::*;

/// What this service answers for an identifier it read and could not resolve to a resource of
/// this endpoint: a `guardrailIdentifier` naming no guardrail id, and a policy ARN of a
/// partition this endpoint does not serve.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock reports that the ARN is not one
/// it will take and carries no part of the request in it — not the value, not the member that
/// carried it, not the resource type. The batch inference job family answers the same words
/// for an identifier it could not read ([`super::JOB_ARN_INVALID`]), which is stated beside
/// that family's own identifier rules; the two are recorded independently, so neither is
/// evidence about the other and each keeps its own constant.
pub const PROVIDED_ARN_INVALID: &str = "The provided ARN is invalid.";

/// The longest a `guardrailId` may be, as `GuardrailId` declares it
/// (`@length(max: 64)`, `^[a-z0-9]+$`,
/// `smithy_query(query="shape",shape="GuardrailId")`).
///
/// `GuardrailIdentifier` — the member every guardrail operation addresses a guardrail by —
/// admits a far longer value than any guardrail id can be: its own `@length(max: 2048)` bounds
/// the whole identifier, which has to hold the guardrail's ARN as well as the bare id. So a
/// value inside that member's form can still carry an id no guardrail could have, which is
/// what this bound decides ([`unreadable_guardrail_identifier`]).
pub const GUARDRAIL_ID_MAX_LENGTH: usize = 64;

/// The member a refusal names the guardrail id this service READ out of a
/// `guardrailIdentifier` at: `guardrailId`, the member every guardrail operation reports that
/// id back under (`smithy_query(query="operation",operation="GetGuardrail")`).
///
/// The id is read out of the identifier the request LINE carries, so the member the clause
/// names is the one the id was read INTO rather than the one the request spelled.
pub const GUARDRAIL_ID_MEMBER: &str = "guardrailId";

/// How a value this service read an identifier off is refused, for a value it could not use.
///
/// The two say different things to a caller, and which one a value draws follows from how far
/// the read got:
///
/// * a value this service could not read as an identifier AT ALL draws that family's own fixed
///   sentence, which names no member, no expression and no part of the request;
/// * a value it DID read, whose identifier is outside a bound the MODEL declares for the
///   identifier itself, keeps the constraint envelope that bound is worded in — stated at the
///   member this service read the identifier into, which is not the member the request spelled.
///
/// Both are recorded (`simparity-wire-aws-v1`): a `guardrailIdentifier` too long to read is
/// refused with the first and one carrying a guardrail id past `GuardrailId`'s own `@length`
/// with the second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentifierRefusal {
    /// This service's own fixed sentence for an identifier it could not read.
    Sentence(&'static str),
    /// The modelled `@length` MAXIMUM the identifier this service read is past, as the member
    /// path it read the identifier into, the identifier it read there and that bound.
    ReadIdentifierPastItsBound {
        /// The member path the clause names — the member the identifier was read INTO.
        member: &'static str,
        /// The identifier this service read, which the clause quotes.
        identifier: String,
        /// The `@length` maximum the model declares for it.
        max: usize,
    },
}

impl IdentifierRefusal {
    /// The `$.message` this refusal states, for a refusal reached on `operation` (`None`
    /// where the layer wording it is not handed one).
    ///
    /// The envelope half is worded by the ONE formatter every input-constraint refusal of this
    /// service goes through (`crate::service::validation`), so a clause this service states
    /// about a member it READ an identifier into reads exactly as a clause the modelled walk
    /// produces — the same requirement wording, and the same decision about quoting the value.
    #[must_use]
    pub fn message(&self, operation: Option<&str>) -> String {
        match self {
            Self::Sentence(sentence) => (*sentence).to_string(),
            Self::ReadIdentifierPastItsBound {
                member,
                identifier,
                max,
            } => crate::service::validation::read_member_envelope(
                operation,
                member,
                identifier,
                ::smithy_server_runtime::ViolationKind::MaxLength(
                    i64::try_from(*max).unwrap_or(i64::MAX),
                ),
            )
            .unwrap_or_else(|| PROVIDED_ARN_INVALID.to_string()),
        }
    }
}

/// How a `guardrailIdentifier` this service could not use is refused, or `None` when it read
/// the value as a guardrail id.
///
/// The id is the bare identifier, or the resource half of the guardrail's ARN
/// ([`guardrail_id_of`]) — the two spellings `GuardrailIdentifier` admits — and a guardrail id
/// is bounded by [`GUARDRAIL_ID_MAX_LENGTH`], so a longer one names no guardrail this service
/// could hold whatever the store contains. The CHARACTERS an id may hold are the member's own
/// expression, which the modelled walk ahead of every handler already refuses, so they are not
/// read again here.
///
/// WHICH of the two refusals a value draws follows from how far the read got
/// ([`IdentifierRefusal`]): a value longer than the longest identifier this control plane reads
/// ([`ARN_READ_MAX_LENGTH`]) is one it could not read at all, as is one carrying no id behind
/// the resource type at all, and both state the family's own sentence; a value it READ whose
/// guardrail id is past the bound the model declares for a guardrail id keeps that bound's own
/// constraint envelope, stated at the `guardrailId` the id was read into
/// ([`GUARDRAIL_ID_MEMBER`]).
#[must_use]
pub fn unreadable_guardrail_identifier(guardrail_identifier: &str) -> Option<IdentifierRefusal> {
    if guardrail_identifier.len() > ARN_READ_MAX_LENGTH {
        return Some(IdentifierRefusal::Sentence(PROVIDED_ARN_INVALID));
    }
    let id = guardrail_id_of(guardrail_identifier);
    if id.is_empty() {
        return Some(IdentifierRefusal::Sentence(PROVIDED_ARN_INVALID));
    }
    (id.len() > GUARDRAIL_ID_MAX_LENGTH).then(|| IdentifierRefusal::ReadIdentifierPastItsBound {
        member: GUARDRAIL_ID_MEMBER,
        identifier: id.to_string(),
        max: GUARDRAIL_ID_MAX_LENGTH,
    })
}

/// `GuardrailIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="GuardrailIdentifier")`): the `guardrailIdentifier` of
/// every operation that addresses a guardrail, on a URI label and in a listing's filter alike.
/// Admits the guardrail's ARN and the bare id beside it.
pub const GUARDRAIL_IDENTIFIER_PATTERN: &str =
    "^(([a-z0-9]+)|(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:guardrail/[a-z0-9]+))$";

/// How a value submitted to the member form `declared_pattern` is refused when this service
/// reads that form's identifier AHEAD of the member's own modelled constraints and could not
/// use this value.
///
/// Keyed by the `@pattern` the model declares for the SHAPE reached at the member, the way
/// [`SELF_READ_IDENTIFIER_SHAPES`] is, so one entry reaches every operation, member path and
/// binding that reaches that shape rather than the one operation a recording cites.
///
/// ONE entry today: `GuardrailIdentifier`, whose read the corpus records ahead of the member's
/// own `@length` — an identifier PAST that length is refused with the guardrail family's
/// sentence rather than with the length clause, so the read cannot be deferred to the values
/// the member admits. A family whose corpus records the member's own clause there keeps it,
/// which is why the prompt router's read is taken where that operation resolves the router
/// ([`unreadable_prompt_router_identifier`]) rather than here.
#[must_use]
pub fn unreadable_addressed_identifier(
    declared_pattern: &str,
    value: &str,
) -> Option<IdentifierRefusal> {
    if declared_pattern != GUARDRAIL_IDENTIFIER_PATTERN {
        return None;
    }
    unreadable_guardrail_identifier(value)
}

/// What this service answers for a `promptRouterArn` whose resource id names no prompt router
/// of either kind.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock names the resource as a "smart
/// router" — the name the feature is published under — and carries no part of the request in
/// it, so the whole sentence is the requirement.
pub const PROMPT_ROUTER_IDENTIFIER_INVALID: &str =
    "The provided smart router identifier is invalid.";

/// The length of the id a prompt router OF THE ACCOUNT carries, as `TaggableResourcesArn`
/// spells it (`…:prompt-router/[a-z0-9]{12}$`,
/// `smithy_query(query="shape",shape="TaggableResourcesArn")`) — the id
/// [`super::ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::mint_prompt_router_id`]
/// mints.
pub const ACCOUNT_PROMPT_ROUTER_ID_LENGTH: usize = 12;

/// The longest a `promptRouterArn` may be, as `PromptRouterArn` declares it
/// (`@length(min: 1, max: 2048)`, `smithy_query(query="shape",shape="PromptRouterArn")`) —
/// the bound the member's own form answers for, ahead of the read below.
pub const PROMPT_ROUTER_ARN_MAX_LENGTH: usize = 2048;

/// The sentence a `promptRouterArn` naming no prompt router id is refused with, or `None` when
/// this service read the value as one.
///
/// A prompt router's id is one of exactly two forms, and this service can mint or publish
/// nothing else: the `[a-z0-9]{12}` of a router OF THE ACCOUNT
/// ([`ACCOUNT_PROMPT_ROUTER_ID_LENGTH`], the id `CreatePromptRouter` mints) and the
/// `<provider>.<family>:<n>` of a router Amazon Bedrock PUBLISHES itself, which is read off
/// the published catalogue ([`DEFAULT_PROMPT_ROUTERS`]) rather than guessed from its spelling.
/// An id of neither form — the `[a-zA-Z0-9-:.]+` the ARN's own pattern admits is far wider
/// than both — names no router this service could hold, whichever region or resource type the
/// ARN spells.
///
/// A value past the member's own modelled bound is left to that bound
/// ([`PROMPT_ROUTER_ARN_MAX_LENGTH`]): the corpus records this family answering the member's
/// length clause there, so the read judges the values the member's form ADMITS.
#[must_use]
pub fn unreadable_prompt_router_identifier(prompt_router_arn: &str) -> Option<&'static str> {
    if prompt_router_arn.len() > PROMPT_ROUTER_ARN_MAX_LENGTH {
        return None;
    }
    let id = prompt_router_id_of(prompt_router_arn);
    let of_the_account = id.len() == ACCOUNT_PROMPT_ROUTER_ID_LENGTH
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let published = DEFAULT_PROMPT_ROUTERS.iter().any(|router| router.id == id);
    (!(of_the_account || published)).then_some(PROMPT_ROUTER_IDENTIFIER_INVALID)
}

/// The partition family every ARN `@pattern` of this service spells, ahead of the optional
/// suffix a partition other than the commercial one carries (`arn:aws(-[^:]+)?:bedrock:…`,
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
pub const ARN_PARTITION_FAMILY: &str = "aws";

/// Whether `arn`'s ADDRESSING fields are the ones every ARN `@pattern` of this service spells
/// for a resource of `resource_type`: a partition of the AWS family
/// ([`ARN_PARTITION_FAMILY`], with or without the suffix the expression admits behind it), a
/// region-shaped region ([`region_shaped`]), a twelve-digit account and that resource type.
/// The vendor field is this service's own already, since the ARN was parsed as one of its
/// namespace.
///
/// These are the fields that PLACE a resource — the endpoint that serves it and the account
/// that holds it — and they are read apart from what the resource ID behind them spells: an
/// id's characters, its length and the version suffix a version is addressed by are the
/// member's own expression, which a value can break while still naming where the resource it
/// addresses would live. So an ARN whose addressing fields read places a resource somewhere,
/// and a value whose addressing fields do not is one this service could not read as an ARN of
/// that resource at all.
#[must_use]
pub fn arn_addressing_fields_read(
    arn: &::service_common::arn::Arn<'_>,
    resource_type: &str,
) -> bool {
    let partition_of_the_family = arn
        .partition
        .strip_prefix(ARN_PARTITION_FAMILY)
        .is_some_and(|suffix| {
            suffix.is_empty() || suffix.strip_prefix('-').is_some_and(|rest| !rest.is_empty())
        });
    arn.resource_type() == resource_type
        && partition_of_the_family
        && region_shaped(arn.region)
        && ::service_common::arn::is_account_id(arn.account)
}

/// Whether `value` is an ARN of this service's own namespace naming a resource of
/// `resource_type` in a REGION other than the one the request addresses, as [`request_region`]
/// reads that off the request's SigV4 credential scope.
///
/// Only an ARN whose ADDRESSING fields read ([`arn_addressing_fields_read`]): a value this
/// service could not read as an ARN placing a resource of that type names no region to
/// disagree with — an empty region field is how a partition-global resource is written, and a
/// field of another shape, an account field that is no account and a partition outside the
/// family the expression spells name no endpoint either. What the resource ID behind those
/// fields spells is NOT read here, so an ARN this endpoint will not serve is recognised as one
/// whatever the member's expression then makes of the id or the version suffix. The parse is
/// `service_common::arn`'s one parse, so no two services disagree about what an ARN is or
/// which one is theirs.
#[must_use]
pub fn arn_of_type_names_another_region(value: &str, resource_type: &str, region: &str) -> bool {
    ::service_common::arn::parse_of(value, ARN_NAMESPACE).is_some_and(|arn| {
        arn_addressing_fields_read(&arn, resource_type) && arn.region != region
    })
}

/// The longest an `AutomatedReasoningPolicyArn` may be, as the model bounds that member
/// (`@length(min: 1, max: 2048)`,
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
pub const AUTOMATED_REASONING_POLICY_ARN_MAX_LENGTH: usize = 2048;

/// The longest the RESOURCE field of an `AutomatedReasoningPolicyArn` may be behind the
/// policy's resource type, as the model spells what that field holds
/// (`automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?`,
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`): a twelve-character
/// policy id, and behind it the `:` and up to twelve digits a cut version is addressed by.
pub const AUTOMATED_REASONING_POLICY_RESOURCE_MAX_LENGTH: usize = 12 + 1 + 12;

/// Whether `policy_arn` reads as the ARN of one Automated Reasoning policy revision: a value
/// the member's own bound admits ([`AUTOMATED_REASONING_POLICY_ARN_MAX_LENGTH`]) carrying,
/// behind the policy's resource type, a resource field that is not empty and no wider than
/// the id and version that field holds
/// ([`AUTOMATED_REASONING_POLICY_RESOURCE_MAX_LENGTH`]).
///
/// The resource field is what the ARN places: a value naming the type with NO id behind it
/// names no policy at all, and one carrying more there than any policy id and version could
/// spell is no policy ARN either — there is no policy anywhere, in this region or another,
/// that such a value could name. What an id and a version of that width SPELL
/// is the member's own expression rather than part of the ARN's structure, so a value their
/// clause refuses still names a policy for this reading.
#[must_use]
pub fn policy_arn_reads_as_a_revision(policy_arn: &str) -> bool {
    policy_arn.len() <= AUTOMATED_REASONING_POLICY_ARN_MAX_LENGTH
        && policy_arn_resource_field(policy_arn)
            .is_some_and(|resource| (1..=AUTOMATED_REASONING_POLICY_RESOURCE_MAX_LENGTH).contains(&resource.len()))
}

/// The resource field an `AutomatedReasoningPolicyArn` carries behind the policy's resource
/// type, read where the ARN form puts it; `None` for a value that names another type or is no
/// resource ARN.
fn policy_arn_resource_field(policy_arn: &str) -> Option<&str> {
    ::service_common::arn::resource_id_of_type(policy_arn, AUTOMATED_REASONING_POLICY_RESOURCE_TYPE)
}

/// Whether `policy_arn` is an ARN of THIS service's own namespace naming one Automated
/// Reasoning policy revision: an ARN of the policy's resource type whose resource field names
/// one revision ([`policy_arn_reads_as_a_revision`]).
///
/// The two halves answer different questions: the first is whether the value is one of this
/// service's own policy ARNs at all — a value of another vendor's namespace or another resource
/// type is not — and the second is whether what it carries behind that type names one revision.
/// Read where a layer has to decide whether this service READ the value as a policy at all
/// ([`SelfReadIdentifier::reads_one_of_its_resources`]), rather than whether the policy it names
/// is served here.
#[must_use]
pub fn policy_arn_reads_as_a_policy_revision(policy_arn: &str) -> bool {
    ::service_common::arn::parse_of(policy_arn, ARN_NAMESPACE)
        .is_some_and(|arn| arn.resource_type() == AUTOMATED_REASONING_POLICY_RESOURCE_TYPE)
        && policy_arn_reads_as_a_revision(policy_arn)
}

/// Whether `policy_arn` is an ARN of this service's own namespace NAMING a revision of an
/// Automated Reasoning policy of a REGION other than the one the request addresses: its
/// addressing fields read ([`arn_of_type_names_another_region`] for the policy's own resource
/// type) and its resource field names one revision ([`policy_arn_reads_as_a_revision`]).
#[must_use]
pub fn policy_arn_names_another_region(policy_arn: &str, region: &str) -> bool {
    arn_of_type_names_another_region(
        policy_arn,
        AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
        region,
    ) && policy_arn_reads_as_a_revision(policy_arn)
}

/// The longest a value this control plane READS as an ARN is: a value longer than this is
/// reported as the ARN it could not read rather than placed by the endpoint its fields name.
///
/// RECORDED behaviour, not a modelled rule: the corpus (`simparity-wire-aws-v1`) records the
/// export of a policy version answering the region sentence for a `policyArn` of another region
/// exactly this long and the unreadable-identifier sentence for the same value one character
/// longer, while the member's own `@length` admits both
/// ([`AUTOMATED_REASONING_POLICY_ARN_MAX_LENGTH`]) — so the bound belongs to the ARN this
/// service reads and not to the member that carried it. It is a bound many an AWS service
/// declares on an ARN-valued member of its own.
pub const ARN_READ_MAX_LENGTH: usize = 1600;

/// Whether `value` is one this control plane reads AS AN ARN at all: a value spelled as an ARN
/// ([`service_common::arn::parse`], this crate's one parse) and no longer than the longest ARN
/// this service reads ([`ARN_READ_MAX_LENGTH`]).
///
/// What the ARN then NAMES is not read here: the namespace, the resource type and the resource
/// id behind the addressing fields are each a narrower reading
/// ([`SelfReadIdentifier::reads_as_the_arn`] is one of them). This is the widest of them —
/// whether there is an ARN this service could read in the value at all — which is what a member
/// whose whole declared form is a `@length` and the ARN it documents reads
/// ([`unreadable_arn_member`]).
#[must_use]
pub fn read_as_an_arn(value: &str) -> bool {
    value.len() <= ARN_READ_MAX_LENGTH && ::service_common::arn::parse(value).is_some()
}

/// The prefix every ARN is spelled with, as `service_common::arn` reads one.
pub const ARN_PREFIX: &str = "arn:";

/// Whether `value` is SPELLED as an ARN: it opens with the prefix every ARN carries
/// ([`ARN_PREFIX`]), however the fields behind it then read.
///
/// Wider than [`read_as_an_arn`] on purpose: a caller whose value opens that way submitted an
/// ARN, and a value this service could not parse as one — too few fields, a field no ARN
/// carries, more characters than it reads — is still an ARN it could not use rather than an
/// identifier of another spelling. It is the reading a family that words those two refusals
/// apart takes ([`SelfReadIdentifier::arn_sentence`]).
#[must_use]
pub fn spelled_as_an_arn(value: &str) -> bool {
    value.starts_with(ARN_PREFIX)
}

/// Whether the REGION FIELD `value` carries — the fourth field of the ARN form, read where
/// the form puts it ([`service_common::arn::parse`]) rather than off a value this service
/// read as one of its OWN resources' ARNs — names a region other than the one the request
/// addresses.
///
/// The region is the one field of an ARN that says which ENDPOINT serves what it names, and
/// it is readable whatever the rest of the value spells: a value whose service namespace,
/// resource type or resource id this service would not accept still PLACES what it names at
/// the endpoint its region field spells, and that endpoint is not this one. So this reading
/// covers values the narrower ones ([`arn_of_type_names_another_region`], which reads an ARN
/// of this service's own namespace naming a resource of a given type) decline.
///
/// Two things have to hold of the value for that field to place anything:
///
/// * it has to BE an ARN this service reads, which is one no longer than
///   [`ARN_READ_MAX_LENGTH`] — a value past that is reported as the ARN it could not read,
///   whatever its fields then name;
/// * the field has to BE a region: one spelled as every ARN `@pattern` of this service spells
///   it ([`region_shaped`]), which is the same form the reading of a well-formed ARN's
///   addressing fields holds it to ([`arn_addressing_fields_read`]), so the two layers that
///   place a resource by its region field cannot disagree about which fields name a region. A
///   field of another shape — one past a region's length, one carrying characters no region
///   does — names NO region, neither this endpoint's nor another; an EMPTY region field names
///   none either, being how a partition-global resource is written
///   ([`service_common::arn::Arn::region`] is "empty for a partition-global resource").
#[must_use]
pub fn arn_region_field_names_another_region(value: &str, region: &str) -> bool {
    value.len() <= ARN_READ_MAX_LENGTH
        && ::service_common::arn::parse(value)
            .is_some_and(|arn| region_shaped(arn.region) && arn.region != region)
}

/// Whether `policy_arn` is read as naming an Automated Reasoning policy placed at an
/// ENDPOINT this service does not serve: one whose REGION FIELD names another region
/// ([`arn_region_field_names_another_region`]), or a revision of a PARTITION this endpoint
/// does not mint its own ARNs in ([`arn_of_type_names_another_partition`]).
///
/// One answer, because a caller reads one thing from either: the ARN names a resource this
/// endpoint does not serve. The REGION half is read of the ARN's own field, so a value this
/// service could not read as a policy revision — one whose service namespace is not this
/// service's, whose resource id is wider than any policy id, or whose version suffix is not
/// one — is still placed by the region it names, as long as the value is an ARN this service
/// READS at all ([`ARN_READ_MAX_LENGTH`]); the PARTITION half is read of a value this service
/// DID read as a policy revision, because a partition is compared against the one this
/// endpoint mints ARNs in rather than against a field of the request.
#[must_use]
pub fn policy_arn_names_another_endpoint(policy_arn: &str, region: &str) -> bool {
    arn_region_field_names_another_region(policy_arn, region)
        || (policy_arn_reads_as_a_revision(policy_arn)
            && arn_of_type_names_another_partition(
                policy_arn,
                AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
            ))
}

/// The ARN resource types whose PARTITION this service reads itself, refusing an ARN of a
/// partition this endpoint does not serve before anything is resolved.///
/// A CATALOG, read off the corpus, for the reason
/// [`SELF_VALIDATED_RESOURCE_TYPES`] is one: nothing in the model marks the difference, and
/// the corpus records the answer per resource. `simparity-wire-aws-v1` records the export of a
/// policy version and the update of a policy both refusing a well-formed
/// `automated-reasoning-policy` ARN whose partition field is not this endpoint's — a value
/// inside the member's whole form, so no modelled constraint refuses it — with 400
/// `ValidationException` ahead of the lookup. A resource type NOT listed here keeps the answer
/// its own operations give such an ARN.
pub const PARTITION_READ_RESOURCE_TYPES: &[&str] = &[AUTOMATED_REASONING_POLICY_RESOURCE_TYPE];

/// The AWS partition this endpoint serves: the partition an ARN this emulator MINTS carries,
/// read off a minted ARN rather than from a spelling written out here, so nothing in this
/// crate can disagree with the ARNs it hands out about which partition that is.
///
/// `None` only if an ARN this emulator minted itself did not parse as one, which is no
/// partition to compare a caller's ARN against: a reading that cannot say which partition this
/// endpoint serves declines rather than reporting every ARN as another partition's.
#[must_use]
pub fn served_partition() -> Option<String> {
    let minted = ::engine::emulator_arn(ARN_NAMESPACE, "", "partition-probe");
    ::service_common::arn::parse(&minted).map(|arn| arn.partition.to_string())
}

/// Whether `value` is an ARN of this service's own namespace, naming a resource of
/// `resource_type`, whose PARTITION is not the one this endpoint serves
/// ([`served_partition`]).
///
/// The ONE reading of an ARN's partition this service does:
/// [`arn_names_another_partition`] applies it ahead of every handler to the resource types the
/// corpus records this service reading that way ([`PARTITION_READ_RESOURCE_TYPES`]), and an
/// operation whose own member documents the requirement — a
/// `TrustedAccessProgramIdentifier`, which states "An ARN must use this request's AWS
/// partition" — applies it to that member's resource type. The parse is
/// `service_common::arn`'s one parse, so no two services disagree about what an ARN is or
/// which one is theirs.
#[must_use]
pub fn arn_of_type_names_another_partition(value: &str, resource_type: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(value, ARN_NAMESPACE) else {
        return false;
    };
    arn.resource_type() == resource_type
        && served_partition().is_some_and(|served| served != arn.partition)
}

/// Whether `value` is an ARN of this service's own namespace, of a resource type whose
/// partition this service reads ([`PARTITION_READ_RESOURCE_TYPES`]), naming a partition other
/// than the one this endpoint mints its own ARNs in.
///
/// The partition is compared against the one an ARN this emulator mints carries rather than
/// against a spelling written out here, so the two can never disagree about which partition
/// this endpoint serves. The parse is `service_common::arn`'s one parse, so no two services
/// disagree about what an ARN is or which one is theirs.
#[must_use]
pub fn arn_names_another_partition(value: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(value, ARN_NAMESPACE) else {
        return false;
    };
    if !PARTITION_READ_RESOURCE_TYPES.contains(&arn.resource_type()) {
        return false;
    }
    served_partition().is_some_and(|served| served != arn.partition)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guardrail read: every spelling `GuardrailIdentifier` admits, over ids inside the
    /// bound `GuardrailId` declares and past it.
    ///
    /// The two refusals apart: a value this service could not read AS an identifier draws the
    /// family's own sentence, and one it READ whose guardrail id is past the bound the model
    /// declares keeps that bound's constraint envelope, stated at the `guardrailId` the id was
    /// read into.
    #[test]
    fn a_guardrail_identifier_is_read_as_a_guardrail_id_within_its_own_bound() {
        let arn_of = |id: &str| format!("arn:aws:bedrock:us-west-2:000000000000:guardrail/{id}");
        /// What a row expects: `None` for a value this service reads as a guardrail id.
        type Expected = Option<IdentifierRefusal>;
        let past_the_bound = |id: &str| {
            Some(IdentifierRefusal::ReadIdentifierPastItsBound {
                member: GUARDRAIL_ID_MEMBER,
                identifier: id.to_string(),
                max: GUARDRAIL_ID_MAX_LENGTH,
            })
        };
        // (case, value, the refusal it draws)
        let rows: Vec<(&str, String, Expected)> = vec![
            ("a minted bare id", "abcdef123456".to_string(), None),
            ("a minted id's ARN", arn_of("abcdef123456"), None),
            ("one character", "a".to_string(), None),
            (
                "a bare id at the bound GuardrailId declares",
                "a".repeat(GUARDRAIL_ID_MAX_LENGTH),
                None,
            ),
            (
                "an ARN whose id is at that bound",
                arn_of(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH)),
                None,
            ),
            (
                "a bare id one character past that bound",
                "a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1),
                past_the_bound(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1)),
            ),
            (
                "an ARN whose id is one character past it",
                arn_of(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1)),
                past_the_bound(&"a".repeat(GUARDRAIL_ID_MAX_LENGTH + 1)),
            ),
            (
                "a bare id at the extent this service reads an identifier to",
                "h".repeat(ARN_READ_MAX_LENGTH),
                past_the_bound(&"h".repeat(ARN_READ_MAX_LENGTH)),
            ),
            (
                "a bare id one character past that extent",
                "h".repeat(ARN_READ_MAX_LENGTH + 1),
                Some(IdentifierRefusal::Sentence(PROVIDED_ARN_INVALID)),
            ),
            (
                "a bare id at the member's own length bound",
                "h3".repeat(1024),
                Some(IdentifierRefusal::Sentence(PROVIDED_ARN_INVALID)),
            ),
            (
                "no identifier at all",
                String::new(),
                Some(IdentifierRefusal::Sentence(PROVIDED_ARN_INVALID)),
            ),
            (
                "an ARN naming the type with no id behind it",
                arn_of(""),
                Some(IdentifierRefusal::Sentence(PROVIDED_ARN_INVALID)),
            ),
        ];
        for (case, value, expected) in rows {
            let refusal = unreadable_guardrail_identifier(&value);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// The prompt router read: the two id forms a router carries, and the wider set the ARN's
    /// own pattern admits.
    #[test]
    fn a_prompt_router_arn_is_read_as_an_id_of_one_of_the_two_router_kinds() {
        let account = |id: &str| {
            format!("arn:aws:bedrock:us-west-2:000000000000:prompt-router/{id}")
        };
        let published = |id: &str| {
            format!("arn:aws:bedrock:us-west-2:000000000000:default-prompt-router/{id}")
        };
        // Every published router's id is read, including one no test names explicitly.
        let first_published = DEFAULT_PROMPT_ROUTERS
            .first()
            .expect("the published catalogue carries a router")
            .id;
        // (case, value, whether this service reads it as a router id)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a minted account router id", account("abcdef123456"), true),
            (
                "a minted id under the published resource type",
                published("abcdef123456"),
                true,
            ),
            ("a published router id", published(first_published), true),
            (
                "a published router id under the account resource type",
                account(first_published),
                true,
            ),
            (
                "an account id one character short",
                account("abcdef12345"),
                false,
            ),
            (
                "an account id one character long",
                account("abcdef1234567"),
                false,
            ),
            (
                "an id of the wrong case",
                account("ABCDEF123456"),
                false,
            ),
            (
                "a published id with a version the catalogue does not carry",
                published(&format!("{first_published}00")),
                false,
            ),
            (
                "an id filling the member's whole length bound",
                format!(
                    "arn:aws:bedrock:none:000000000000:prompt-router/{}",
                    "0".repeat(
                        PROMPT_ROUTER_ARN_MAX_LENGTH
                            - "arn:aws:bedrock:none:000000000000:prompt-router/".len()
                    )
                ),
                false,
            ),
        ];
        for (case, value, read) in rows {
            let refusal = unreadable_prompt_router_identifier(&value);
            assert_eq!(
                refusal.is_none(),
                read,
                "case {case:?}: expected read {read}, got {refusal:?}"
            );
            if !read {
                assert_eq!(
                    refusal,
                    Some(PROMPT_ROUTER_IDENTIFIER_INVALID),
                    "case {case:?}: expected this service's own sentence, got {refusal:?}"
                );
            }
        }
        // Past the member's own bound the member's length clause answers, so the read
        // declines rather than stating the identifier sentence.
        let past_the_bound = account(&"0".repeat(PROMPT_ROUTER_ARN_MAX_LENGTH));
        assert_eq!(
            unreadable_prompt_router_identifier(&past_the_bound),
            None,
            "case \"past the member's length bound\": the member's own bound answers it"
        );
    }

    /// The partition read: the partition this endpoint serves, every other partition, and the
    /// resource types the read does not cover.
    #[test]
    fn an_arn_of_another_partition_is_read_off_its_partition_field() {
        let policy = |partition: &str| {
            format!("arn:{partition}:bedrock:us-west-2:000000000000:automated-reasoning-policy/abcdef123456")
        };
        let served = ::service_common::arn::parse(&::engine::emulator_arn(
            ARN_NAMESPACE,
            "",
            "partition-probe",
        ))
        .expect("an ARN this emulator mints parses")
        .partition
        .to_string();
        // (case, value, whether the value names another partition)
        let rows: Vec<(&str, String, bool)> = vec![
            ("the partition this endpoint serves", policy(&served), false),
            (
                "the same partition with a version suffix",
                format!("{}:3", policy(&served)),
                false,
            ),
            ("another published partition", policy("aws-cn"), true),
            ("a partition no vendor publishes", policy("aws-zzz"), true),
            (
                "a partition padded past every published one",
                policy(&format!("aws-{}", "p".repeat(64))),
                true,
            ),
            (
                "a guardrail ARN of another partition, a type this read does not cover",
                "arn:aws-cn:bedrock:us-west-2:000000000000:guardrail/abcdef123456".to_string(),
                false,
            ),
            (
                "another vendor's ARN",
                "arn:aws-cn:iam::000000000000:role/automated-reasoning-policy".to_string(),
                false,
            ),
            ("no ARN at all", "abcdef123456".to_string(), false),
        ];
        for (case, value, another) in rows {
            assert_eq!(
                arn_names_another_partition(&value),
                another,
                "case {case:?}: expected another partition {another}, got {}",
                arn_names_another_partition(&value)
            );
        }
    }
}
