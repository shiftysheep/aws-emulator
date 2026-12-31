// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-pipes-pipes service.
//!
//! An EventBridge Pipes pipe is a record here: the control plane (the record, its ARN,
//! its lifecycle states and its timestamps) is real and persisted in this module, and
//! what a RUNNING pipe DOES with no client action — poll the source, hand the batch to
//! the enrichment, deliver each event to the target — is [`data_plane`].
//!
//! Two modules serve the stages that data plane runs: [`execution_role`], the decision of
//! whether the pipe's own `RoleArn` lets a stage make the call it is about to make — and,
//! before any stage runs, whether this service can assume that role at all, which is what
//! the lifecycle calls that store a role settle the pipe's terminal failure state from —
//! and [`metrics`], the CloudWatch series the running pipe publishes about its executions —
//! the only signal that distinguishes a pipe whose stage was refused from a pipe that
//! never ran.
//!
//! [`request_authorization`] is the other identity decision, and not to be confused with
//! the first: whether the principal that SIGNED a control-plane call may perform it on the
//! pipe it addresses, which every operation asks before it reads or writes a record.
//!
//! [`bring_up`] is the lifecycle's own reading of those: what a pipe could not poll its
//! source without, which is where a creation, a start or a reconfiguration that cannot be
//! completed settles.
//!
//! [`configuration_rules`] holds the rules a pipe's OWN configuration has to satisfy — a
//! member whose legal values depend on another member of the same object, and a member the
//! service accepts a narrower set of values for than its shape declares — asked by both
//! writes that can configure a pipe.
//!
//! [`kms_key`] is the one resource a pipe names that is resolved BEFORE the write rather
//! than settled after it: the customer managed key its data is to be encrypted under, which
//! KMS owns and which a write naming a key KMS holds none for is refused on.
//!
//! [`role_session`] is the other half of acting as the role: the CREDENTIAL the stages call
//! with, a session of the pipe's `RoleArn`, so the service serving one of those calls resolves
//! that session as its caller rather than this emulator's own identity.

pub mod bring_up;
pub mod configuration_rules;
pub mod data_plane;
pub mod listing_page;
pub mod execution_role;
pub mod kms_key;
pub mod metrics;
pub mod request_authorization;
pub mod role_session;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime};

use crate::ops::types::{
    ConflictException, FilterCriteria, NotFoundException, Pipe, PipeEnrichmentParameters,
    PipeLogConfiguration, PipeSourceParameters, PipeTargetParameters, ValidationException,
    ValidationExceptionField,
};

/// The `PipeState` members this slice reports. Source: the `PipeState` enum of
/// `smithy-model/com-amazonaws-pipes-pipes.json` (see `PIPE_STATE_VALUES`).
pub mod pipe_state {
    pub const CREATING: &str = "CREATING";
    pub const RUNNING: &str = "RUNNING";
    pub const STARTING: &str = "STARTING";
    pub const STOPPED: &str = "STOPPED";
    pub const STOPPING: &str = "STOPPING";
    pub const DELETING: &str = "DELETING";
    pub const UPDATING: &str = "UPDATING";
    /// Where a pipe rests when the creation `CREATING` began could not be completed.
    pub const CREATE_FAILED: &str = "CREATE_FAILED";
    /// Where a pipe rests when the start `STARTING` began could not be completed.
    pub const START_FAILED: &str = "START_FAILED";
    /// Where a pipe rests when the reconfiguration `UPDATING` began could not be
    /// completed.
    pub const UPDATE_FAILED: &str = "UPDATE_FAILED";
}

/// The `PipeState` values that mean "a move this pipe is already making has not landed
/// yet" — every state above that is not one a pipe rests in (`RUNNING`, `STOPPED`).
///
/// A pipe in one of these is mid-transition, so a call that would start ANOTHER
/// transition on it is refused rather than interleaved with the one in flight.
pub const TRANSIENT_PIPE_STATES: &[&str] = &[
    pipe_state::CREATING,
    pipe_state::STARTING,
    pipe_state::STOPPING,
    pipe_state::DELETING,
    pipe_state::UPDATING,
];

/// The `PipeState` values that mean "the move this pipe was making could not be completed"
/// — the terminal states a failed move settles in, each named by the move that failed.
///
/// A pipe in one of these is not running and is not on its way to running, so nothing polls
/// its source, and what it reports about itself is the sentence saying what stopped it.
pub const FAILED_PIPE_STATES: &[&str] = &[
    pipe_state::CREATE_FAILED,
    pipe_state::START_FAILED,
    pipe_state::UPDATE_FAILED,
];

/// The states a caller may ask a pipe to be in (`RequestedPipeState`), plus the
/// `DELETED` that only a response reports (`RequestedPipeStateDescribeResponse`).
/// Source: those two enums in `smithy-model/com-amazonaws-pipes-pipes.json`.
///
/// `DELETED` is the one no write installs: a delete answers with the run state the pipe is
/// wound down to (see `ops/delete_pipe.rs`), and the token stays here because it is the
/// modelled value of the member either way.
pub mod requested_state {
    pub const RUNNING: &str = "RUNNING";
    pub const STOPPED: &str = "STOPPED";
    pub const DELETED: &str = "DELETED";
}

/// The `resourceType` every error of this service that carries one names: the pipe
/// resource, the only resource type this service models.
///
/// It is FIXED text — the name of the resource type, not a value out of the request — and
/// is spelled the way the API names the resource itself, with a leading capital, so the
/// token is the same whichever error (`ConflictException`, `ServiceQuotaExceededException`)
/// reports it and whichever operation raised it.
pub const PIPE_RESOURCE_TYPE: &str = "Pipe";

/// The scheme of the one non-ARN `Source` this service accepts: a self-managed Apache
/// Kafka cluster. Source: the `^smk://…|arn:…$` alternation of `ArnOrUrl`'s pattern in
/// `smithy-model/com-amazonaws-pipes-pipes.json`.
pub const SELF_MANAGED_KAFKA_SCHEME: &str = "smk://";

/// The source type [`PipeRecord::source_type`] reports for a `Source` carrying
/// [`SELF_MANAGED_KAFKA_SCHEME`], which has no ARN service namespace to be named by.
pub const SELF_MANAGED_KAFKA: &str = "selfmanagedkafka";

/// The most pipe records this store holds, so a caller cannot grow the emulator's heap
/// without limit by creating distinct names.
///
/// This is the EMULATOR's bound, not an AWS number (AWS's own soft quota is larger): each
/// record is already size-bounded by the modelled `@length` constraints, so capping the
/// count bounds the store. `CreatePipe` refuses past it with the quota error its model
/// declares for exactly this case, `ServiceQuotaExceededException` (402).
pub const MAX_PIPES: usize = 100;

/// The most tags one pipe carries.
///
/// Source: the `TagResource` documentation in `smithy-model/com-amazonaws-pipes-pipes.json`
/// — "You can associate as many as 50 tags with a pipe." — the same bound as `TagMap`'s
/// `@length(max: 50)`. A single request past the bound is already refused by the boundary
/// validator; `TagResource` re-checks the bound against the tags ALREADY on the pipe, which
/// no per-request constraint can express.
pub const MAX_TAGS_PER_PIPE: usize = 50;

/// The length a tag key must be within: `@length(min: 1, max: 128)` on `TagKey`. Source:
/// the `TagMap` key member of `smithy-model/com-amazonaws-pipes-pipes.json`.
///
/// A constraint on a MAP KEY is not one the boundary validator checks (it walks the
/// collection's own `@length` and its values), so the writes that install tags enforce it
/// themselves — and refuse a key outside it with the `ValidationException` their models
/// declare, exactly as the boundary would have.
pub const TAG_KEY_LENGTH: std::ops::RangeInclusive<usize> = 1..=128;

/// The length a tag value must be within: `@length(min: 0, max: 256)` on `TagValue`.
/// Source: the `TagMap` value member of the same model. The empty string is therefore a
/// value a tag can hold, not a way of removing one.
pub const TAG_VALUE_LENGTH: std::ops::RangeInclusive<usize> = 0..=256;

/// The tag-key prefix AWS reserves for its own tags: "You cannot edit or delete tag keys
/// or values with this prefix. Tags with this prefix do not count against your tags per
/// resource limit." (AWS General Reference, "Tag naming limits and requirements"), so a
/// caller-supplied key carrying it is refused rather than stored. Matched
/// case-insensitively, the way the reservation is stated.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a key using [`RESERVED_TAG_KEY_PREFIX`] is refused with: FIXED, documented
/// text whose parenthetical states the rule itself, so it interpolates nothing — neither
/// the key that used the prefix nor the resource it was meant for reaches the caller.
pub const RESERVED_TAG_KEY_PREFIX_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The special characters a tag may carry besides letters, numbers and spaces. Source:
/// the documented tag rule [`TAG_CHARACTER_SET_MESSAGE`] states verbatim.
const TAG_SPECIAL_CHARACTERS: &[char] = &['_', '.', ':', '/', '=', '+', '-', '@'];

/// The sentence a tag carrying a character outside the documented set is refused with.
/// It is a FIXED, documented rule rather than a message built from the request, so it
/// names neither the key nor the value that broke it.
pub const TAG_CHARACTER_SET_MESSAGE: &str =
    "Tags can only contain letters, numbers, spaces, and the following special \
     characters: _ . : / = + - @";

/// Whether `text` is within the documented tag character set: letters, numbers, spaces
/// and [`TAG_SPECIAL_CHARACTERS`]. "Letters" and "numbers" are NOT ASCII-only — a tag
/// written in another script is letters and round-trips — so both are judged by unicode
/// category rather than by byte range.
fn within_tag_character_set(text: &str) -> bool {
    text.chars().all(|character| {
        character.is_alphanumeric()
            || character == ' '
            || TAG_SPECIAL_CHARACTERS.contains(&character)
    })
}

/// The most characters of a tag KEY a refusal echoes back.
///
/// A key reaches a handler UNBOUNDED — the boundary validator walks a map's entry count
/// and its values but not its keys — so a message that interpolated one whole would let a
/// request be amplified into an arbitrarily long response. The same bound the framework's
/// own validation messages elide an echoed value at. A tag VALUE needs no such bound:
/// `TagValue`'s own `@length` is one the validator does walk.
const MAX_ECHOED_KEY: usize = 256;

/// `key` as a refusal echoes it: itself, or its first [`MAX_ECHOED_KEY`] characters with
/// an ellipsis. Cut on a CHARACTER boundary, so a multi-byte key stays valid text.
fn echoed_key(key: &str) -> String {
    if key.chars().count() <= MAX_ECHOED_KEY {
        return key.to_string();
    }
    let kept: String = key.chars().take(MAX_ECHOED_KEY).collect();
    format!("{kept}...")
}

/// Why a tag the request carries is not one this service accepts.
///
/// Every one of these is a rule of the resource-tagging layer that fronts the pipes API,
/// which refuses a tag breaking one with `BadRequestException` (400) rather than with the
/// modelled `ValidationException` the service states its own refusals as — see
/// [`tag_refusal`] for the sentence each is worded with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagViolation {
    /// The key is outside `TagKey`'s `@length` bound ([`TAG_KEY_LENGTH`]).
    KeyLength,
    /// The value is outside `TagValue`'s `@length` bound ([`TAG_VALUE_LENGTH`]).
    ValueLength,
    /// The key uses the prefix AWS reserves for its own tags
    /// ([`RESERVED_TAG_KEY_PREFIX`]).
    ReservedKeyPrefix,
    /// The key or the value carries a character outside the documented tag set
    /// ([`TAG_CHARACTER_SET_MESSAGE`]).
    CharacterSet,
}

/// Which rule a tag breaks, or `None` when it breaks none.
///
/// `@length` counts CHARACTERS, not bytes (the framework's own constraint checker counts
/// `chars()`), so a unicode key or value is measured the same way AWS measures it.
///
/// The key is judged as a CALLER's: every public write that takes tags is a caller's
/// request. The one write that is not is the in-process create another emulated service
/// makes for a resource it provisions ([`tag_violation_from`]).
pub fn tag_violation(key: &str, value: &str) -> Option<TagViolation> {
    tag_violation_from(key, value, TagKeyOrigin::Caller)
}

/// Who is naming the tag keys one request carries, which is what decides whether a key in
/// the reserved `aws:` namespace may be written ([`tag_violation_from`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made. A key in the reserved namespace is AWS's own, so such a
    /// request may not write one.
    Caller,
    /// A request another emulated service made in-process on behalf of a resource it
    /// provisions — the path the tags AWS sets from inside itself arrive on, which no
    /// client's request can be. A key in the reserved namespace travels on it.
    Service,
}

/// Where the tag keys this request names came from.
///
/// A tag in the reserved namespace is AWS's to set: the refusal
/// ([`RESERVED_TAG_KEY_PREFIX_MESSAGE`]) is the answer to an API CALLER, while the services
/// that own such a tag set it from inside AWS, through no public API — the
/// `aws:cloudformation:*` tags a stack's resources carry are exactly that. In this emulator
/// one service reaches another ONLY through the in-process callback
/// ([`::smithy_server_runtime::OperationContext::callback`]), so that callback is the inside
/// path, and the signal is the [`::smithy_server_runtime::CallbackRecursionDepth`] request
/// EXTENSION the framework's callback transport stamps on every in-process call. An
/// extension never travels over the wire: nothing a client can send — on any socket, signed
/// with any credential — sets it, so a client's reserved key is refused exactly as before.
pub fn tag_key_origin(ctx: &::smithy_server_runtime::OperationContext<'_>) -> TagKeyOrigin {
    match ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
    {
        Some(_) => TagKeyOrigin::Service,
        None => TagKeyOrigin::Caller,
    }
}

/// [`tag_violation`] for a write whose tag keys may be AWS's own: the reserved-namespace
/// rule is the one rule that depends on WHO named the key ([`TagKeyOrigin`]), and every
/// other rule is the tag's own and holds whoever wrote it.
pub fn tag_violation_from(
    key: &str,
    value: &str,
    origin: TagKeyOrigin,
) -> Option<TagViolation> {
    if !TAG_KEY_LENGTH.contains(&key.chars().count()) {
        return Some(TagViolation::KeyLength);
    }
    if origin == TagKeyOrigin::Caller
        && key
            .get(..RESERVED_TAG_KEY_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
    {
        return Some(TagViolation::ReservedKeyPrefix);
    }
    if !TAG_VALUE_LENGTH.contains(&value.chars().count()) {
        return Some(TagViolation::ValueLength);
    }
    if !within_tag_character_set(key) || !within_tag_character_set(value) {
        return Some(TagViolation::CharacterSet);
    }
    None
}

/// The member a request-validation report names a refused tag at, which follows what the
/// write DOES with the tag rather than which operation carried it.
///
/// The resource-tagging layer that validates a tag names the tags a write INSTALLS
/// `addedTags` — whether the write MERGES them into a pipe that exists or CREATES one
/// carrying them — and the keys a write names for REMOVAL [`REMOVED_TAG_KEYS_MEMBER`]:
/// neither is a member this model declares, because the layer is not the service. Both
/// reports state BOTH published bounds of the `@length` the tag broke.
///
/// Source: the recorded refusals of an over-long tag key, on the write that merges tags and
/// on the write that creates a pipe carrying them — both name the merged-tags member.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The member a tag KEY an `UntagResource` request names for removal is reported at, from
/// the same source. See [`ADDED_TAGS_MEMBER`].
pub const REMOVED_TAG_KEYS_MEMBER: &str = "removedTagKeys";

/// Both published bounds of a `@length`-constrained member, in the order and the wording
/// request validation states them in — the maximum first, each as one `Member must …`
/// clause. The bounds come from the model (the constants above), never from a request.
fn length_requirements(bound: &std::ops::RangeInclusive<usize>) -> String {
    format!(
        "Member must have length less than or equal to {}, \
         Member must have length greater than or equal to {}",
        bound.end(),
        bound.start(),
    )
}

/// One refused request as request validation states it — how many clauses, then the clause
/// (the writes below refuse one tag at a time, so one clause is stated).
///
/// The report IS the value of the refusal's `message` member: prose, the sentence alone, with
/// no framing of its own. Recorded behaviour, and the same for every refusal of this service
/// whichever write carried the tag. A report wrapped in a document of its own would reach a
/// client as a JSON object where the sentence belongs, so `Error.Message` would read as
/// framing rather than as the diagnosis.
fn one_validation_error(clause: String) -> String {
    format!("1 validation error detected: {clause}")
}

/// The tags a request carried, as a validation message echoes the member's value: every
/// entry in key order, `{k1=v1, k2=v2}`. What such a message echoes is the value of the
/// MEMBER, not only the entry that broke the rule.
///
/// Each KEY is elided to what a refusal may echo (a key arrives unbounded); each value is
/// interpolated as given, being already within `TagValue`'s own bound — or, when it is
/// what broke that bound, already rendered by the validator that refused it.
pub fn echoed_tags<'a>(tags: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let entries: Vec<String> = tags
        .into_iter()
        .map(|(key, value)| format!("{}={value}", echoed_key(key)))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// The message a write that installs tags refuses `violation` with, reported at `member` —
/// the member the report that write's refusals are stated in names the tags at (the
/// operations do not share one, so the caller passes its own). `tags_shown` is the member's
/// value as [`echoed_tags`] renders it.
///
/// A violated published BOUND is stated as request validation states one — the member,
/// its value, and the bounds that value had to satisfy, all from this request and the
/// model — worded as the one sentence that report is ([`one_validation_error`]), which is the
/// whole of the refusal's `message`. The
/// character-set and reserved-prefix rules are not
/// modelled constraints and no validation sentence states them: each is the documented
/// rule itself, stated bare, with no report to pass on.
pub fn tag_refusal(member: &str, violation: TagViolation, tags_shown: &str) -> String {
    match violation {
        TagViolation::KeyLength => one_validation_error(format!(
            "Value '{tags_shown}' at '{member}' failed to satisfy constraint: \
             Map keys must satisfy constraint: [{}]",
            length_requirements(&TAG_KEY_LENGTH),
        )),
        TagViolation::ValueLength => one_validation_error(format!(
            "Value '{tags_shown}' at '{member}' failed to satisfy constraint: \
             Map value must satisfy constraint: [{}]",
            length_requirements(&TAG_VALUE_LENGTH),
        )),
        TagViolation::ReservedKeyPrefix => RESERVED_TAG_KEY_PREFIX_MESSAGE.to_string(),
        TagViolation::CharacterSet => TAG_CHARACTER_SET_MESSAGE.to_string(),
    }
}

/// The message the tagging layer refuses a tag KEY named for REMOVAL with when it is
/// outside `TagKey`'s bound: the same report as [`tag_refusal`], stated the same way, with
/// the key list as the value request validation echoes for a list member.
///
/// `key` is interpolated as given: a key named for removal travels as a list ELEMENT,
/// which the boundary validator does walk, so it reaches this wording already bounded by
/// that validator's own rendering.
pub fn tag_key_refusal(member: &str, key: &str) -> String {
    one_validation_error(format!(
        "Value '[{key}]' at '{member}' failed to satisfy constraint: \
         Member must satisfy constraint: [{}]",
        length_requirements(&TAG_KEY_LENGTH),
    ))
}

/// One entry of a [`validation_error`]'s list: the request field that was refused and why.
pub fn validation_field(
    name: impl Into<String>,
    message: impl Into<String>,
) -> ValidationExceptionField {
    ValidationExceptionField {
        name: name.into(),
        message: message.into(),
    }
}

/// The reason clause [`invalid_parameter`] states for a continuation token this service DID
/// issue, replayed on a listing narrowed by other arguments than the one that issued it.
///
/// Recorded behaviour: a token is bound to the walk it was minted for
/// ([`listing_page::ListingArguments`]), and one replayed under other arguments is refused
/// with this fixed phrase for the class — which is not the phrase for a value the service
/// could not read at all, because the two say different things about what the caller must do.
pub const INVALID_TOKEN_REASON: &str = "Token invalid";

/// The reason clause [`invalid_parameter`] states for a parameter value this service cannot
/// interpret AT ALL — one it can neither read nor act on, as against a value it read and
/// found outside a modelled constraint, which the boundary validator reports against that
/// constraint.
///
/// Recorded behaviour for the one such parameter this service has, the opaque continuation
/// token: the reason is this fixed phrase for the error class rather than anything derived
/// from the value, which the service by definition could not read.
pub const MALFORMED_REQUEST_REASON: &str = "Malformed request";

/// The `ValidationException` a single uninterpretable request PARAMETER is refused with:
/// ONE sentence naming the parameter and the reason it was refused for, with the per-field
/// detail in the modelled `fieldList` where a client reads per-field detail.
///
/// Fixed text (`Parameter `, ` is not valid. Reason: ` and the closing stop) around two
/// variable parts: `member`, the name of the rejected parameter as the request spells it,
/// and `reason`, the fixed phrase for the class of refusal.
pub fn invalid_parameter(
    member: &str,
    reason: &str,
    detail: impl Into<String>,
) -> ValidationException {
    ValidationException {
        message: Some(format!("Parameter {member} is not valid. Reason: {reason}.")),
        field_list: Some(vec![validation_field(member, detail)]),
    }
}

/// The `ValidationException` this service refuses a request with: the fields that failed
/// validation reported BOTH as the modelled `fieldList` and, in the exception's `message`,
/// as the JSON document this service words a refusal as — a `ValidationErrorFields` array
/// whose entries carry each field's `Name` and `Message`. Both are built from the one list,
/// so a client that parses the document and one that reads `fieldList` are told the same
/// thing.
pub fn validation_error(fields: Vec<ValidationExceptionField>) -> ValidationException {
    // Written out rather than serialized from a map so the two keys keep the order this
    // service reports them in; the values go through `serde_json` so any character they
    // carry is escaped as JSON requires.
    let entries = fields
        .iter()
        .map(|field| {
            format!(
                r#"{{"Name":{},"Message":{}}}"#,
                ::serde_json::Value::String(field.name.clone()),
                ::serde_json::Value::String(field.message.clone()),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    ValidationException {
        message: Some(format!(r#"{{"ValidationErrorFields":[{entries}]}}"#)),
        field_list: Some(fields),
    }
}

/// The `ConflictException` a lifecycle call is refused with when a move the pipe is
/// already making has not landed yet.
///
/// ONE sentence, built from the request — the pipe the caller named interpolated into
/// fixed text — and the same sentence for every such refusal: which operation was called,
/// and which of its own states the pipe is passing through, are not the caller's business
/// and do not change what the caller must do (wait for the move to land and ask again).
/// So `StartPipe`, `StopPipe` and `UpdatePipe` all read alike here.
pub fn pipe_conflict(pipe: &str) -> ConflictException {
    ConflictException {
        message: format!("Pipe {pipe} is updating concurrently."),
        resource_id: pipe.to_string(),
        resource_type: PIPE_RESOURCE_TYPE.to_string(),
    }
}

/// The `NotFoundException` the NAME-addressed operations of this service answer with for
/// a pipe this account does not hold.
///
/// The message is built from the request — the pipe the caller named interpolated into ONE
/// fixed sentence — so an absent pipe reads the same whichever of those operations was
/// asked for it. The ARN-addressed tagging operations answer [`resource_not_found`]
/// instead.
pub fn pipe_not_found(pipe: &str) -> NotFoundException {
    NotFoundException {
        message: Some(format!("Pipe {pipe} does not exist.")),
    }
}

/// The sentence the ARN-addressed tagging operations report an unresolvable
/// `resourceArn` with.
pub const RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// The `NotFoundException` the ARN-addressed tagging operations
/// (`TagResource`/`UntagResource`/`ListTagsForResource`) answer with for a `resourceArn`
/// no stored pipe carries.
///
/// A CONSTANT, resource-agnostic sentence: those operations are served by the generic
/// resource-tagging layer in front of this service, which resolved no pipe and so has no
/// name to interpolate — and echoes no part of the ARN it was given back to the caller.
pub fn resource_not_found() -> NotFoundException {
    NotFoundException {
        message: Some(RESOURCE_NOT_FOUND_MESSAGE.to_string()),
    }
}

/// The value to STORE for a member whose EMPTY value is how a caller says "none".
///
/// A pipe holds such a member or holds none, so a request that carries it empty CLEARS it:
/// the empty value is stored exactly as an omitted member is, and a later read reports the
/// member for neither. The ONE statement of that rule in this service, so every member it
/// governs is written alike.
fn cleared_when_empty(requested: Option<String>) -> Option<String> {
    requested.filter(|text| !text.is_empty())
}

/// The `Description` to STORE for the one a request carried.
///
/// `PipeDescription` is `@length(min: 0)`, so the empty string is a value a request may
/// carry — but a pipe holds a description or holds none, and the empty string is how a
/// caller says "none": recorded behaviour is that `Description=""` is stored exactly as an
/// omitted `Description` is, so a later read reports the member for neither. The same
/// normalization the other "empty string clears it" members of this service get
/// (`Enrichment`, `KmsKeyIdentifier`, `InputTemplate`), which is why it is stated once in
/// [`cleared_when_empty`] rather than in each write.
pub fn stored_description(requested: Option<String>) -> Option<String> {
    cleared_when_empty(requested)
}

/// The `FilterCriteria` to STORE for the one a configuration carried: `None` for criteria
/// that carry NO event pattern.
///
/// "To remove a filter, specify a `FilterCriteria` object with an empty array of `Filter`
/// objects" (`UpdatePipeSourceParameters$FilterCriteria`) — so criteria whose `Filters` is
/// empty or absent are the empty value of this member and clear it, exactly as the empty
/// string clears the members [`cleared_when_empty`] governs: the pipe is left filtering
/// nothing and a read reports no `FilterCriteria` at all.
pub fn stored_filter_criteria(requested: Option<FilterCriteria>) -> Option<FilterCriteria> {
    requested.filter(|criteria| {
        criteria
            .filters
            .as_ref()
            .is_some_and(|filters| !filters.is_empty())
    })
}

/// The `SourceParameters` to STORE for the ones a write carried: the same configuration,
/// with the members a caller CLEARED by sending them empty stored as absent
/// ([`stored_filter_criteria`]).
pub fn stored_source_parameters(mut parameters: PipeSourceParameters) -> PipeSourceParameters {
    parameters.filter_criteria = stored_filter_criteria(parameters.filter_criteria);
    parameters
}

/// The `EnrichmentParameters` to STORE for the ones a write carried: the same configuration,
/// with an `InputTemplate` the caller CLEARED by sending it empty stored as absent
/// ([`cleared_when_empty`]) — the pipe then hands the enrichment the source record itself.
pub fn stored_enrichment_parameters(
    mut parameters: PipeEnrichmentParameters,
) -> PipeEnrichmentParameters {
    parameters.input_template = cleared_when_empty(parameters.input_template);
    parameters
}

/// The `TargetParameters` to STORE for the ones a write carried: the `EnrichmentParameters`
/// rule of [`stored_enrichment_parameters`] on the target's own template.
pub fn stored_target_parameters(mut parameters: PipeTargetParameters) -> PipeTargetParameters {
    parameters.input_template = cleared_when_empty(parameters.input_template);
    parameters
}

/// The format EventBridge writes an Amazon S3 log destination's records in when the
/// configuration names none.
///
/// "EventBridge currently only supports `json` formatting"
/// (`S3LogDestinationParameters$OutputFormat`), so a destination stored without an explicit
/// format is written in that one, and a read reports the format IN FORCE rather than
/// nothing — the same reading of a service-supplied value as [`DEFAULT_BATCH_SIZE`].
pub const DEFAULT_S3_OUTPUT_FORMAT: &str = "json";

/// This service's own ARN namespace: `arn:<partition>:pipes:…`.
pub const PIPES_SERVICE: &str = "pipes";

/// The sentence the tagging layer refuses a `resourceArn` belonging to ANOTHER service
/// with, or `None` when the ARN names this service's own vendor.
///
/// The generic resource-tagging layer resolves the ARN's vendor before it looks for a
/// resource: an ARN of another service — and text that is not a resource ARN at all — can
/// never name a pipe, however this account's pipes change, so it is a BAD REQUEST rather
/// than a missing resource. An ARN of THIS vendor that resolves to no pipe (a resource that
/// is not a pipe, a pipe this account does not hold) is the 404 those operations model.
///
/// Which ARNs are of this vendor is `service_common::arn`'s reading, the one parse of an
/// ARN's fields in this tree, and the sentence is that layer's own
/// (`service_common::validation_message::expected_vendor`), which names the vendor it
/// expected and echoes no part of the ARN it was handed — as [`RESOURCE_NOT_FOUND_MESSAGE`]
/// echoes none either.
pub fn foreign_resource_arn(arn: &str) -> Option<String> {
    (!::service_common::arn::is_resource_arn_of(arn, PIPES_SERVICE))
        .then(|| ::service_common::validation_message::expected_vendor(PIPES_SERVICE))
}

/// The largest batch a pipe may read for a target, by the target's ARN service namespace.
///
/// A pipe's batch size is bounded by what the TARGET takes in ONE delivery, not by the
/// source: each entry is the maximum number of entries that target service's own batch API
/// accepts per call — Amazon SQS `SendMessageBatch`, EventBridge `PutEvents` and Amazon SNS
/// `PublishBatch` 10 entries, Kinesis Data Streams `PutRecords` and Amazon Data Firehose
/// `PutRecordBatch` 500 records, CloudWatch Logs `PutLogEvents` 10,000 events.
///
/// Amazon SNS' figure is its own model's: `PublishBatch` "publishes up to 10 messages to the
/// specified topic in a single batch" and "if you try to send more than 10 messages in a
/// single batch" it is refused
/// (`smithy_query(query="doc",shape="PublishBatch",model_path="services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json")`),
/// so a topic target takes no more records per batch than a queue target does.
///
/// A target whose delivery is ONE call per batch (Lambda, Step Functions, ECS, Batch,
/// SageMaker, an API destination, Timestream, Redshift Data) is deliberately absent: it has
/// no per-call entry limit to cap the batch at, so only the source's own modelled `@range`
/// bounds it.
const TARGET_BATCH_SIZE_CAPS: &[(&str, i32)] = &[
    ("events", 10),
    ("firehose", 500),
    ("kinesis", 500),
    ("logs", 10_000),
    (PIPES_SERVICE_SNS, 10),
    (PIPES_SERVICE_SQS, 10),
];

/// The ARN service namespace of Amazon SQS, named once: it is both a batch cap above and
/// the service whose FIFO queues need a message group id.
const PIPES_SERVICE_SQS: &str = "sqs";

/// The ARN service namespace of Amazon SNS: both a batch cap above and the service whose
/// FIFO topics are no pipe target at all ([`unsupported_target_type`]).
const PIPES_SERVICE_SNS: &str = "sns";

/// The suffix the NAME of a FIFO resource carries — an Amazon SQS FIFO queue's or an Amazon
/// SNS FIFO topic's — so a resource whose name does not end in it is a standard one.
///
/// Source: Amazon SQS requires the name of a FIFO queue to end with `.fifo`, and "for a FIFO
/// (first-in-first-out) topic, the name must end with the .fifo suffix"
/// (`CreateTopicInput$Name` of
/// `services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json`).
/// ONE constant for both, so the write that judges a `Target` and the data plane that
/// delivers to one ([`data_plane::sns_target`]) read a FIFO resource's name alike.
pub(crate) const FIFO_SUFFIX: &str = ".fifo";

/// The vendor the resource `target` names and the largest batch it accepts per delivery, or
/// `None` when that target has no per-call entry limit ([`TARGET_BATCH_SIZE_CAPS`]) and when
/// `target` is not a resource ARN at all.
///
/// The vendor travels WITH the cap because the refusal states both, and the one that proved
/// the cap is the one the sentence has to name.
pub fn target_batch_size_cap(target: &str) -> Option<(&str, i32)> {
    let vendor = ::service_common::arn::vendor(target)?;
    TARGET_BATCH_SIZE_CAPS
        .iter()
        .find(|(namespace, _)| *namespace == vendor)
        .map(|(_, cap)| (vendor, *cap))
}

/// The `BatchSize` a source polls with when that source's parameters name none, as a read of
/// the pipe reports it and as the poller in [`data_plane`] reads the source with — for a pipe
/// whose TARGET is handed a whole batch per delivery.
///
/// Not one of the `BatchSize` members declares a `@default` (each declares only its
/// `@range`), and the model documents the default of the members that have one — a
/// `ParallelizationFactor` of 1, a `MaximumRetryAttempts` of -1 — while documenting none for
/// this one, so the value in force where a configuration names none is the SERVICE's own and
/// nothing in the model states it: it is RECORDED, and every source kind polled under it —
/// a queue, a Kinesis data stream, a DynamoDB table's stream — reports TEN records per batch.
/// It is NOT a value any request
/// carried: a `BatchSize` a
/// request DID carry is stored and reported verbatim ([`stored_source_parameters`], and the
/// `get_or_insert` of [`SOURCE_TYPE_MEMBERS`], which fills an absent member and never replaces
/// a supplied one), so this constant is read back only where no write ever named one. A pipe
/// that wants another number says so.
///
/// What bounds it is the other half of the pipe: a target handed ONE event per delivery takes
/// no batch at all, and the value in force for such a pipe is
/// [`SINGLE_RECORD_BATCH_SIZE`] ([`effective_batch_size`]).
pub const DEFAULT_BATCH_SIZE: i32 = 10;

/// The same value for a pipe whose TARGET is delivered ONE event per invocation
/// ([`SINGLE_RECORD_TARGETS`]): such a target takes a single record per delivery, so a single
/// record is the batch the pipe has in force where its configuration names none.
///
/// RECORDED, from reads of pipes created over a queue source whose parameters name no
/// `BatchSize` at all: a pipe delivering to such a target reports ONE record per batch where
/// one delivering to a target that takes a batch reports ten ([`DEFAULT_BATCH_SIZE`]). It is
/// inside every `BatchSize` member's own `@range` (1..10000), so a read reports a value the
/// member can carry, and it is read back only where no write ever named one.
pub const SINGLE_RECORD_BATCH_SIZE: i32 = 1;

/// The targets a pipe delivers ONE event to per invocation, by the target's ARN service
/// namespace.
///
/// Each is a target whose delivery is one call of that service's own API BUILT from a single
/// event: the `PipeTargetParameters` member that configures it describes one invocation whose
/// values are resolved per record — `EcsTaskParameters` one Amazon ECS task
/// (`TaskDefinitionArn`, one set of overrides), `BatchJobParameters` one AWS Batch job
/// submission (`JobDefinition`, `JobName`), `SageMakerPipelineParameters` one pipeline
/// execution's parameter list, `RedshiftDataParameters` one set of statements run against one
/// database, `TimestreamParameters` one record's time, version and dimension mappings
/// (`smithy-model/com-amazonaws-pipes-pipes.json`). None of them can be handed a batch, so a
/// pipe to such a target has one record per delivery in force.
///
/// Every OTHER target is handed the batch itself — the batch APIs whose per-call entry limit
/// [`TARGET_BATCH_SIZE_CAPS`] states, and the targets that take the whole batch as the payload
/// of one call (a Lambda function, a Step Functions state machine, an HTTP destination) — so
/// the batch in force for a pipe to one of those is the service's own default.
const SINGLE_RECORD_TARGETS: &[&str] = &[
    "batch",
    "ecs",
    "redshift",
    "redshift-serverless",
    "sagemaker",
    "timestream",
];

/// The `BatchSize` a pipe to `target` has IN FORCE where its source parameters name none: the
/// service's own default, bounded by what that target takes in ONE delivery.
///
/// The one reading of that number, so the batch a read of the pipe reports
/// ([`PipeRecord::reported_source_parameters`]) and the batch its poller actually takes
/// ([`data_plane`]) cannot drift apart. It turns on the TARGET and not on the request: a
/// `BatchSize` a configuration names is reported and polled with verbatim, for every kind of
/// source and target.
pub fn effective_batch_size(target: &str) -> i32 {
    let single_record = ::service_common::arn::vendor(target)
        .is_some_and(|vendor| SINGLE_RECORD_TARGETS.contains(&vendor));
    if single_record {
        SINGLE_RECORD_BATCH_SIZE
    } else {
        DEFAULT_BATCH_SIZE
    }
}

/// The largest batch a source read PER SHARD — a DynamoDB or a Kinesis stream — may be
/// configured for without naming a batching window.
///
/// It is the number this service's own refusal of such a configuration CALLS the default
/// ([`batching_window_reason`]), so the threshold the rule applies and the number that
/// sentence names are one constant. It is not the batch size a read reports as in force where
/// a configuration names none, which is the pipe's own ([`effective_batch_size`]).
pub const DEFAULT_STREAM_BATCH_SIZE: i32 = 100;

/// The batch size a pipe's source parameters configure, whichever source type they are
/// for: every `PipeSource*Parameters` shape that can batch carries the same `BatchSize`
/// member, and a pipe reads from exactly one source.
pub fn configured_batch_size(parameters: &PipeSourceParameters) -> Option<i32> {
    let from_each = [
        parameters.sqs_queue_parameters.as_ref().and_then(|p| p.batch_size),
        parameters.kinesis_stream_parameters.as_ref().and_then(|p| p.batch_size),
        parameters.dynamo_db_stream_parameters.as_ref().and_then(|p| p.batch_size),
        parameters.active_mq_broker_parameters.as_ref().and_then(|p| p.batch_size),
        parameters.rabbit_mq_broker_parameters.as_ref().and_then(|p| p.batch_size),
        parameters
            .managed_streaming_kafka_parameters
            .as_ref()
            .and_then(|p| p.batch_size),
        parameters
            .self_managed_kafka_parameters
            .as_ref()
            .and_then(|p| p.batch_size),
    ];
    from_each.into_iter().flatten().next()
}

/// The field a `FilterCriteria` this service cannot accept is refused as, or `None` when
/// every pattern it carries is one.
///
/// A pipe's filter patterns are EventBridge EVENT PATTERNS: each is a JSON object whose
/// members are clauses matched against the event, so text that is not a JSON object is not
/// a pattern at all, and neither is an object whose clauses are not clauses
/// ([`event_pattern_reason`]). The model types `Filter.Pattern` as a plain string, which no
/// boundary constraint can express, so the write that stores one compiles it. An absent or
/// empty pattern carries no event pattern and is left alone — `FilterCriteria` with an
/// empty `Filters` array is how a caller REMOVES filtering.
fn filter_criteria_field(criteria: &FilterCriteria) -> Option<ValidationExceptionField> {
    let patterns = criteria.filters.iter().flat_map(|filters| filters.iter());
    for filter in patterns {
        let pattern = match filter.pattern.as_deref() {
            None | Some("") => continue,
            Some(pattern) => pattern,
        };
        if let Some(reason) = event_pattern_reason(pattern) {
            return Some(validation_field(
                PATTERN_FIELD,
                format!("Invalid Event Pattern. Reason: {reason}."),
            ));
        }
    }
    None
}

/// Why `pattern` is not an event pattern, as the parser that read it reports it — or
/// `None` when it is one.
///
/// The reason is the PARSER's own diagnostic, read through
/// [`::service_common::json_parse_fault`] — the one place this tree states where a
/// submitted JSON document stopped parsing and what was expected there — so two services
/// handed the same text cannot disagree about it. Three readings are this service's own:
///
/// * a text that PARSES but is not an object is not a filter, which is the one fault with
///   no parse failure to report ([`NOT_AN_OBJECT_REASON`]);
/// * a text that parses to an object is read on: an object whose CLAUSES are not clauses
///   is not a pattern either, which the one reading of the pattern language in this tree
///   answers ([`::service_common::event_pattern::clause_form_fault`]);
/// * the parser this service hands a pattern to reads the filter's MEMBERS, so its first
///   expectation is a member name. Where the text does not open the filter object, the
///   parse never begins and stops on its very first character — so that parse is the one
///   RUN (the text read as the object's body, the opening brace the pattern never had
///   prepended), rather than a guess about which fault the text carries: the character and
///   the expectation still come from the parse itself.
fn event_pattern_reason(pattern: &str) -> Option<String> {
    let error = match ::serde_json::from_str::<::serde_json::Value>(pattern) {
        Ok(filter @ ::serde_json::Value::Object(_)) => {
            return ::service_common::event_pattern::clause_form_fault(&filter);
        }
        Ok(_) => return Some(NOT_AN_OBJECT_REASON.to_string()),
        Err(error) => error,
    };
    if !pattern.trim_start().starts_with(FILTER_OBJECT_OPENING) {
        let body = format!("{FILTER_OBJECT_OPENING}{pattern}");
        if let Err(body_error) = ::serde_json::from_str::<::serde_json::Value>(&body) {
            return Some(::service_common::json_parse_fault::unexpected_input(
                &body,
                &body_error,
            ));
        }
    }
    Some(::service_common::json_parse_fault::unexpected_input(
        pattern, &error,
    ))
}

/// The character a filter object opens with, which an event pattern has to.
const FILTER_OBJECT_OPENING: char = '{';

/// The member a refused event pattern is reported at: the one that carried it.
const PATTERN_FIELD: &str = "Pattern";

/// What this service reports for a pattern that parses but is not an object — the one
/// fault with no parse failure behind it, so no parser states it.
const NOT_AN_OBJECT_REASON: &str = "Filter is not an object";

/// The field a batch size the target cannot take is reported at: the member that carried
/// the value the target cannot take.
const BATCH_SIZE_FIELD: &str = "BatchSize";

/// The field a batch larger than its source type's default with no batching window beside
/// it is reported at: the member that has to carry the window, as the model names it on
/// every source-parameters shape that carries one.
const MAXIMUM_BATCHING_WINDOW_FIELD: &str = "MaximumBatchingWindowInSeconds";

/// The smallest batching window such a configuration may name — one second, the smallest
/// `MaximumBatchingWindowInSeconds` admits above the zero that is no window at all
/// (`@range(min: 0, max: 300)`).
const MINIMUM_BATCHING_WINDOW: i32 = 1;

/// What this service reports for a batch larger than the default with no batching window:
/// ONE fixed sentence for the class, naming the window a configuration that batches past
/// the default has to name and the default it went past — the service's own two numbers,
/// with nothing taken from the request.
fn batching_window_reason() -> String {
    format!(
        "Value should be set to at least {MINIMUM_BATCHING_WINDOW} when BatchSize is \
         greater than the default {DEFAULT_STREAM_BATCH_SIZE} value."
    )
}

/// The field a configuration whose source batches MORE records than that source type may be
/// configured for without a window is refused at, or `None` when it names one — and `None`
/// for every source whose batch is at that threshold or smaller.
///
/// A batch past it is a batch the service has to WAIT to fill, so a configuration
/// that asks for one has to say how long the service may wait: the window and the batch size
/// are one setting in two members, which no per-member constraint can express (each passes
/// its own `@range` independently). The rule is stated for the sources read PER SHARD — the
/// two stream parameter shapes, whose threshold is [`DEFAULT_STREAM_BATCH_SIZE`] — because
/// those are the sources whose poll a window bounds;
/// which member carried the batch is enough to decide it, since a configuration carrying
/// another source's member is already refused ([`mismatched_source_parameters_field`]). A
/// configuration naming no batch size at all polls under the value in force
/// ([`DEFAULT_BATCH_SIZE`]), which is what the absent member stands for here.
fn batching_window_field(
    source_parameters: Option<&PipeSourceParameters>,
) -> Option<ValidationExceptionField> {
    let parameters = source_parameters?;
    let per_shard = [
        parameters
            .dynamo_db_stream_parameters
            .as_ref()
            .map(|p| (p.batch_size, p.maximum_batching_window_in_seconds)),
        parameters
            .kinesis_stream_parameters
            .as_ref()
            .map(|p| (p.batch_size, p.maximum_batching_window_in_seconds)),
    ];
    per_shard
        .into_iter()
        .flatten()
        .find(|(batch_size, window)| {
            batch_size.unwrap_or(DEFAULT_BATCH_SIZE) > DEFAULT_STREAM_BATCH_SIZE
                && window.unwrap_or_default() < MINIMUM_BATCHING_WINDOW
        })
        .map(|_| validation_field(MAXIMUM_BATCHING_WINDOW_FIELD, batching_window_reason()))
}

/// The request members that carry a pipe's source and target configuration, which a member
/// nested inside one is reported under (`SourceParameters.<Member>`,
/// `TargetParameters.<Member>`).
const SOURCE_PARAMETERS_MEMBER: &str = "SourceParameters";
const TARGET_PARAMETERS_MEMBER: &str = "TargetParameters";

/// The `PipeTargetParameters` member that configures an Amazon SQS queue target, as the
/// model names it — the member a requirement of such a target is reported at.
const SQS_QUEUE_PARAMETERS_MEMBER: &str = "SqsQueueParameters";

/// The member a template that spells no JSON is reported at: the one that carried it, as
/// both `PipeTargetParameters` and `PipeEnrichmentParameters` name it — which is why the
/// refusal reads alike whichever of the two carried the template.
const INPUT_TEMPLATE_MEMBER: &str = "InputTemplate";

/// What this service reports for an `InputTemplate` that is JSON text and spells no JSON
/// document: ONE fixed sentence for the class, the offending member's name being the only
/// part of the refusal that varies ([`input_template_violation`]).
const MALFORMED_INPUT_TEMPLATE_MESSAGE: &str = "Invalid JSON format for Input Template.";

/// What this service reports for a member the request had to carry and did not, and what it
/// reports for a TARGET parameter the target resource requires that the configuration does
/// not supply.
///
/// TWO sentences, deliberately: the service words the target side as its own refusal, naming
/// the target, so neither constant is the other spelled differently and unifying them would
/// change what a client reads.
const MISSING_PARAMETER_MESSAGE: &str = "Missing required parameter.";
const MISSING_TARGET_PARAMETER_MESSAGE: &str = "Missing required target parameter.";

/// What this service reports for a `SourceParameters` member the pipe's SOURCE cannot have —
/// one that configures another kind of source: ONE sentence whose only variable part is the
/// kind of source the pipe resolves to ([`source_type_of`]), which is what makes the member
/// inapplicable. Nothing else of the request is echoed; which member was refused is the
/// field's own to say.
///
/// RECORDED for the source side, as `tests/all/pipe_refusal_bodies.rs` pins it.
///
/// `pub(crate)` because `UpdatePipe` refuses the same class while it MERGES a replacement
/// source configuration over the stored one, where it holds the member and the type and no
/// whole configuration yet — so both paths state the refusal in these same words rather than
/// in two spellings of it.
pub(crate) fn invalid_source_parameter_reason(source_type: &str) -> String {
    format!("Invalid source parameter provided for source {source_type}.")
}

/// What this service reports for the other half of the pipe: a `TargetParameters` member that
/// configures another kind of target.
///
/// ONE fixed sentence for the whole class, with NOTHING taken from the request and no kind of
/// resource in it — unlike the source side above, whose recorded wording names the kind of
/// source. Which member was refused is the field's own to say, and the kind of target that
/// makes the member inapplicable is read off the `Target` the request already carries, so
/// stating it again would only make one class of refusal read in as many ways as there are
/// kinds of target.
///
/// RECORDED for the target side, as `tests/all/pipe_target_parameter_refusal.rs` pins it.
const INVALID_TARGET_PARAMETER_MESSAGE: &str = "Invalid target parameter provided for target.";

/// The member a `Target` naming no supported pipe target is reported at: the one that
/// carried the ARN, as the model names it.
const TARGET_MEMBER: &str = "Target";

/// What this service reports FIRST for such a `Target`: the fixed phrase for the class — the
/// ARN names no target a pipe delivers to — with nothing taken from the request.
const INVALID_TARGET_ARN_MESSAGE: &str = "Invalid pipe target ARN";

/// How this service NAMES the kind of target an Amazon SNS FIFO topic is, in the second
/// sentence of that refusal ([`unsupported_target_message`]): a FIFO topic is its own kind of
/// destination rather than the topic target a pipe supports, so the name says so.
const SNS_FIFO_TARGET_TYPE: &str = "SNS FIFO";

/// The second sentence of that refusal: fixed text around the ONE variable part, the kind of
/// target the `Target` resolved to, which is what makes the configuration unsupported.
fn unsupported_target_message(target_type: &str) -> String {
    format!("{target_type} is not a supported service for a target.")
}

/// One `SourceParameters` member that belongs to a source TYPE.
pub struct SourceTypeMember {
    /// The member, as the model names it.
    pub member: &'static str,
    /// The source type it belongs to, as [`source_type_of`] reports one.
    pub source_type: &'static str,
    /// Whether a source of that type has a legal configuration that OMITS this member.
    /// `false` where the member's own shape declares a `@required` member, so no
    /// configuration of such a source can leave the member out.
    pub omittable: bool,
    /// Whether a source configuration carries this member. The ONE place the member's
    /// name and the field that holds it are paired, so a rule about the member reads it
    /// off the table rather than naming the field again.
    pub carried: fn(&PipeSourceParameters) -> bool,
    /// Whether a source of this type is read PER SHARD, which is the scope the model gives
    /// `ParallelizationFactor` — "the number of batches to process concurrently from each
    /// shard" — and which only the two stream parameter shapes carry. A pipe over such a
    /// source reports what its poller made of its last pass as the reason it is running
    /// ([`PipeRecord::reported_state_reason`]).
    pub per_shard: bool,
    /// Report the `BatchSize` a source of this type POLLS WITH onto this member of a
    /// configuration a read is about to report, so a reader sees the value in force rather
    /// than nothing where the request named none ([`PipeRecord::reported_source_parameters`]).
    ///
    /// The number in force is the pipe's, not this member's ([`effective_batch_size`]): it is
    /// handed in, so every source kind this emulator polls reports the one number its own
    /// poller takes.
    ///
    /// A no-op where the configuration already names one, and where this emulator polls no
    /// source of that type: there is no value in force to report then, so the stored
    /// configuration is reported exactly as it was written. Only the one member
    /// whose shape can be synthesized (`omittable`) is added to a configuration that lacks
    /// it — the others declare a `@required` member this has no value for.
    pub report_effective_batch_size: fn(&mut PipeSourceParameters, i32),
}

/// Every `SourceParameters` member that belongs to a source type.
///
/// Source: the members of `PipeSourceParameters` in
/// `smithy-model/com-amazonaws-pipes-pipes.json` (`UpdatePipeSourceParameters` names them
/// identically) — each is the parameters of exactly ONE source type — paired with the
/// service namespace of that type's resource ARN and with whether that type can be
/// configured without the member. `FilterCriteria`, the one member that belongs to no
/// source type, is deliberately absent: it applies to a pipe whatever its source is.
///
/// `omittable` is read off the member's own shape in that model:
/// `PipeSourceSqsQueueParameters` declares no `@required` member, so an Amazon SQS source
/// needs no parameters at all; the two stream shapes declare `StartingPosition`, the two
/// Kafka shapes `TopicName` and the two broker shapes `QueueName` and `Credentials`, so a
/// source of one of those types has no legal configuration with the member absent.
///
/// One source type — an Amazon MQ broker, which is `arn:…:mq:…` whichever engine it runs
/// — has TWO members that configure it, and the `Source` does not say which engine the
/// broker runs. A configuration carrying neither is still illegal, so the refusal names
/// both candidates rather than guessing one ([`missing_source_parameters_fields`]).
pub const SOURCE_TYPE_MEMBERS: &[SourceTypeMember] = &[
    SourceTypeMember {
        member: "KinesisStreamParameters",
        source_type: "kinesis",
        omittable: false,
        per_shard: true,
        carried: |parameters| parameters.kinesis_stream_parameters.is_some(),
        report_effective_batch_size: |parameters, in_force| {
            if let Some(stream) = parameters.kinesis_stream_parameters.as_mut() {
                stream.batch_size.get_or_insert(in_force);
            }
        },
    },
    SourceTypeMember {
        member: "DynamoDBStreamParameters",
        source_type: "dynamodb",
        omittable: false,
        per_shard: true,
        carried: |parameters| parameters.dynamo_db_stream_parameters.is_some(),
        report_effective_batch_size: |parameters, in_force| {
            if let Some(stream) = parameters.dynamo_db_stream_parameters.as_mut() {
                stream.batch_size.get_or_insert(in_force);
            }
        },
    },
    SourceTypeMember {
        member: "SqsQueueParameters",
        source_type: PIPES_SERVICE_SQS,
        omittable: true,
        per_shard: false,
        carried: |parameters| parameters.sqs_queue_parameters.is_some(),
        report_effective_batch_size: |parameters, in_force| {
            parameters
                .sqs_queue_parameters
                .get_or_insert_with(Default::default)
                .batch_size
                .get_or_insert(in_force);
        },
    },
    SourceTypeMember {
        member: "ActiveMQBrokerParameters",
        source_type: "mq",
        omittable: false,
        per_shard: false,
        carried: |parameters| parameters.active_mq_broker_parameters.is_some(),
        report_effective_batch_size: |_, _| {},
    },
    SourceTypeMember {
        member: "RabbitMQBrokerParameters",
        source_type: "mq",
        omittable: false,
        per_shard: false,
        carried: |parameters| parameters.rabbit_mq_broker_parameters.is_some(),
        report_effective_batch_size: |_, _| {},
    },
    SourceTypeMember {
        member: "ManagedStreamingKafkaParameters",
        source_type: "kafka",
        omittable: false,
        per_shard: false,
        carried: |parameters| parameters.managed_streaming_kafka_parameters.is_some(),
        report_effective_batch_size: |_, _| {},
    },
    SourceTypeMember {
        member: "SelfManagedKafkaParameters",
        source_type: SELF_MANAGED_KAFKA,
        omittable: false,
        per_shard: false,
        carried: |parameters| parameters.self_managed_kafka_parameters.is_some(),
        report_effective_batch_size: |_, _| {},
    },
];

/// The source type `member` belongs to, per [`SOURCE_TYPE_MEMBERS`], or the empty string
/// for a member that belongs to none.
pub fn member_source_type(member: &str) -> &'static str {
    SOURCE_TYPE_MEMBERS
        .iter()
        .find(|entry| entry.member == member)
        .map_or("", |entry| entry.source_type)
}

/// The source type a `Source` names, as the token this service names a source by: the
/// vendor of its ARN as `service_common::arn` reads one — the one parse of an ARN's fields
/// in this tree — or [`SELF_MANAGED_KAFKA`] for the one non-ARN form `ArnOrUrl` admits.
///
/// Read off the `Source` rather than off a record, because both the write that creates a
/// pipe (which has no record yet) and the reads of a stored one resolve the same token.
pub fn source_type_of(source: &str) -> String {
    if source
        .get(..SELF_MANAGED_KAFKA_SCHEME.len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(SELF_MANAGED_KAFKA_SCHEME))
    {
        return SELF_MANAGED_KAFKA.to_string();
    }
    ::service_common::arn::vendor(source)
        .unwrap_or_default()
        .to_string()
}

/// The fields a configuration whose `Source` names a kind of resource that cannot be
/// configured without its own `SourceParameters` member is refused at — empty when the
/// configuration carries one of them, or when the source's type needs none.
///
/// This is the requirement the SERVICE derives from the resource the `Source` ARN names:
/// the model makes every member of `PipeSourceParameters` optional, so no boundary
/// constraint can express it, but the parameters shape of a source type may itself declare
/// a `@required` member ([`SOURCE_TYPE_MEMBERS`]), and then no legal configuration of such
/// a source leaves that member out.
///
/// A source type configured by SEVERAL such members — an Amazon MQ broker, whose ARN does
/// not say which engine it runs — needs one of them, so carrying any one satisfies the
/// rule and carrying none is refused naming every candidate: which member the request had
/// to carry is the caller's to choose, and the refusal states the choice rather than
/// inventing it.
fn missing_source_parameters_fields(
    source: &str,
    source_parameters: Option<&PipeSourceParameters>,
) -> Vec<ValidationExceptionField> {
    let source_type = source_type_of(source);
    let required: Vec<&SourceTypeMember> = SOURCE_TYPE_MEMBERS
        .iter()
        .filter(|entry| !entry.omittable && entry.source_type == source_type)
        .collect();
    let carried = required.iter().any(|entry| {
        source_parameters.is_some_and(|parameters| (entry.carried)(parameters))
    });
    if carried {
        return Vec::new();
    }
    required
        .into_iter()
        .map(|entry| {
            validation_field(
                format!("{SOURCE_PARAMETERS_MEMBER}.{}", entry.member),
                MISSING_PARAMETER_MESSAGE,
            )
        })
        .collect()
}

/// One `TargetParameters` member that belongs to a target TYPE.
///
/// The mirror of [`SourceTypeMember`] for the other half of a pipe: the member that carries
/// the parameters of ONE kind of target resource, for the kinds that cannot be configured
/// without it.
pub struct TargetTypeMember {
    /// The member, as the model names it.
    pub member: &'static str,
    /// The target type it belongs to: the service namespace of the resource ARN such a
    /// target is named by, as [`::service_common::arn`] reads one.
    pub target_type: &'static str,
    /// Whether a target of that type has a legal configuration that OMITS this member.
    /// `false` where the member's own shape declares a `@required` member, so no
    /// configuration of such a target can leave the member out — the mirror of
    /// [`SourceTypeMember::omittable`].
    pub omittable: bool,
    /// Whether a target configuration carries this member. The ONE place the member's name
    /// and the field that holds it are paired, so a rule about the member reads it off the
    /// table rather than naming the field again.
    pub carried: fn(&PipeTargetParameters) -> bool,
}

/// Every member of `PipeTargetParameters` that configures ONE kind of target, beside the kind
/// it configures and whether a target of that kind can be configured without it.
///
/// Source: the members of `PipeTargetParameters` in
/// `smithy-model/com-amazonaws-pipes-pipes.json`, each paired with the service namespace of the
/// resource ARN a target it configures is named by — `LambdaFunctionParameters` a Lambda
/// function, `StepFunctionStateMachineParameters` a Step Functions state machine,
/// `KinesisStreamParameters` a Kinesis data stream, `EcsTaskParameters` an Amazon ECS task,
/// `BatchJobParameters` a Batch job, `SqsQueueParameters` an Amazon SQS queue,
/// `RedshiftDataParameters` a Redshift cluster or serverless workgroup,
/// `SageMakerPipelineParameters` a SageMaker pipeline, `EventBridgeEventBusParameters` an
/// EventBridge event bus, `CloudWatchLogsParameters` a CloudWatch Logs log stream,
/// `TimestreamParameters` a Timestream table, and `HttpParameters` the two destinations its
/// own documentation names ("an API Gateway REST APIs or EventBridge ApiDestinations"), which
/// are reached by an API Gateway ARN and by an EventBridge api-destination ARN. `InputTemplate`
/// is deliberately absent: it belongs to no target type, because any target may be handed a
/// template instead of the event.
///
/// `omittable` is read off the member's own shape in that model: a parameters shape declaring
/// at least one `@required` member — `PipeTargetKinesisStreamParameters` (`PartitionKey`),
/// `PipeTargetEcsTaskParameters` (`TaskDefinitionArn`), `PipeTargetBatchJobParameters`
/// (`JobDefinition`, `JobName`), `PipeTargetRedshiftDataParameters` (`Database`, `Sqls`) and
/// `PipeTargetTimestreamParameters` (`TimeValue`, `VersionValue`, `DimensionMappings`) — has no
/// legal configuration with the member absent, because the parameters it would have to carry
/// have no value to default to. Every other target has a legal configuration carrying no
/// parameters whatever; the ONE requirement a queue target can have is the FIFO one, which is a
/// property of the queue rather than of the member's shape and is stated with the other
/// cross-member rules ([`cross_resource_field`]).
///
/// A member reached by SEVERAL kinds of ARN — the Redshift Data API target (a provisioned
/// cluster and a serverless workgroup) and the HTTP target — appears once per type, so a rule
/// that asks which types a member configures reads them all off this one table.
pub const TARGET_TYPE_MEMBERS: &[TargetTypeMember] = &[
    TargetTypeMember {
        member: "LambdaFunctionParameters",
        target_type: "lambda",
        omittable: true,
        carried: |parameters| parameters.lambda_function_parameters.is_some(),
    },
    TargetTypeMember {
        member: "StepFunctionStateMachineParameters",
        target_type: "states",
        omittable: true,
        carried: |parameters| parameters.step_function_state_machine_parameters.is_some(),
    },
    TargetTypeMember {
        member: "SqsQueueParameters",
        target_type: PIPES_SERVICE_SQS,
        omittable: true,
        carried: |parameters| parameters.sqs_queue_parameters.is_some(),
    },
    TargetTypeMember {
        member: "EventBridgeEventBusParameters",
        target_type: "events",
        omittable: true,
        carried: |parameters| parameters.event_bridge_event_bus_parameters.is_some(),
    },
    TargetTypeMember {
        member: "CloudWatchLogsParameters",
        target_type: "logs",
        omittable: true,
        carried: |parameters| parameters.cloud_watch_logs_parameters.is_some(),
    },
    TargetTypeMember {
        member: "SageMakerPipelineParameters",
        target_type: "sagemaker",
        omittable: true,
        carried: |parameters| parameters.sage_maker_pipeline_parameters.is_some(),
    },
    TargetTypeMember {
        member: "HttpParameters",
        target_type: "apigateway",
        omittable: true,
        carried: |parameters| parameters.http_parameters.is_some(),
    },
    TargetTypeMember {
        member: "HttpParameters",
        target_type: "execute-api",
        omittable: true,
        carried: |parameters| parameters.http_parameters.is_some(),
    },
    TargetTypeMember {
        member: "HttpParameters",
        target_type: "events",
        omittable: true,
        carried: |parameters| parameters.http_parameters.is_some(),
    },
    TargetTypeMember {
        member: "KinesisStreamParameters",
        target_type: "kinesis",
        omittable: false,
        carried: |parameters| parameters.kinesis_stream_parameters.is_some(),
    },
    TargetTypeMember {
        member: "EcsTaskParameters",
        target_type: "ecs",
        omittable: false,
        carried: |parameters| parameters.ecs_task_parameters.is_some(),
    },
    TargetTypeMember {
        member: "BatchJobParameters",
        target_type: "batch",
        omittable: false,
        carried: |parameters| parameters.batch_job_parameters.is_some(),
    },
    TargetTypeMember {
        member: "RedshiftDataParameters",
        target_type: "redshift",
        omittable: false,
        carried: |parameters| parameters.redshift_data_parameters.is_some(),
    },
    TargetTypeMember {
        member: "RedshiftDataParameters",
        target_type: "redshift-serverless",
        omittable: false,
        carried: |parameters| parameters.redshift_data_parameters.is_some(),
    },
    TargetTypeMember {
        member: "TimestreamParameters",
        target_type: "timestream",
        omittable: false,
        carried: |parameters| parameters.timestream_parameters.is_some(),
    },
];

/// The field a configuration whose `Target` names a kind of resource that cannot be configured
/// without its own `TargetParameters` member is refused at — `None` when the configuration
/// carries that member, and when the target's kind needs none.
///
/// This is the requirement the SERVICE derives from the resource the `Target` ARN names: the
/// model makes every member of `PipeTargetParameters` optional, so no boundary constraint can
/// express it, but the parameters shape of a target kind may itself declare a `@required`
/// member ([`TARGET_TYPE_MEMBERS`]), and then no legal configuration of such a target leaves
/// that member out. Reported at the `TargetParameters` member that configures that kind of
/// target — the parameters the pipe needed and has not got, not the leaf inside them — with
/// the one sentence that states a target parameter is missing
/// ([`MISSING_TARGET_PARAMETER_MESSAGE`]).
fn missing_target_parameters_field(
    target: &str,
    target_parameters: Option<&PipeTargetParameters>,
) -> Option<ValidationExceptionField> {
    let target_type = ::service_common::arn::vendor(target)?;
    let entry = TARGET_TYPE_MEMBERS
        .iter()
        .find(|entry| !entry.omittable && entry.target_type == target_type)?;
    let carried = target_parameters.is_some_and(|parameters| (entry.carried)(parameters));
    (!carried).then(|| {
        validation_field(
            format!("{TARGET_PARAMETERS_MEMBER}.{}", entry.member),
            MISSING_TARGET_PARAMETER_MESSAGE,
        )
    })
}

/// The field a configuration carrying a `TargetParameters` member that configures a kind of
/// target its `Target` does NOT name is refused at, or `None` when every member it carries
/// configures the kind of target the pipe delivers to.
///
/// Each member of `PipeTargetParameters` configures exactly one kind of target
/// ([`TARGET_TYPE_MEMBERS`]), so a member for another kind can never be applied to this pipe's
/// deliveries: the configuration asks for behaviour the target cannot have. The model makes
/// every member optional and no boundary constraint spans two members, so this is the service's
/// own rule, and it is decided from the `Target` and the parameters alone — before anything is
/// stored, by both writes that can configure a pipe.
///
/// Reported at the member that carried the parameters, with the one FIXED sentence this
/// service refuses a target parameters member for another kind of target with
/// ([`INVALID_TARGET_PARAMETER_MESSAGE`]) — the same field spelling as the source side of this
/// rule, and the same sentence whatever kind of target the pipe delivers to. The
/// `InputTemplate` a target of any kind may carry belongs to no type and is never reported
/// here.
fn mismatched_target_parameters_field(
    target: &str,
    target_parameters: Option<&PipeTargetParameters>,
) -> Option<ValidationExceptionField> {
    let parameters = target_parameters?;
    let target_type = ::service_common::arn::vendor(target)?;
    TARGET_TYPE_MEMBERS
        .iter()
        .filter(|entry| (entry.carried)(parameters))
        .find(|entry| {
            !TARGET_TYPE_MEMBERS
                .iter()
                .any(|other| other.member == entry.member && other.target_type == target_type)
        })
        .map(|entry| validation_field(entry.member, INVALID_TARGET_PARAMETER_MESSAGE))
}

/// The same rule for the other half of a pipe: the field a configuration carrying a
/// `SourceParameters` member that configures a kind of source its `Source` does NOT name is
/// refused at, or `None` when every member it carries configures the kind of source the pipe
/// polls.
///
/// `FilterCriteria` belongs to no source type — a pipe over any source may filter — so it is
/// never reported here ([`SOURCE_TYPE_MEMBERS`] leaves it out). `UpdatePipe` refuses the same
/// class as it merges a replacement configuration over the stored one, in the same words.
fn mismatched_source_parameters_field(
    source: &str,
    source_parameters: Option<&PipeSourceParameters>,
) -> Option<ValidationExceptionField> {
    let parameters = source_parameters?;
    let source_type = source_type_of(source);
    SOURCE_TYPE_MEMBERS
        .iter()
        .filter(|entry| (entry.carried)(parameters))
        .find(|entry| entry.source_type != source_type)
        .map(|entry| {
            validation_field(entry.member, invalid_source_parameter_reason(&source_type))
        })
}

/// The field a target parameter written as a JSON PATH into the event that is no such path
/// is refused at, or `None` when every path-valued parameter the configuration carries is
/// one.
///
/// A target parameter's value is used as configured unless it is written in the dynamic-path
/// form, in which case it is a path into each event the pipe delivers and is resolved per
/// record — so whether it IS such a path is a property of the value alone, and it is decided
/// HERE, before anything is stored, rather than left for a delivery to discover. WHICH
/// parameters are read that way is the delivery's own reading
/// ([`data_plane::resolved_parameters`]), so a write judges exactly the values a delivery
/// resolves; what FORM such a path takes is the model's ([`TARGET_JSON_PATH_PATTERN`]).
///
/// The refusal names the LEAF member that carried the value, as the model names it, and the
/// reason interpolates the submitted path into the fixed sentence
/// ([`invalid_json_path_reason`]).
fn invalid_target_path_field(
    target_parameters: Option<&PipeTargetParameters>,
) -> Option<ValidationExceptionField> {
    target_parameters
        .map(data_plane::resolved_parameters)
        .unwrap_or_default()
        .into_iter()
        .find(|(_, value)| {
            data_plane::written_as_a_dynamic_path(value)
                && !::service_common::unapplied_patterns::modelled_pattern_admits(
                    TARGET_JSON_PATH_PATTERN,
                    value,
                )
        })
        .map(|(member, value)| validation_field(member, invalid_json_path_reason(value)))
}

/// The FORM a target parameter written as a JSON path into the event takes, as the model
/// states it: the `@pattern` of `JsonPath` in `smithy-model/com-amazonaws-pipes-pipes.json`,
/// which is the shape the target parameters the model DOES type as paths target
/// (`PipeTargetEventBridgeEventBusParameters$Time`,
/// `PipeTargetCloudWatchLogsParameters$Timestamp`) and the path alternative of
/// `ArnOrJsonPath` and `SecretManagerArnOrJsonPath`.
///
/// The other path-valued target parameters are modelled as plain strings — a partition key or
/// a message group id is a literal value just as often as a path — so no constraint of their
/// own states this form, and this is where it is stated for them. Held to the value the one
/// way every modelled expression in this tree is applied
/// (`service_common::unapplied_patterns`), so a path accepted at such a member is one the
/// boundary would have accepted at a member the model types as a path.
const TARGET_JSON_PATH_PATTERN: &str = r"^\$(\.[\w/_-]+(\[(\d+|\*)\])*)*$";

/// What this service reports for a target parameter written in the dynamic-path form that is
/// no JSON path: ONE sentence whose fixed text is `Invalid JSON path ` and
/// ` provided in the service target parameters.`, with the submitted path echoed verbatim
/// between them — the member it arrived on being reported by the field itself.
fn invalid_json_path_reason(path: &str) -> String {
    format!("Invalid JSON path {path} provided in the service target parameters.")
}

/// The `ValidationException` a pipe configuration is refused with when it breaks a rule
/// about the RESOURCES the pipe names rather than about the shape of the request, or `None`
/// when it breaks none.
///
/// These are the rules no modelled constraint can express, because each spans two members or
/// turns on the kind of resource an ARN names: a `Target` has to name a kind of resource that
/// IS a pipe target ([`unsupported_target_fields`]), the `SourceParameters` member a source
/// needs is the one for the kind of resource its
/// `Source` names ([`missing_source_parameters_fields`]), the `TargetParameters` member a
/// target needs is the one for the kind of resource its `Target` names
/// ([`missing_target_parameters_field`]), a parameters member a configuration carries has to
/// configure the kind of resource the pipe's own `Source` or `Target` names
/// ([`mismatched_source_parameters_field`], [`mismatched_target_parameters_field`]), a target
/// parameter written as a path into the event
/// has to be a path this service resolves ([`invalid_target_path_field`]), the batch size the
/// source reads is bounded by what the TARGET accepts per delivery ([`target_batch_size_cap`])
/// and, past that source's own default, needs the batching window the service may fill it
/// within ([`batching_window_field`]),
/// a FIFO queue target needs the message group id its sends are ordered by, and a filter
/// pattern has to be an event pattern ([`filter_criteria_field`]). Checked by both writes that
/// can configure a pipe, against the configuration the pipe would END UP with, so neither a
/// create nor an update can leave a pipe AWS would never have accepted.
pub fn cross_resource_violation(
    source: &str,
    source_parameters: Option<&PipeSourceParameters>,
    target: &str,
    target_parameters: Option<&PipeTargetParameters>,
) -> Option<ValidationException> {
    // Before any rule ABOUT the target's parameters, because a `Target` that names no target
    // a pipe delivers to has no parameters to judge: what the caller has to change is the
    // `Target` itself.
    if let Some(fields) = unsupported_target_fields(target) {
        return Some(validation_error(fields));
    }
    // First of the rest, because a source configuration that is not there at all can carry
    // no batch size and no filter either.
    let missing = missing_source_parameters_fields(source, source_parameters);
    if !missing.is_empty() {
        return Some(validation_error(missing));
    }
    // Then whether the members the configuration DOES carry belong to the source it names: a
    // member for another kind of source configures nothing this pipe polls, whatever values it
    // holds.
    if let Some(field) = mismatched_source_parameters_field(source, source_parameters) {
        return Some(validation_error(vec![field]));
    }
    let field = cross_resource_field(source_parameters, target, target_parameters)?;
    Some(validation_error(vec![field]))
}

/// The `ValidationException` a pipe configuration is refused with when an `InputTemplate`
/// it carries does not spell the valid JSON text that member is, or `None` when every
/// template it carries does.
///
/// A template is "Valid JSON text passed to the target" (and the same sentence for the
/// enrichment's own), with its placeholders standing where a JSON value or a string's
/// characters stand, so whether it spells that JSON is decided from the template's own text
/// ([`data_plane::spells_malformed_json`]) and decided at AUTHORING time: a write carrying
/// one that spells no JSON stores nothing, rather than leaving a broken template to be
/// discovered by a delivery. Asked of the configuration the pipe would END UP with by both
/// writes that can configure one, and of BOTH members that carry a template, which are
/// reported alike — the member's own name is the only part of this refusal that varies.
pub fn input_template_violation(
    enrichment_parameters: Option<&PipeEnrichmentParameters>,
    target_parameters: Option<&PipeTargetParameters>,
) -> Option<ValidationException> {
    let templates = [
        enrichment_parameters.and_then(|parameters| parameters.input_template.as_deref()),
        target_parameters.and_then(|parameters| parameters.input_template.as_deref()),
    ];
    templates
        .into_iter()
        .flatten()
        .any(data_plane::spells_malformed_json)
        .then(|| {
            validation_error(vec![validation_field(
                INPUT_TEMPLATE_MEMBER,
                MALFORMED_INPUT_TEMPLATE_MESSAGE,
            )])
        })
}

/// How this service names the kind of target the `Target` ARN `target` resolves to, for a
/// value naming a kind of resource that is NOT a pipe target — `None` for every target a pipe
/// may deliver to.
///
/// An Amazon SNS FIFO topic is such a kind: "Every message must include a `MessageGroupId`"
/// for a FIFO topic (`PublishInput$MessageGroupId` of Amazon SNS' model), and
/// `PipeTargetParameters` carries no Amazon SNS parameters shape at all — so no configuration
/// of a pipe can say which group such a topic's messages are ordered under, and a FIFO topic
/// is no destination a pipe publishes to. A FIFO topic is one whose NAME ends with
/// [`FIFO_SUFFIX`], which is the resource field of its ARN; an Amazon SQS FIFO QUEUE target is
/// not of this class — a queue target's own parameters carry the group its sends are ordered
/// by ([`cross_resource_field`]), so such a target is supported and merely requires it.
fn unsupported_target_type(target: &str) -> Option<&'static str> {
    let topic = ::service_common::arn::parse_of(target, PIPES_SERVICE_SNS)?;
    topic
        .resource
        .ends_with(FIFO_SUFFIX)
        .then_some(SNS_FIFO_TARGET_TYPE)
}

/// The fields a configuration whose `Target` names a kind of resource that is no pipe target
/// is refused at, or `None` when it names one ([`unsupported_target_type`]).
///
/// TWO entries, both naming the `Target` member the value arrived on: the class — the ARN
/// names no pipe target — and then which kind of target it does name, because those are two
/// readings of the one value and a client is told both. Decided from the `Target` alone, so
/// both writes that can configure a pipe refuse such a value before anything is stored and
/// no pipe is ever left bound to a target it could never deliver to.
fn unsupported_target_fields(target: &str) -> Option<Vec<ValidationExceptionField>> {
    let target_type = unsupported_target_type(target)?;
    Some(vec![
        validation_field(TARGET_MEMBER, INVALID_TARGET_ARN_MESSAGE),
        validation_field(TARGET_MEMBER, unsupported_target_message(target_type)),
    ])
}

/// The one field [`cross_resource_violation`] reports for the rules that name exactly one,
/// in the order they are stated.
fn cross_resource_field(
    source_parameters: Option<&PipeSourceParameters>,
    target: &str,
    target_parameters: Option<&PipeTargetParameters>,
) -> Option<ValidationExceptionField> {
    if let Some(criteria) = source_parameters.and_then(|p| p.filter_criteria.as_ref()) {
        if let Some(field) = filter_criteria_field(criteria) {
            return Some(field);
        }
    }

    if let (Some(batch_size), Some((target_type, cap))) = (
        source_parameters.and_then(configured_batch_size),
        target_batch_size_cap(target),
    ) {
        if batch_size > cap {
            return Some(validation_field(
                BATCH_SIZE_FIELD,
                format!(
                    "The configured batch size {batch_size} is greater than the max \
                     supported batch size {cap} for target {target_type}."
                ),
            ));
        }
    }

    // Then the other half of the batch setting: a batch past the source's own default is one
    // the service has to WAIT to fill, so such a configuration has to name the window it may
    // wait for ([`batching_window_field`]). After the cap above, because a batch no target
    // takes is refused for the size itself whatever window stands beside it.
    if let Some(field) = batching_window_field(source_parameters) {
        return Some(field);
    }

    // Whether the `TargetParameters` members the configuration carries belong to the kind of
    // target it names at all, before any rule about what such a target REQUIRES: a member that
    // configures another kind of target can never be applied to this pipe's deliveries, so
    // that is what the caller has to change.
    if let Some(field) = mismatched_target_parameters_field(target, target_parameters) {
        return Some(field);
    }

    // A FIFO queue orders its messages by message group, and `SendMessage` to one requires
    // the group to send in — which for a pipe is the target parameter, whether it carries
    // the group literally or a path to read it from each event. A FIFO queue is one whose
    // NAME carries the suffix, which is the resource field of its ARN
    // (`service_common::arn` reads both fields).
    //
    // A target parameter the target RESOURCE requires and the configuration does not supply
    // is reported at the `TargetParameters` member that configures that kind of target —
    // the parameters the pipe needed and has not got, not the leaf inside them — with the
    // one sentence that states a target parameter is missing
    // ([`MISSING_TARGET_PARAMETER_MESSAGE`]), because what the caller has to supply is that
    // member's configuration whether the member is absent altogether or merely incomplete.
    let fifo_target = ::service_common::arn::parse_of(target, PIPES_SERVICE_SQS)
        .is_some_and(|queue| queue.resource.ends_with(FIFO_SUFFIX));
    let message_group_id = target_parameters
        .and_then(|p| p.sqs_queue_parameters.as_ref())
        .and_then(|p| p.message_group_id.as_deref())
        .filter(|id| !id.is_empty());
    if fifo_target && message_group_id.is_none() {
        return Some(validation_field(
            format!("{TARGET_PARAMETERS_MEMBER}.{SQS_QUEUE_PARAMETERS_MEMBER}"),
            MISSING_TARGET_PARAMETER_MESSAGE,
        ));
    }

    // The TARGET's own parameters: the member a target of this kind cannot be configured
    // without, and then — for a configuration that does carry its parameters — whether every
    // value written as a path into the event is one the deliveries can resolve.
    if let Some(field) = missing_target_parameters_field(target, target_parameters) {
        return Some(field);
    }
    if let Some(field) = invalid_target_path_field(target_parameters) {
        return Some(field);
    }

    None
}

/// The region an ARN carries when the request names none.
const DEFAULT_REGION: &str = "us-east-1";

/// How long after a lifecycle call a pipe settles out of its transient state
/// (`CREATING`, `STARTING`, `STOPPING`, `UPDATING`) into the state the caller asked for.
///
/// AWS does not publish this duration, so it is CHOSEN, not cited: long enough that a
/// caller acting straight after the call still observes the transient state, short
/// enough to be waited out. It is never zero and nothing ever sleeps for it — the due
/// instant is stored and the move is materialised by whichever later call reads the
/// pipe (see [`ComAmazonawsPipesPipesState::settle_due_transitions`]).
pub const STATE_SETTLE_DELAY: Duration = Duration::from_millis(500);

/// The `StateReason` of a pipe whose current state is one its CALLER drove it into — the
/// state a lifecycle call (a creation with a `DesiredState`, a start, a stop, an update)
/// asked the pipe to be in, as against one this service moved it to on its own.
///
/// Recorded behaviour: a pipe resting in the state its caller asked for reports this
/// FIXED token. It says HOW the pipe reached its state, so it is neither read from the
/// request nor minted per call. A pipe that has a READER of its source reports that reader's
/// reading instead, which is what such a pipe says about itself
/// ([`PipeRecord::reported_state_reason`]).
pub const USER_INITIATED_STATE_REASON: &str = "USER_INITIATED";

/// The `StateReason` a pipe whose source reader has processed no record of that source
/// reports: that reader's reading of what it has processed, which is nothing.
///
/// Recorded behaviour, as a FIXED sentence with no variable part: it is what a pipe over a
/// source read PER SHARD reports from its creation — such a pipe is created with a reader of
/// that source — until a pass of its poller has processed records. A pipe created with no
/// such reader reports the lifecycle reason throughout
/// ([`PipeRecord::reported_state_reason`]).
pub const NO_RECORDS_PROCESSED_STATE_REASON: &str = "No records processed";

/// The same reader's reading once a pass HAS processed the records it polled: the result of
/// that attempt.
///
/// NOT recorded for this service: what IS recorded is the reading above, the one a reader
/// that has processed nothing reports. This is the word this emulator's other reader of the
/// same kind uses for a pass that delivered its batch (the event-source-mapping surface of
/// `services/service-com-amazonaws-lambda-awsgirapiservice`), and it is what the reading
/// moves to when a pass of this pipe's poller has delivered its batch — so what a read of the
/// pipe says follows what its reader did rather than standing at one sentence for ever.
pub const RECORDS_PROCESSED_STATE_REASON: &str = "OK";

/// A state move the clock owes a pipe: at `due_at` its `CurrentState` becomes `to`, and
/// its `StateReason` becomes `reason` — why the pipe is in the state the move left it in.
#[derive(Debug, Clone)]
pub struct PendingTransition {
    /// The monotonic instant the move became (or becomes) due.
    pub due_at: Instant,
    /// The `PipeState` the pipe settles into.
    pub to: String,
    /// The `StateReason` the pipe carries once it has settled, if the move has one.
    pub reason: Option<String>,
}

impl PendingTransition {
    /// Whether this move lands in a state a FAILED move settles in
    /// ([`FAILED_PIPE_STATES`]): the lifecycle call that owes it was accepted but could not
    /// be completed, so nothing it would have brought up is there.
    pub fn lands_in_failure(&self) -> bool {
        FAILED_PIPE_STATES.contains(&self.to.as_str())
    }
}

/// The reading a pipe over `source` is created with, or `None` for a pipe that is created
/// with no reader of its source.
///
/// A pipe whose source is read PER SHARD is created WITH a reader of that source — which is
/// why the position such a source is read from is fixed at creation and no update shape can
/// move it — and that reader has processed no record yet, which is what the pipe reports
/// until a pass of its poller moves the reading on
/// ([`PipeRecord::reported_state_reason`]).
pub fn initial_processing_result(source: &str) -> Option<String> {
    source_is_read_per_shard(source).then(|| NO_RECORDS_PROCESSED_STATE_REASON.to_string())
}

/// Whether a source of the type `source` names is read PER SHARD, per the one table that
/// pairs a source type with its parameters ([`SourceTypeMember::per_shard`]).
pub fn source_is_read_per_shard(source: &str) -> bool {
    let source_type = source_type_of(source);
    SOURCE_TYPE_MEMBERS
        .iter()
        .any(|entry| entry.source_type == source_type && entry.per_shard)
}

/// The move owed to the clock when a lifecycle call starts a transition into `to`.
///
/// The move is one the CALLER asked for, so the state it lands in is reported as
/// [`USER_INITIATED_STATE_REASON`] — the same reason the transient state on the way there
/// already carries ([`PipeRecord::note_user_initiated`]).
pub fn pending_transition(to: &str) -> PendingTransition {
    PendingTransition {
        due_at: Instant::now() + STATE_SETTLE_DELAY,
        to: to.to_string(),
        reason: Some(USER_INITIATED_STATE_REASON.to_string()),
    }
}

/// The move owed to the clock when a lifecycle call cannot be completed: the pipe settles
/// in the terminal failure state `to` of the move that was in flight, carrying `reason` as
/// its `StateReason`.
///
/// The failure is settled rather than answered, because the call itself was accepted — the
/// state pair (`DesiredState` the caller asked for, `CurrentState` the pipe reached) plus
/// `StateReason` is where the pipe reports it.
pub fn failed_transition(to: &str, reason: String) -> PendingTransition {
    PendingTransition {
        due_at: Instant::now() + STATE_SETTLE_DELAY,
        to: to.to_string(),
        reason: Some(reason),
    }
}

/// One persisted pipe. Every member `CreatePipe` accepts is stored here and read back
/// by `DescribePipe`, so the record — not the request — is what every response is
/// computed from.
#[derive(Debug, Clone)]
pub struct PipeRecord {
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    pub desired_state: String,
    pub current_state: String,
    pub state_reason: Option<String>,
    pub source: String,
    pub source_parameters: Option<PipeSourceParameters>,
    pub enrichment: Option<String>,
    pub enrichment_parameters: Option<PipeEnrichmentParameters>,
    pub target: String,
    pub target_parameters: Option<PipeTargetParameters>,
    pub role_arn: String,
    /// Tags of this pipe, keyed by tag key. They live on the record (reachable from the
    /// pipe ARN) so the later `TagResource`/`UntagResource`/`ListTagsForResource` slice
    /// reads the same copy.
    pub tags: BTreeMap<String, String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub log_configuration: Option<PipeLogConfiguration>,
    pub kms_key_identifier: Option<String>,
    /// The move the clock owes this pipe, if any. See [`STATE_SETTLE_DELAY`].
    pub pending: Option<PendingTransition>,
    /// What the READER of this pipe's source has made of it, for a pipe that has one: the
    /// reading a read of the pipe reports as the reason it is in the state it is in
    /// ([`Self::reported_state_reason`]). A pipe over a source read per shard is created with
    /// a reader that has processed nothing ([`initial_processing_result`]); the passes its
    /// poller makes move the reading on, and a move that could not be completed leaves it
    /// with no reader at all. Nothing a request carries reaches it.
    pub processing_result: Option<String>,
    /// Where this pipe has read its source up to, for a source read SHARD BY SHARD. It is the
    /// pipe's own position and not its poller's, so a pipe whose poller ended — stopped
    /// through `DesiredState`, or a task stood back up — reads on from here rather than taking
    /// its configured `StartingPosition` up again ([`data_plane::SourcePositions`]). Nothing a
    /// request carries reaches it, and no response reports it.
    pub(crate) source_positions: data_plane::SourcePositions,
}

impl PipeRecord {
    /// Record that the state this pipe is in now is one its caller asked for: its
    /// `StateReason` becomes [`USER_INITIATED_STATE_REASON`].
    ///
    /// Every lifecycle write a REQUEST drives goes through here, so a pipe reports why it
    /// is where it is from the moment the call lands — whether it is still mid-move or
    /// already resting — and no earlier failure's reason outlives the state it described.
    pub fn note_user_initiated(&mut self) {
        self.state_reason = Some(USER_INITIATED_STATE_REASON.to_string());
    }

    /// Record what the READER of this pipe's source made of a pass over it, so a read of the
    /// pipe reports that reading rather than the lifecycle reason that put the pipe in the
    /// state it is in ([`Self::reported_state_reason`]).
    ///
    /// Only a pipe that HAS such a reader has a reading to move on: a pipe whose source is
    /// not read per shard reports the reason its own last move carries whatever its poller
    /// did with that source.
    pub fn note_processing_result(&mut self, result: &str) {
        if let Some(reading) = self.processing_result.as_mut() {
            *reading = result.to_string();
        }
    }

    /// Forget that reading: the pipe has no reader of its source any more, so it reports the
    /// reason its own last move carries. What tears a reader down is a move that could not be
    /// completed ([`Self::settle`]), which brought nothing up in the first place.
    fn forget_processing_result(&mut self) {
        self.processing_result = None;
    }

    /// Whether this pipe is mid-move towards `RUNNING`: in a transient state its caller asked
    /// to end there. The one reading of that question, so the pass the poller decides and
    /// what a read of the pipe reports cannot drift apart.
    pub fn moves_towards_running(&self) -> bool {
        matches!(
            self.current_state.as_str(),
            pipe_state::CREATING | pipe_state::STARTING | pipe_state::UPDATING
        ) && self.desired_state == requested_state::RUNNING
    }

    /// The reason this pipe reports for being in the state it is in NOW.
    ///
    /// A pipe that HAS a reader of its source reports what that reader has made of it
    /// ([`Self::processing_result`]): a pipe over a source read PER SHARD is created with
    /// one — which is why the position such a source is read from is fixed at creation and no
    /// update can move it — so from then on what the pipe says about itself is what has been
    /// processed, and the passes its poller makes are what move that reading on. Every other
    /// pipe reports the reason its own last move carries: one over a source that is not read
    /// per shard, and one whose move could not be completed, which brought no reader up at
    /// all.
    ///
    /// The reading is NOT conditioned on the pipe polling at this instant: recorded behaviour
    /// reports it for a pipe that is not reading its source then — a pipe its caller asked
    /// for a run state it is resting in, with nothing having come off the stream — and the
    /// member states the result of the reader's LAST attempt, which a later move does not
    /// undo.
    ///
    /// The ONE reading of the member, so `DescribePipe` and the summary `ListPipes` returns
    /// cannot report one pipe's reason two ways.
    pub fn reported_state_reason(&self) -> Option<String> {
        self.processing_result
            .clone()
            .or_else(|| self.state_reason.clone())
    }

    /// Put the pipe into `transient` now and owe it the move to `settled`.
    ///
    /// A move that brings the pipe UP stands its reader of its source back up where an
    /// earlier failed move tore it down; a pipe that already has one keeps the reading it
    /// has, because what that reader processed is not undone by a later move.
    pub fn begin_transition(&mut self, transient: &str, settled: &str) {
        self.current_state = transient.to_string();
        self.note_user_initiated();
        if settled == pipe_state::RUNNING && self.processing_result.is_none() {
            self.processing_result = initial_processing_result(&self.source);
        }
        self.pending = Some(pending_transition(settled));
    }

    /// Put the pipe into `transient` now and owe it the FAILURE of that move: at the same
    /// span [`begin_transition`](Self::begin_transition) uses it settles in `failed`,
    /// carrying `reason`.
    pub fn begin_failed_transition(&mut self, transient: &str, failed: &str, reason: String) {
        self.current_state = transient.to_string();
        // The transient state is still one the caller asked for; the failure's own reason
        // replaces this one when the move it describes lands.
        self.note_user_initiated();
        self.pending = Some(failed_transition(failed, reason));
    }

    /// Materialise the move the clock has ALREADY made due, if it has. A no-op while the
    /// move is still in the future, so a caller acting immediately still sees the
    /// transient state.
    ///
    /// The `StateReason` is the settled move's own: a move that failed installs the
    /// sentence saying why, and one the caller drove installs
    /// [`USER_INITIATED_STATE_REASON`], because the reason describes how the pipe came to
    /// be in the state it is in now and not how it came to be in an earlier one. A move that
    /// failed brought nothing up, so the pipe is left with no reader of its source either and
    /// the sentence saying what stopped it is what it reports
    /// ([`Self::reported_state_reason`]).
    pub fn settle(&mut self, now: Instant) {
        let settled = match &self.pending {
            Some(pending) if now >= pending.due_at => pending.clone(),
            _ => return,
        };
        if settled.lands_in_failure() {
            self.forget_processing_result();
        }
        self.current_state = settled.to;
        self.state_reason = settled.reason;
        self.pending = None;
    }

    /// The transient state this pipe is in, or `None` when it is resting in a settled
    /// one. Call [`ComAmazonawsPipesPipesState::settle_due_transitions`] first, so a move
    /// the clock has already made due is not mistaken for one still in flight.
    pub fn transient_state(&self) -> Option<&str> {
        TRANSIENT_PIPE_STATES
            .iter()
            .find(|state| **state == self.current_state)
            .copied()
    }

    /// Whether this pipe RESTS in `RUNNING`, which is the one state its data plane reads
    /// its source in ([`data_plane`]). Call
    /// [`ComAmazonawsPipesPipesState::settle_due_transitions`] first, so a pipe the clock
    /// has already moved into `RUNNING` is seen as the running pipe it became.
    ///
    /// The one place that question is answered, so the pass the poller decides and the
    /// gate each of its source reads is taken under cannot drift apart.
    pub fn rests_in_running(&self) -> bool {
        self.current_state == pipe_state::RUNNING
    }

    /// The source type this pipe reads from, as the token this service names a source by.
    ///
    /// It is resolved from the pipe's `Source`, which is fixed when the pipe is created
    /// (no update shape carries a `Source`), through the one reading of that token
    /// ([`source_type_of`]).
    pub fn source_type(&self) -> String {
        source_type_of(&self.source)
    }

    /// This record as the `Pipe` summary `ListPipes` returns.
    pub fn summary(&self) -> Pipe {
        Pipe {
            name: Some(self.name.clone()),
            arn: Some(self.arn.clone()),
            desired_state: Some(self.desired_state.clone()),
            current_state: Some(self.current_state.clone()),
            state_reason: self.reported_state_reason(),
            creation_time: Some(timestamp(self.creation_time)),
            last_modified_time: Some(timestamp(self.last_modified_time)),
            source: Some(self.source.clone()),
            target: Some(self.target.clone()),
            enrichment: self.enrichment.clone(),
        }
    }

    /// The pipe's SOURCE configuration as a read of the pipe reports it: what the pipe
    /// actually polls its source with.
    ///
    /// Two things make the reported configuration more than the stored one. The container
    /// is always there — a read reports the pipe's configuration, not a record of which
    /// members its create request happened to mention, and `PipeSourceParameters` holds
    /// only optional members, so the empty one is a legal value of the shape. And where the
    /// service supplies a value the request left out, the read reports the value IN FORCE:
    /// the `BatchSize` the pipe polls its source with when its parameters name none, which is
    /// the service's default bounded by what the pipe's TARGET takes in one delivery
    /// ([`effective_batch_size`]), onto the member the pipe's own source type carries it at
    /// ([`SOURCE_TYPE_MEMBERS`]).
    pub fn reported_source_parameters(&self) -> PipeSourceParameters {
        let mut reported = self.source_parameters.clone().unwrap_or_default();
        let source_type = self.source_type();
        let in_force = effective_batch_size(&self.target);
        for entry in SOURCE_TYPE_MEMBERS
            .iter()
            .filter(|entry| entry.source_type == source_type)
        {
            (entry.report_effective_batch_size)(&mut reported, in_force);
        }
        reported
    }

    /// The pipe's ENRICHMENT configuration as a read reports it: the stored one, or the
    /// empty shape for a pipe configured without enrichment parameters. The container rule
    /// of [`Self::reported_source_parameters`].
    pub fn reported_enrichment_parameters(&self) -> PipeEnrichmentParameters {
        self.enrichment_parameters.clone().unwrap_or_default()
    }

    /// The pipe's TARGET configuration as a read reports it: the stored one, or the empty
    /// shape for a pipe configured without target parameters. The container rule of
    /// [`Self::reported_source_parameters`].
    pub fn reported_target_parameters(&self) -> PipeTargetParameters {
        self.target_parameters.clone().unwrap_or_default()
    }

    /// The stored tags as the map every read ALWAYS reports, empty when the pipe carries no
    /// tag.
    ///
    /// The container rule of [`Self::reported_source_parameters`] again:
    /// `ListTagsForResource` and `DescribePipe` answer with their tag member present for a
    /// pipe with no tags, so a caller can read it without first asking whether it is there.
    /// `TagMap`'s `@length(min: 1)` bounds what a request may SEND, which is what the
    /// boundary validator enforces it on.
    pub fn tags_reported(&self) -> std::collections::HashMap<String, String> {
        self.tags
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }
}

/// Per-service state for com-amazonaws-pipes-pipes. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsPipesPipesState {
    /// Every pipe this account holds, keyed by name. A `BTreeMap` so `ListPipes` and its
    /// `NextToken` paging enumerate in a single deterministic order.
    pub pipes: BTreeMap<String, PipeRecord>,
    /// The pipes a data-plane poller is currently running for, by name. One poller per
    /// pipe: a pipe is polled once however many lifecycle calls asked it to run (see
    /// [`data_plane`]).
    pollers: BTreeSet<String>,
    /// Whether the one task that keeps every pipe of this store polled is running
    /// ([`data_plane::supervisor`]).
    supervising: bool,
}

impl ComAmazonawsPipesPipesState {
    /// The stored pipe whose ARN is `arn`, if this account holds one.
    ///
    /// The tagging operations address a pipe by its `PipeArn` rather than by name, so the
    /// lookup is over the ARN each record minted at create time. A pipe that was never
    /// created — or that `DeletePipe` has removed — is simply absent here, which is the
    /// 404 those operations model.
    pub fn pipe_by_arn(&self, arn: &str) -> Option<&PipeRecord> {
        self.pipes.values().find(|pipe| pipe.arn == arn)
    }

    /// [`Self::pipe_by_arn`] for the operations that write the record's tags.
    pub fn pipe_by_arn_mut(&mut self, arn: &str) -> Option<&mut PipeRecord> {
        self.pipes.values_mut().find(|pipe| pipe.arn == arn)
    }

    /// Claim the one data-plane poller of the pipe named `pipe`, answering whether this
    /// caller is the one that got it. `false` means a poller is already running for that
    /// pipe, so the caller starts none.
    pub fn claim_poller(&mut self, pipe: &str) -> bool {
        self.pollers.insert(pipe.to_string())
    }

    /// Release the claim of [`Self::claim_poller`], so a later lifecycle call can start a
    /// poller for this pipe again. Called by the poller itself as it ends.
    pub fn release_poller(&mut self, pipe: &str) {
        self.pollers.remove(pipe);
    }

    /// The pipes whose OWN STATE says they are polling and that no poller is running for.
    ///
    /// A pipe polls its source because of the state it is in — it rests in `RUNNING`, or it
    /// is on its way there — and not because of which call last touched it, so a pipe in one
    /// of those states with no poller is a pipe that is not doing what a client reading it is
    /// told it does. This is the question the one supervisor of this store asks
    /// ([`data_plane::supervisor`]), which is what makes a poller that ended — on a
    /// configuration one pass could not resolve, or because its task was given up on —
    /// something the service recovers from rather than a pipe that is inert for good.
    ///
    /// Bounded by [`MAX_PIPES`], like every other walk over this store.
    pub fn pipes_needing_a_poller(&self) -> Vec<String> {
        self.pipes
            .values()
            .filter(|pipe| pipe.rests_in_running() || pipe.moves_towards_running())
            .map(|pipe| pipe.name.clone())
            .filter(|name| !self.pollers.contains(name))
            .collect()
    }

    /// Claim the one supervisor of this store, answering whether this caller got it.
    /// `false` means one is already running, so the caller starts none.
    pub fn claim_supervisor(&mut self) -> bool {
        !::std::mem::replace(&mut self.supervising, true)
    }

    /// Release the claim of [`Self::claim_supervisor`], so a later lifecycle call starts a
    /// supervisor again. Called by the supervisor itself as it ends.
    pub fn release_supervisor(&mut self) {
        self.supervising = false;
    }

    /// Apply every state move the clock has already made due. Call this after locking,
    /// before reading any pipe's `CurrentState`: it writes only what was owed at this
    /// instant even if nobody had called, so a reporting operation may do it too.
    pub fn settle_due_transitions(&mut self) {
        let now = Instant::now();
        for pipe in self.pipes.values_mut() {
            pipe.settle(now);
        }
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsPipesPipesState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsPipesPipesState>)
}

/// The region this request is signed for, for the ARNs a handler mints.
///
/// Read from the SigV4 credential scope of the `Authorization` header (the same scope
/// the router already routes on); an unsigned request falls back to [`DEFAULT_REGION`].
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN of the pipe named `name`: `arn:aws:pipes:<region>:<account>:pipe/<name>`.
pub fn pipe_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn("pipes", region, &format!("pipe/{name}"))
}

/// Where the `Name` label sits among the path segments of every URI that addresses ONE pipe:
/// `/v1/pipes/{Name}` and `/v1/pipes/{Name}/start`, so the third segment either way
/// (`smithy_query(query="digest")`).
const PIPE_NAME_SEGMENT: usize = 2;

/// The pipe name a refusal ECHOES: the `Name` as the request URI spelled it, before the
/// codec that built the input resolved its percent escapes.
///
/// Recorded behaviour of the name-addressed operations: the not-found sentence quotes the
/// label the request carried, so a name carrying a character a client percent-encodes is
/// reported with that escape rather than with the character it stands for. Every name a pipe
/// can actually HOLD is made only of characters no client escapes (`PipeName`'s pattern), so
/// the two readings differ only for a name no pipe can carry — which is exactly the name
/// these operations report absent. Falls back to the value the codec built for a path with
/// no such segment.
pub fn addressed_pipe_name(parts: &::http::request::Parts, built: &str) -> String {
    ::service_common::nth_path_segment(parts.uri.path(), PIPE_NAME_SEGMENT)
        .map(str::to_string)
        .unwrap_or_else(|| built.to_string())
}

/// A stored instant as the modelled `Timestamp`, at the granularity this service REPORTS
/// one: whole seconds.
///
/// The members this projects onto — `CreationTime` and `LastModifiedTime`, on the record
/// every lifecycle call answers with, on the read of one pipe and on the `ListPipes` summary
/// — target `com.amazonaws.pipes#Timestamp`, which carries no `@timestampFormat`, so under
/// this model's `restJson1` protocol they go on the wire as epoch-seconds numbers, and the
/// recorded answers of this service state them with no sub-second remainder.
///
/// The STORED instant keeps the precision the host clock gave it — it is what this service's
/// own spans and ordering are computed from — and the remainder is dropped HERE, at the one
/// projection every reported pipe timestamp passes through, so no read can report a
/// granularity the service does not report.
pub fn timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX));
    ::aws_smithy_types::DateTime::from_secs(seconds)
}

/// Encode the exclusive start key of the next `ListPipes` page as an opaque `NextToken`.
///
/// Hex rather than the bare name: `NextToken` is an opaque continuation token to its
/// caller, who must pass it back unchanged rather than build one. What a token is bound to
/// — the position AND the filter arguments of the walk it resumes — is
/// [`listing_page`]'s, the one reading of a pipes page token.
pub use listing_page::{mint as encode_next_token, read as read_next_token};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        MQBrokerAccessCredentials, PipeSourceActiveMQBrokerParameters,
        PipeSourceDynamoDBStreamParameters, PipeSourceKinesisStreamParameters,
        PipeSourceManagedStreamingKafkaParameters, PipeSourceRabbitMQBrokerParameters,
        PipeSourceSelfManagedKafkaParameters, PipeSourceSqsQueueParameters,
    };

    /// The `BatchSize` a read of a pipe reports where its configuration names none, written
    /// out here rather than read off [`DEFAULT_BATCH_SIZE`], so a row fails if the number
    /// this service reports changes: ten records per batch for a pipe whose target is handed
    /// a whole batch.
    const IN_FORCE: i32 = 10;

    /// The same for a pipe whose TARGET is delivered one event per invocation
    /// ([`SINGLE_RECORD_BATCH_SIZE`]), written out for the same reason: one record per batch.
    const IN_FORCE_FOR_A_SINGLE_RECORD_TARGET: i32 = 1;

    /// Sizes a configuration can NAME: both published bounds of every `BatchSize` member
    /// (`@range(min: 1, max: 10000)` on the `LimitMax10000` shape each of them targets), the
    /// number a read fills an absent member with ([`IN_FORCE`]) and two of the sizes between —
    /// one of them under it and the per-shard threshold ([`DEFAULT_STREAM_BATCH_SIZE`]).
    const SUPPLIED: &[i32] = &[1, 5, IN_FORCE, DEFAULT_STREAM_BATCH_SIZE, 10_000];

    /// A `Source` whose ARN resolves to the source type `source_type`
    /// ([`source_type_of`]) — only the ARN's vendor decides that — or the one non-ARN form
    /// the self-managed Kafka source takes.
    fn source_of(source_type: &str) -> String {
        if source_type == SELF_MANAGED_KAFKA {
            return format!("{SELF_MANAGED_KAFKA_SCHEME}broker.example:9092");
        }
        format!("arn:aws:{source_type}:us-west-2:000000000000:source")
    }

    /// The `SourceParameters` of a source configured through `member`, carrying `batch_size`
    /// (absent where `None`) beside the members that type's own shape requires.
    fn parameters_of(member: &str, batch_size: Option<i32>) -> PipeSourceParameters {
        let credentials = || {
            MQBrokerAccessCredentials::BasicAuth(
                "arn:aws:secretsmanager:us-west-2:000000000000:secret:broker".to_string(),
            )
        };
        let mut parameters = PipeSourceParameters::default();
        match member {
            "KinesisStreamParameters" => {
                parameters.kinesis_stream_parameters = Some(PipeSourceKinesisStreamParameters {
                    batch_size,
                    starting_position: "LATEST".to_string(),
                    ..Default::default()
                });
            }
            "DynamoDBStreamParameters" => {
                parameters.dynamo_db_stream_parameters =
                    Some(PipeSourceDynamoDBStreamParameters {
                        batch_size,
                        starting_position: "LATEST".to_string(),
                        ..Default::default()
                    });
            }
            "SqsQueueParameters" => {
                parameters.sqs_queue_parameters = Some(PipeSourceSqsQueueParameters {
                    batch_size,
                    maximum_batching_window_in_seconds: None,
                });
            }
            "ActiveMQBrokerParameters" => {
                parameters.active_mq_broker_parameters = Some(PipeSourceActiveMQBrokerParameters {
                    credentials: credentials(),
                    queue_name: "orders".to_string(),
                    batch_size,
                    maximum_batching_window_in_seconds: None,
                });
            }
            "RabbitMQBrokerParameters" => {
                parameters.rabbit_mq_broker_parameters = Some(PipeSourceRabbitMQBrokerParameters {
                    credentials: credentials(),
                    queue_name: "orders".to_string(),
                    virtual_host: None,
                    batch_size,
                    maximum_batching_window_in_seconds: None,
                });
            }
            "ManagedStreamingKafkaParameters" => {
                parameters.managed_streaming_kafka_parameters =
                    Some(PipeSourceManagedStreamingKafkaParameters {
                        topic_name: "orders".to_string(),
                        batch_size,
                        ..Default::default()
                    });
            }
            "SelfManagedKafkaParameters" => {
                parameters.self_managed_kafka_parameters =
                    Some(PipeSourceSelfManagedKafkaParameters {
                        topic_name: "orders".to_string(),
                        batch_size,
                        ..Default::default()
                    });
            }
            other => panic!("the source type member {other:?} is configured by no parameters here"),
        }
        parameters
    }

    /// A stored pipe over `source` configured with `source_parameters`, delivering to
    /// `target` and resting stopped: a read reports its configuration whatever run state it
    /// is in.
    fn pipe_to(
        source: &str,
        source_parameters: Option<PipeSourceParameters>,
        target: &str,
    ) -> PipeRecord {
        let now = SystemTime::now();
        PipeRecord {
            arn: pipe_arn(DEFAULT_REGION, "reported"),
            name: "reported".to_string(),
            description: None,
            desired_state: requested_state::STOPPED.to_string(),
            current_state: pipe_state::STOPPED.to_string(),
            state_reason: None,
            source: source.to_string(),
            source_parameters,
            enrichment: None,
            enrichment_parameters: None,
            target: target.to_string(),
            target_parameters: None,
            role_arn: "arn:aws:iam::000000000000:role/pipes-role".to_string(),
            tags: BTreeMap::new(),
            creation_time: now,
            last_modified_time: now,
            log_configuration: None,
            kms_key_identifier: None,
            pending: None,
            processing_result: None,
            source_positions: Default::default(),
        }
    }

    /// [`pipe_to`] for a pipe whose target is handed a WHOLE BATCH per delivery (a Lambda
    /// function), which is the half of the rule the rows about the source are not about.
    fn pipe(source: &str, source_parameters: Option<PipeSourceParameters>) -> PipeRecord {
        pipe_to(
            source,
            source_parameters,
            "arn:aws:lambda:us-west-2:000000000000:function:handler",
        )
    }

    /// A `Target` of each kind of pipe target, paired with the records that kind takes in ONE
    /// delivery: one for a target built from a single event ([`SINGLE_RECORD_TARGETS`]), the
    /// whole batch for every other.
    ///
    /// Source: the kinds `PipeTargetParameters` configures ([`TARGET_TYPE_MEMBERS`]), each
    /// named by an ARN of the vendor such a target is addressed by, including kinds no
    /// recording of this service covers.
    const TARGETS: &[(&str, i32)] = &[
        (
            "arn:aws:lambda:us-west-2:000000000000:function:handler",
            IN_FORCE,
        ),
        (
            "arn:aws:states:us-west-2:000000000000:stateMachine:orders",
            IN_FORCE,
        ),
        ("arn:aws:sqs:us-west-2:000000000000:orders", IN_FORCE),
        (
            "arn:aws:events:us-west-2:000000000000:event-bus/orders",
            IN_FORCE,
        ),
        ("arn:aws:sns:us-west-2:000000000000:orders", IN_FORCE),
        (
            "arn:aws:kinesis:us-west-2:000000000000:stream/orders",
            IN_FORCE,
        ),
        (
            "arn:aws:firehose:us-west-2:000000000000:deliverystream/orders",
            IN_FORCE,
        ),
        (
            "arn:aws:logs:us-west-2:000000000000:log-group:orders",
            IN_FORCE,
        ),
        (
            "arn:aws:ecs:us-west-2:000000000000:cluster/orders",
            IN_FORCE_FOR_A_SINGLE_RECORD_TARGET,
        ),
        (
            "arn:aws:batch:us-west-2:000000000000:job-queue/orders",
            IN_FORCE_FOR_A_SINGLE_RECORD_TARGET,
        ),
        (
            "arn:aws:sagemaker:us-west-2:000000000000:pipeline/orders",
            IN_FORCE_FOR_A_SINGLE_RECORD_TARGET,
        ),
        (
            "arn:aws:timestream:us-west-2:000000000000:database/orders/table/events",
            IN_FORCE_FOR_A_SINGLE_RECORD_TARGET,
        ),
        (
            "arn:aws:redshift:us-west-2:000000000000:cluster:orders",
            IN_FORCE_FOR_A_SINGLE_RECORD_TARGET,
        ),
        (
            "arn:aws:redshift-serverless:us-west-2:000000000000:workgroup/orders",
            IN_FORCE_FOR_A_SINGLE_RECORD_TARGET,
        ),
    ];

    /// RULE: a `BatchSize` a configuration NAMES is reported exactly as it was written, for
    /// every kind of source and every kind of target — the number in force is filled into an
    /// absent member and never replaces a supplied one.
    ///
    /// The rows span every member of `PipeSourceParameters` that configures a source type
    /// ([`SOURCE_TYPE_MEMBERS`]) crossed with [`SUPPLIED`], so both published bounds, the
    /// fill-in number itself and the per-shard threshold are each read back, and each kind of
    /// target ([`TARGETS`]) — including the ones that take ONE record per delivery, whose
    /// pipes still report the size their configuration asked for.
    #[test]
    fn a_supplied_batch_size_is_reported_unchanged_for_every_source_type() {
        for entry in SOURCE_TYPE_MEMBERS {
            for supplied in SUPPLIED {
                for (target, _) in TARGETS {
                    let case = format!("{}-at-{supplied}-to-{target}", entry.member);
                    let reported = pipe_to(
                        &source_of(entry.source_type),
                        Some(parameters_of(entry.member, Some(*supplied))),
                        target,
                    )
                    .reported_source_parameters();
                    let reported = configured_batch_size(&reported);
                    assert_eq!(
                        reported,
                        Some(*supplied),
                        "case {case:?}: a read reports the BatchSize the configuration names, \
                         expected {supplied:?}, got {reported:?}"
                    );
                }
            }
        }
    }

    /// RULE: where a configuration names no `BatchSize`, a read reports the value the service
    /// has IN FORCE for that pipe — its own default bounded by the records the pipe's TARGET
    /// takes in one delivery — and never a number derived from the request.
    #[test]
    fn an_absent_batch_size_is_reported_as_the_one_value_in_force() {
        // (case, the source type, the configuration as stored, the BatchSize a read reports)
        let rows: Vec<(&str, &str, Option<PipeSourceParameters>, i32)> = vec![
            // A queue source needs no parameters at all, so a pipe can be stored with none:
            // the read still reports what the pipe polls the queue with.
            ("queue-without-any-source-parameters", PIPES_SERVICE_SQS, None, IN_FORCE),
            (
                "queue-with-a-window-and-no-batch-size",
                PIPES_SERVICE_SQS,
                Some(PipeSourceParameters {
                    sqs_queue_parameters: Some(PipeSourceSqsQueueParameters {
                        batch_size: None,
                        maximum_batching_window_in_seconds: Some(30),
                    }),
                    ..Default::default()
                }),
                IN_FORCE,
            ),
            (
                "kinesis-stream-without-a-batch-size",
                "kinesis",
                Some(parameters_of("KinesisStreamParameters", None)),
                IN_FORCE,
            ),
            (
                "dynamodb-stream-without-a-batch-size",
                "dynamodb",
                Some(parameters_of("DynamoDBStreamParameters", None)),
                IN_FORCE,
            ),
        ];

        for (case, source_type, configured, expected) in rows {
            let reported = pipe(&source_of(source_type), configured).reported_source_parameters();
            let reported = configured_batch_size(&reported);
            assert_eq!(
                reported,
                Some(expected),
                "case {case:?}: a read reports the BatchSize in force, expected \
                 {expected:?}, got {reported:?}"
            );
        }

        // The same holds for every source type the table names crossed with every kind of
        // target, including the ones no recording covers: a member left unnamed reads back as
        // the number in force for that PIPE — one record for a target each delivery hands a
        // single event to, the service's default for a target handed the batch — or as nothing
        // at all, never as a size of some other choosing.
        for entry in SOURCE_TYPE_MEMBERS {
            for (target, expected) in TARGETS {
                let reported = pipe_to(
                    &source_of(entry.source_type),
                    Some(parameters_of(entry.member, None)),
                    target,
                )
                .reported_source_parameters();
                let reported = configured_batch_size(&reported);
                assert!(
                    reported.is_none_or(|size| size == *expected),
                    "case {:?} to {target:?}: an absent BatchSize reads back as the value in \
                     force ({expected}) or as nothing, got {reported:?}",
                    entry.member
                );
            }
        }
    }

    /// Both published bounds of `TagKey`, in the order and the wording request validation
    /// states them in. Source: the `TagKey` shape's `@length(min: 1, max: 128)`
    /// (`smithy_query(query="shape",shape="TagKey")`), spelled out here rather than read off
    /// [`length_requirements`] so the expectation is not built the way the service builds it.
    const KEY_BOUNDS: &str = "[Member must have length less than or equal to 128, \
                              Member must have length greater than or equal to 1]";

    /// The same for `TagValue` (`@length(min: 0, max: 256)`).
    const VALUE_BOUNDS: &str = "[Member must have length less than or equal to 256, \
                                Member must have length greater than or equal to 0]";

    /// Whether `message` is a JSON document a client parses rather than a sentence it reads.
    fn is_a_json_document(message: &str) -> bool {
        ::serde_json::from_str::<::serde_json::Value>(message).is_ok_and(|parsed| parsed.is_object())
    }

    /// RULE: the `message` of a refused tag IS the request-validation report as prose — the
    /// sentence alone, quoting the value and the member name with the plain apostrophes it
    /// states them with — whichever member the report names, and every rule no constraint
    /// expresses states its documented sentence the same bare way. No layer frames a report
    /// in a document of its own.
    ///
    /// The rows span what the rule generalises over: which member the report names
    /// (the merged tags, the keys named for removal, the model's own), which collection's
    /// bound was broken (a map's keys, a map's values, a list's members), which rule was
    /// broken (a published `@length`, the reserved key prefix, the documented character
    /// set), and whether the echoed value carries the characters a JSON string cannot hold
    /// literally — the one input a framing of its own would escape.
    #[test]
    fn a_tag_report_is_the_sentence_whichever_layer_worded_it() {
        // A key of exactly the two characters a JSON string must escape, and the value of
        // the merged-tags member as a report echoes it.
        let quoting_key = "\\\"";
        let quoting_shown = format!("{{{quoting_key}=v}}");

        // (the case, the whole message the refusal carries, the report it must hand on).
        let rows: Vec<(&str, String, String)> = vec![
            (
                "a-merged-key-past-its-bound",
                tag_refusal(ADDED_TAGS_MEMBER, TagViolation::KeyLength, "{kk=v}"),
                format!(
                    "1 validation error detected: Value '{{kk=v}}' at 'addedTags' failed to \
                     satisfy constraint: Map keys must satisfy constraint: {KEY_BOUNDS}"
                ),
            ),
            (
                "a-merged-key-of-the-characters-a-json-string-escapes",
                tag_refusal(ADDED_TAGS_MEMBER, TagViolation::KeyLength, &quoting_shown),
                format!(
                    "1 validation error detected: Value '{quoting_shown}' at 'addedTags' \
                     failed to satisfy constraint: Map keys must satisfy constraint: \
                     {KEY_BOUNDS}"
                ),
            ),
            (
                "a-merged-value-past-its-bound",
                tag_refusal(ADDED_TAGS_MEMBER, TagViolation::ValueLength, "{env=vv}"),
                format!(
                    "1 validation error detected: Value '{{env=vv}}' at 'addedTags' failed \
                     to satisfy constraint: Map value must satisfy constraint: {VALUE_BOUNDS}"
                ),
            ),
            (
                "a-key-named-for-removal-past-its-bound",
                tag_key_refusal(REMOVED_TAG_KEYS_MEMBER, "kk"),
                format!(
                    "1 validation error detected: Value '[kk]' at 'removedTagKeys' failed to \
                     satisfy constraint: Member must satisfy constraint: {KEY_BOUNDS}"
                ),
            ),
            (
                "a-key-named-for-removal-of-the-characters-a-json-string-escapes",
                tag_key_refusal(REMOVED_TAG_KEYS_MEMBER, quoting_key),
                format!(
                    "1 validation error detected: Value '[{quoting_key}]' at \
                     'removedTagKeys' failed to satisfy constraint: Member must satisfy \
                     constraint: {KEY_BOUNDS}"
                ),
            ),
            (
                "a-created-key-past-its-bound",
                tag_refusal(ADDED_TAGS_MEMBER, TagViolation::KeyLength, "{team=core}"),
                format!(
                    "1 validation error detected: Value '{{team=core}}' at 'addedTags' failed \
                     to satisfy constraint: Map keys must satisfy constraint: {KEY_BOUNDS}"
                ),
            ),
            (
                "a-created-value-past-its-bound",
                tag_refusal(ADDED_TAGS_MEMBER, TagViolation::ValueLength, "{owner=ops}"),
                format!(
                    "1 validation error detected: Value '{{owner=ops}}' at 'addedTags' failed \
                     to satisfy constraint: Map value must satisfy constraint: {VALUE_BOUNDS}"
                ),
            ),
            (
                "a-merged-key-in-the-reserved-namespace",
                tag_refusal(
                    ADDED_TAGS_MEMBER,
                    TagViolation::ReservedKeyPrefix,
                    "{aws:owner=v}",
                ),
                RESERVED_TAG_KEY_PREFIX_MESSAGE.to_string(),
            ),
            (
                "a-merged-key-outside-the-character-set",
                tag_refusal(ADDED_TAGS_MEMBER, TagViolation::CharacterSet, "{env|prod=v}"),
                TAG_CHARACTER_SET_MESSAGE.to_string(),
            ),
        ];

        for (case, message, report) in rows {
            // The whole message is the report, with nothing framing it: a client reads the
            // diagnosis out of `Error.Message` with one parse of the error body and no
            // second one.
            assert_eq!(
                message, report,
                "case {case:?}: expected the sentence alone, got {message:?}"
            );
            assert!(
                !is_a_json_document(&message),
                "case {case:?}: expected prose rather than a document, got {message:?}"
            );
            // The apostrophes the report quotes a value and a member name with stand plain:
            // nothing quoted them in turn on the way out.
            assert!(
                !message.contains("\\'"),
                "case {case:?}: expected plain apostrophes, got {message:?}"
            );
        }
    }
}
