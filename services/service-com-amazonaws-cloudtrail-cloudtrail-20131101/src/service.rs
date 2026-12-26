// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-cloudtrail-cloudtrail-20131101` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. EDITED HERE: the framework's
//!   default (the request's resolved route key equals this service's signing name),
//!   plus a request whose `X-Amz-Target` names this service, which the framework's
//!   routing-key fallback misreads for this service's dotted target prefix.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself. THIS service
//!   does: its `X-Amz-Target` prefix is the fully qualified Coral service name
//!   (`com.amazonaws.cloudtrail.v20131101.CloudTrail_20131101`), so the operation is
//!   the segment after the LAST dot of the target rather than after the first. The
//!   operation that segment names is served through [`InModelledEnvelope`] when its
//!   input carries a tag list, so a tag outside its modelled length is refused in
//!   this service's own error shape rather than in the framework's envelope.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. EDITED HERE: a tag key or value outside its modelled
//!   length is `InvalidTagParameterException`; a value inside an event selector outside
//!   its modelled constraint is `InvalidEventSelectorsException`, the error the model
//!   declares for that case; and every other input-constraint refusal is the
//!   `ValidationException` envelope with the violated bound stated WITHOUT echoing the
//!   offending value, which the framework's own clause renderer cannot do. See the
//!   inline notes on that method.
//!   That seam carries only a code and a message, not a SHAPE, so a refusal leaving
//!   through it still carries its prose in the framework's pre-dispatch envelope, whose
//!   key is a lowercase `message`; CloudTrail's error shapes carry `Message`. Every
//!   operation whose input carries a tag list is therefore ALSO served through
//!   [`InModelledEnvelope`] below, which states the tag refusal in the modelled
//!   `InvalidTagParameterException` shape — see `override_operation`.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

pub mod authorization;
pub mod management_events;
mod whole_value_patterns;

/// The gap the class this service's validator applies to an opaque member closes, pinned on
/// this model's own expression (as [`rpc_target`] pins the target rule's answers for this
/// service's own shape name).
#[cfg(test)]
mod modelled_patterns;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::audited_operation::AuditedDefinition;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation,
    OperationContext, Refusal, Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The error code this service refuses a tag outside its modelled length with: the
/// shape `com.amazonaws.cloudtrail#InvalidTagParameterException`, "thrown when the
/// specified tag key or values are not valid"
/// (`smithy_query(query="shape", shape="InvalidTagParameterException")`).
const INVALID_TAG_PARAMETER_EXCEPTION: &str = "InvalidTagParameterException";

/// The HTTP status that shape's `@httpError` declares.
const INVALID_TAG_PARAMETER_EXCEPTION_STATUS: u16 = 400;

/// The error code this service refuses a `MaxResults` outside its modelled range
/// with: the shape `com.amazonaws.cloudtrail#InvalidMaxResultsException`, "thrown if
/// the limit specified is not valid"
/// (`smithy_query(query="shape", shape="InvalidMaxResultsException")`).
const INVALID_MAX_RESULTS_EXCEPTION: &str = "InvalidMaxResultsException";

/// The HTTP status that shape's `@httpError` declares.
const INVALID_MAX_RESULTS_EXCEPTION_STATUS: u16 = 400;

/// The member path of `LookupEventsRequest$EventCategory`, as the framework spells a
/// member path (lowerCamel, dotted from the request's root). The match is on the WHOLE
/// path, not its last segment: `AggregationConfiguration` carries an `EventCategory`
/// member too, and that one belongs to another operation's refusal.
const EVENT_CATEGORY_PATH: &str = "eventCategory";

/// The member path prefix of `LookupEventsRequest$LookupAttributes` — the list, its
/// elements and their members, which no other request shape carries.
const LOOKUP_ATTRIBUTES_PATH: &str = "lookupAttributes";

/// The wire error code of the modelled `InvalidEventCategoryException`: "Occurs if an
/// event category that is not valid is specified as a value of EventCategory."
const INVALID_EVENT_CATEGORY_CODE: &str = "InvalidEventCategoryException";

/// The HTTP status that shape's `@httpError` declares.
const INVALID_EVENT_CATEGORY_STATUS: u16 = 400;

/// The wire error code of the modelled `InvalidLookupAttributesException`: "Occurs when
/// a lookup attribute is specified that is not valid."
const INVALID_LOOKUP_ATTRIBUTES_CODE: &str = "InvalidLookupAttributesException";

/// The HTTP status that shape's `@httpError` declares.
const INVALID_LOOKUP_ATTRIBUTES_STATUS: u16 = 400;

/// The target rule in isolation, as THIS service's prefix forms exercise it: which
/// operation an `X-Amz-Target` names, over the prefix forms a client can write.
///
/// The rule itself lives in `service_common::rpc_target`, which states it once for every
/// service whose published prefix carries dots; this table pins the answers for this
/// service's own shape name, and the wire behaviour they produce is asserted end-to-end
/// in `tests/all/target_prefix_dispatch.rs`.
#[cfg(test)]
mod rpc_target;

/// The error code this service answers an input-constraint violation with. It is also
/// the code the framework would have chosen, restated here because `override_refusal`
/// replaces the code and the message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Render one violation the way CloudTrail states it: the member path and the requirement
/// it failed, and NOTHING of the value that was rejected.
///
/// That holds for every class the corpus records an answer for, which is why it is the one
/// rendering here rather than a list of classes:
///
/// * a member the shape requires and the request left out names no value at all — the
///   recorded answer to an `UpdateTrail` carrying no `Name` is `1 validation error
///   detected: Value at 'name' failed to satisfy constraint: Member must not be null`,
///   where the framework's own clause writes the literal token `null` in the value slot;
/// * a violated `@pattern` states the expression this service PUBLISHES for the member's
///   shape ([`quoted_pattern`]) — the recorded answer to a `ResourceArn` outside its
///   pattern is `1 validation error detected: Value at 'resourceArn' failed to satisfy
///   constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9._/\-:]+$`,
///   stating that one as the model writes it, while the recorded answer to a
///   `DelegatedAdminAccountId` outside the `AccountId` expression states it without the
///   whole-value pair the model wrote around it (`… regular expression pattern: \d+` for a
///   model text of `^\d+$`);
/// * a violated `@range` states the bound it broke — the recorded answer to an
///   `UpdateEventDataStore` `RetentionPeriod` above the modelled maximum is `1
///   validation error detected: Value at 'retentionPeriod' failed to satisfy constraint:
///   Member must have value less than or equal to 3653`;
/// * a value outside an enumerated type's value set states the values that type admits,
///   SORTED (`service_common::validation_message::in_sorted_enum_order`) — the recorded
///   answer to a `ListInsightsData` `DataType` outside its enum is `1 validation error
///   detected: Value at 'dataType' failed to satisfy constraint: Member must satisfy enum
///   value set: [InsightsEvents]`, and the recorded answer to a `PutEventConfiguration`
///   `MaxEventSize` outside its enum states `[Large, Standard]` where the model declares
///   that type `Standard, Large`. An enum violation INSIDE an event
///   selector never reaches here: [`invalid_event_selectors`] is read first and answers
///   it in the error that model declares.
/// * a value outside a `@length` bound states that bound, whether the value is a COLLECTION
///   (the recorded answer to a `PutEventConfiguration` carrying a second
///   `AggregationConfigurations` entry is `1 validation error detected: Value at
///   'aggregationConfigurations' failed to satisfy constraint: Member must have length less
///   than or equal to 1`) or a SCALAR (the recorded answer to a `ListChannels` `NextToken`
///   below the modelled minimum is `1 validation error detected: Value at 'nextToken' failed
///   to satisfy constraint: Member must have length greater than or equal to 4`, and the
///   recorded answer to a `ListInsightsMetricData` `EventSource` above the modelled maximum
///   states `Value at 'eventSource'` the same way).
/// * a constraint one of a MAP's VALUES broke is stated at the MAP MEMBER, carrying the
///   value shape's WHOLE declared constraint set rather than the one bound the entry broke
///   ([`map_value_clause`]) — the recorded answer to a `ListInsightsData` `Dimensions`
///   entry whose value is past its maximum is `1 validation error detected: Value at
///   'dimensions' failed to satisfy constraint: Map value must satisfy constraint: [Member
///   must have length less than or equal to 2000, Member must have length greater than or
///   equal to 1]`, which names the map and not the entry's key.
///
/// The clause itself is the FRAMEWORK's own with its value half dropped
/// (`service_common::validation_message::valueless_clause`), so the requirement, the member
/// path and the punctuation around them stay single-homed in the framework and the sentence
/// cannot drift from the model. A clause the framework words in a form that drop does not
/// recognise keeps the framework's own sentence, which is better than a guess.
///
/// Why the shared `override_refusal` body does not serve this service, which is what the
/// thin wrapper below costs and what would retire it:
/// `service_common::validation_message::aws_validation_refusal` KEEPS the rejected value,
/// which no CloudTrail recorded answer does. A service whose recorded answer differs on
/// that count cannot call it.
fn clause(violation: &Violation) -> String {
    let stated = as_stated(violation);
    map_value_clause(&stated.path)
        .or_else(|| ::service_common::validation_message::valueless_clause(&stated))
        .unwrap_or_else(|| stated.message())
}

/// The expressions this service publishes WITHOUT the whole-value `^`…`$` pair the model
/// wrote around them: the reference data
/// `service_common::validation::unanchored_where_published` reads, keyed by the EXPRESSION,
/// since what an API publishes belongs to the shape and so holds for every member targeting
/// it.
///
/// One API can publish both forms, and this one does, so the list states the side its own
/// recordings put the fewest shapes on. CloudTrail's recorded refusals quote the model's own
/// text for most of its shapes — a resource ARN outside the `ResourceArn` expression states
/// `^[a-zA-Z0-9._/\-:]+$`, and a `ListInsightsMetricData` `ErrorCode` outside the `ErrorCode`
/// expression states `^[\w\d\s_.,\-:\[\]]+$` — while the recorded answer to a
/// `DeregisterOrganizationDelegatedAdmin` whose `DelegatedAdminAccountId` is outside the
/// `AccountId` expression states `\d+` for a model text of `^\d+$`. The ONE expression
/// recorded stated without the pair is therefore the one listed, and every other is quoted
/// as the model writes it.
const PUBLISHED_UNANCHORED: [&str; 1] = [r"^\d+$"];

/// How a clause of this service quotes a member's declared `@pattern`: the expression this
/// service publishes for that member's shape ([`PUBLISHED_UNANCHORED`]).
///
/// The CHECK is always the model's pattern as written; only the rendering is this.
fn quoted_pattern(expression: &str) -> String {
    ::service_common::validation::unanchored_where_published(expression, &PUBLISHED_UNANCHORED)
}

/// `violation` as this service STATES it, before any clause is written from it: an
/// enumerated type's value set sorted, and a `@pattern` quoted the way this service quotes
/// one. Every other class is handed back untouched.
///
/// Both are renderings of what the violation CARRIES rather than of the clause around it, so
/// they are made here, once, and the clause stays the framework's own sentence.
fn as_stated(violation: &Violation) -> Violation {
    let stated = ::service_common::validation_message::in_sorted_enum_order(violation);
    let ViolationKind::Pattern(expression) = &stated.kind else {
        return stated;
    };
    let quoted = quoted_pattern(expression);
    Violation {
        kind: ViolationKind::Pattern(quoted),
        ..stated
    }
}

/// The clause a constraint broken by one of a MAP's VALUES earns — stated at the map MEMBER
/// with the value shape's whole declared set — or `None` for a violation that is not one of
/// a map value's.
///
/// A map value's constraint is declared on the value SHAPE, so a violation the walk reports
/// at one entry (`<map member>.<the caller's key>`) is a requirement about every value that
/// member can carry: AWS states it at the member, with that shape's whole set bracketed, and
/// a client keying off the member path reads the map rather than one caller's key. The
/// sentence, the nested set and its order are the shared ones
/// (`service_common::validation_message::map_value_set_clause`), and the set itself is read
/// off the operation input SCHEMAS below, so nothing here spells a bound.
fn map_value_clause(path: &str) -> Option<String> {
    ::service_common::validation_message::map_value_set_clause(
        path,
        &map_bearing_inputs(),
        quoted_pattern,
    )
}

/// The input shapes of this model that declare a MAP member, which [`map_value_clause`]
/// reads a map value's declared constraint set off.
///
/// The refusal seam is not told which operation was called, so every such shape is handed
/// over and the shared reading decides from them: a member no shape declares a map is not a
/// map value's, and two shapes declaring DIFFERENT sets for one member state nothing (see
/// `service_common::validation_message::map_value_set_clause`). They are every input of this
/// model carrying a map at its top level — `ListInsightsData`'s `Dimensions` and
/// `StartDashboardRefresh`'s `QueryParameterValues`.
fn map_bearing_inputs() -> [&'static ::aws_smithy_schema::Schema; 2] {
    [
        crate::ops::types::LIST_INSIGHTS_DATA_INPUT_SCHEMA,
        crate::ops::types::START_DASHBOARD_REFRESH_INPUT_SCHEMA,
    ]
}

/// The `ValidationException` message for a refused request: the AWS validation envelope
/// (`N validation error(s) detected: `) over one [`clause`] per violation.
///
/// An identical clause is stated ONCE, and counted once: a clause stated at a COLLECTION
/// member rather than at the entry that broke the constraint
/// ([`map_value_clause`]) is the same sentence however many of that collection's entries the
/// walk reported, and the member is named once — which is how the shared renderer of that
/// same grouping states it
/// (`service_common::validation_message`'s grouped clauses: "An identical clause is stated
/// once: the member is named once however many of its elements the walk reported"). Two
/// clauses that differ in anything are both stated, in the order the walk reported them.
///
/// `None` for a refusal carrying no violation at all — there is nothing to word there.
fn value_free_envelope(violations: &[Violation]) -> Option<String> {
    let mut clauses: Vec<String> = Vec::new();
    for violation in violations {
        let stated = clause(violation);
        if !clauses.contains(&stated) {
            clauses.push(stated);
        }
    }
    match clauses.as_slice() {
        [] => None,
        [only] => Some(format!("1 validation error detected: {only}")),
        many => Some(format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        )),
    }
}

/// The part of a tag a constraint-violation path names — `key` or `value` — or `None`
/// for a path that does not walk into a tag at all.
///
/// The validating walk spells a path in lowerCamel, with a `<1-based-index>.member`
/// step from a list into one of its elements, so the value of the second tag of a
/// tagging request's `TagsList` is `tagsList.2.member.value`, and a key in
/// `CreateChannel`'s `Tags` is `tags.1.member.key`. Those two member names are every
/// tag list this service's model declares.
fn tag_member(path: &str) -> Option<&'static str> {
    let collection = path.split('.').next()?;
    if !matches!(collection, "tagsList" | "tags") {
        return None;
    }
    match path.rsplit('.').next()? {
        "key" => Some("key"),
        "value" => Some("value"),
        _ => None,
    }
}

/// Whether `path` names a TAG LIST itself — the list member, not a tag inside it.
///
/// The two member names are every tag list this service's model declares (see
/// [`tag_member`]); a violation reported at one of them is about how many tags the request
/// carried rather than about any one of them.
fn tag_list(path: &str) -> bool {
    matches!(path, "tagsList" | "tags")
}

/// How CloudTrail states a tag the request cannot be served with, or `None` for a
/// violation that is not about a tag at all.
///
/// CloudTrail does not answer a tag outside what its model admits with the framework's
/// generic `ValidationException`: a tag problem is `InvalidTagParameterException`, the
/// shape the model declares for "the specified tag key or values are not valid", worded in
/// the service's own sentence for the class the tag broke. The recorded corpus pins each
/// class — `AddTags` with an over-long tag value answers HTTP 400
/// `InvalidTagParameterException` "Tag value length cannot be more than 256 characters.",
/// a `CreateTrail` carrying a tag whose key is empty answers "Tag key cannot be blank.",
/// and a tag list past its modelled maximum answers
/// [`TAGS_PAST_THE_LIMIT_MESSAGE`] — and each rule holds for every operation that takes a
/// tag, not only the tagging pair.
///
/// The three classes, read off the violation so no sentence can drift from the model:
///
/// * a tag list longer than the `@length` maximum `TagsList` declares — stated of the
///   RESOURCE, carrying neither the count the request sent nor the bound;
/// * a key or value past the `@length` maximum its modelled type declares, worded from
///   that bound;
/// * a key or value below that type's minimum, which for both of them is one character, so
///   the only value that breaks it is the empty one — a BLANK part of a tag.
///
/// This is the ONE wording of that refusal, read by both places it can leave from: the
/// modelled envelope [`InModelledEnvelope`] serializes, and the framework's
/// pre-dispatch envelope [`invalid_tag_parameter`] rewords for anything that wrapper
/// could not read.
fn tag_parameter_refusal(violation: &Violation) -> Option<String> {
    if tag_list(&violation.path) {
        return matches!(violation.kind, ViolationKind::MaxLength(_))
            .then(|| TAGS_PAST_THE_LIMIT_MESSAGE.to_string());
    }
    let part = tag_member(&violation.path)?;
    match violation.kind {
        ViolationKind::MaxLength(max) => Some(format!(
            "Tag {part} length cannot be more than {max} characters."
        )),
        // `TagKey` and `TagValue` are both `len 1..`, so the only value below the minimum
        // is the empty one — which is the class the service states as a BLANK part.
        ViolationKind::MinLength(_) => Some(format!("Tag {part} cannot be blank.")),
        _ => None,
    }
}

/// How CloudTrail states a tag list carrying more tags than the modelled `TagsList`
/// `@length` maximum admits: a FIXED sentence about the resource, carrying neither the
/// number of tags the request sent nor the bound it broke.
const TAGS_PAST_THE_LIMIT_MESSAGE: &str = "You cannot have more tags on this resource.";

/// The refusal a tag the request cannot be served with is answered with, if `violations`
/// carries one — the [`Refusal`] seam's form of [`tag_parameter_refusal`].
///
/// The seam carries a code and a message, not the error SHAPE the envelope is rendered
/// from, so a refusal leaving through here still carries its prose in the framework's
/// lowercase `message` key. [`InModelledEnvelope`] is what answers in the modelled
/// shape, and it covers every operation whose input carries a tag list; what is left
/// for this reader is a request that wrapper could not read as an input at all, whose
/// code a client branches on stays right rather than degrading to a shape this model
/// does not declare.
fn invalid_tag_parameter(violations: &[Violation]) -> Option<Refused> {
    violations.iter().find_map(|violation| {
        Some(Refused {
            code: INVALID_TAG_PARAMETER_EXCEPTION.to_string(),
            message: tag_parameter_refusal(violation)?,
        })
    })
}

/// How CloudTrail states a `MaxResults` that broke its modelled `@range`, or `None`
/// for a violation that is not that member's bound.
///
/// A paged operation whose model declares `InvalidMaxResultsException` does not answer
/// a limit outside its range with the framework's generic `ValidationException`: the
/// shape's own doc is "this exception is thrown if the limit specified is not valid",
/// and `ValidationException` is not an error those operations declare, so a client
/// catching the modelled error would miss the refusal altogether. The message is built
/// from the request — the member and the bound it broke, the bound read off the
/// violation so the sentence cannot drift from the model's range.
///
/// Only the operation's own page-size member is read here ([`PAGE_SIZE_MEMBER`]): a
/// page size is the one value this error speaks for, and a bounded integer the
/// operation does not declare as its page size keeps the generic envelope.
fn max_results_refusal(violation: &Violation) -> Option<String> {
    if violation.path != PAGE_SIZE_MEMBER {
        return None;
    }
    let bound = match &violation.kind {
        ViolationKind::MinValue(min) => format!("greater than or equal to {min}"),
        ViolationKind::MaxValue(max) => format!("less than or equal to {max}"),
        // Every other class is not a limit outside its range, so it is not what this
        // shape speaks for and keeps the framework's own refusal.
        _ => return None,
    };
    Some(crate::state::limit_not_valid_message(
        &violation.path,
        &bound,
    ))
}

/// How the validating walk spells the page-size member of the operations wired to
/// [`ModelledRefusal::MaxResults`]: lowerCamel, at the top level of the input.
///
/// It is the member each of those operations declares as its `@paginated` `pageSize`
/// (`smithy_query(query="operation", operation="ListQueries,ListEventDataStores")`),
/// which is the value "the limit specified" names. A bounded integer an operation does
/// NOT declare as its page size — `GetQueryResults`' `MaxQueryResults`, whose
/// `@paginated` trait names only the token members — is not that limit, and keeps the
/// generic input-validation envelope.
const PAGE_SIZE_MEMBER: &str = "maxResults";

/// Which event-selector member a constraint-violation path walks into, or `None` for a
/// path that walks into neither.
///
/// The validating walk spells a path in lowerCamel, with a `<1-based-index>.member`
/// step from a list into one of its elements, so an out-of-set `ReadWriteType` on the
/// first basic selector of a `PutEventSelectors` request is
/// `eventSelectors.1.member.readWriteType`. `EventSelectors` and
/// `AdvancedEventSelectors` are the two members that carry a trail's event selectors,
/// and every operation the model binds them on declares
/// `InvalidEventSelectorsException`.
fn event_selector_member(path: &str) -> Option<&'static str> {
    match path.split('.').next()? {
        "eventSelectors" => Some("EventSelectors"),
        "advancedEventSelectors" => Some("AdvancedEventSelectors"),
        _ => None,
    }
}

/// The refusal a value inside an event selector that is outside its modelled
/// constraint is answered with, if `violations` carries one.
///
/// CloudTrail does not answer such a value with the framework's generic
/// `ValidationException`: the model's own `InvalidEventSelectorsException` doc names
/// this case as one of its own — "Specify a valid value for a parameter. For example,
/// specifying the `ReadWriteType` parameter with a value of `read-only` is not valid."
/// — and `ValidationException` is not an error any operation carrying those members
/// declares, so a client catching the modelled error would miss this refusal
/// altogether. The rule holds for every value inside either selector member, not only
/// `ReadWriteType`, and for every operation that carries them (`PutEventSelectors`,
/// `UpdateTrail`, `CreateEventDataStore`, `UpdateEventDataStore`), each of which
/// declares that error.
///
/// The message is built from the request: a value outside the SET its member admits — an
/// enumerated member's value set here — is refused in this service's one wording for that
/// class ([`crate::state::value_not_valid_message`]), naming the parameter and echoing the
/// value as the request sent it. Every other class keeps the framework's own sentence,
/// which already names the member and the bound it broke.
fn invalid_event_selectors(violations: &[Violation]) -> Option<Refused> {
    violations.iter().find_map(|violation| {
        let member = event_selector_member(&violation.path)?;
        let message = match &violation.kind {
            ViolationKind::EnumValue(_) => crate::state::value_not_valid_message(
                &refused_parameter(&violation.path, member),
                violation.value.as_deref().unwrap_or_default(),
            ),
            _ => clause(violation),
        };
        Some(Refused {
            code: INVALID_EVENT_SELECTORS_EXCEPTION.to_string(),
            message,
        })
    })
}

/// The wire error code of the modelled `InvalidEventSelectorsException`, the error every
/// operation carrying `EventSelectors` / `AdvancedEventSelectors` declares for a selector
/// set it cannot apply.
const INVALID_EVENT_SELECTORS_EXCEPTION: &str = "InvalidEventSelectorsException";

/// The HTTP status that shape's `@httpError` declares.
const INVALID_EVENT_SELECTORS_EXCEPTION_STATUS: u16 = 400;

/// The wire error code of the modelled `ResourceARNNotValidException`: "thrown when the
/// provided resource does not exist, or the ARN format of the resource is not valid"
/// (`smithy_query(query="shape", shape="ResourceARNNotValidException")`).
const RESOURCE_ARN_NOT_VALID_EXCEPTION: &str = "ResourceARNNotValidException";

/// The HTTP status that shape's `@httpError` declares.
const RESOURCE_ARN_NOT_VALID_EXCEPTION_STATUS: u16 = 400;

/// The member a resource-policy operation names the resource at, as the validating walk
/// spells a member path (lowerCamel, at the top level of the input). It is the one member
/// each of those operations takes.
const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// How CloudTrail states a `ResourceArn` its ARN reader cannot read, or `None` for a
/// violation that is not that.
///
/// A resource-policy operation reads its `ResourceArn` as an ARN, and the ARN reader is
/// what judges what is written in it: the recorded answer to a resource ARN carrying a
/// character the published `@pattern` does not admit is `ResourceARNNotValidException` —
/// the shape every one of those operations declares for "the ARN format of the resource is
/// not valid" — with "The ARN <value> is invalid.", naming the value the request sent. A
/// client catching that modelled error to tell a malformed ARN from a malformed POLICY
/// never sees the framework's generic `ValidationException`, which is not an error those
/// operations declare at all.
///
/// Two classes of refusal stay at the BOUNDARY, in the `ValidationException` envelope the
/// recorded answers to them carry:
///
/// * a value outside the modelled 3..256 `@length` — which is also why the value quoted
///   here is never longer than the maximum the model admits;
/// * a value carrying WHITESPACE, the one class of character the recorded answers show
///   refused as a pattern violation rather than handed to the ARN reader.
fn resource_arn_refusal(violations: &[Violation]) -> Option<String> {
    let broke_its_length = violations.iter().any(|violation| {
        violation.path == RESOURCE_ARN_MEMBER
            && matches!(
                violation.kind,
                ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            )
    });
    if broke_its_length {
        return None;
    }
    violations.iter().find_map(|violation| {
        if violation.path != RESOURCE_ARN_MEMBER
            || !matches!(violation.kind, ViolationKind::Pattern(_))
        {
            return None;
        }
        let value = violation.value.as_deref()?;
        if value.chars().any(char::is_whitespace) {
            return None;
        }
        Some(crate::state::arn_not_valid_message(value))
    })
}

/// How CloudTrail states a `ResourceArn` its ARN reader cannot read at all, read off the
/// request itself rather than off a violation, or `None` for a request carrying none.
///
/// WHY it is read here, ahead of the constraint envelope: a resource-policy operation judges
/// what its ARN is written in — and whether it names a resource of this account — before
/// anything else about the request, so a request whose ARN is unreadable is refused with the
/// modelled `ResourceARNNotValidException` even when another member of it is outside its own
/// modelled bound. The recorded answer to a `PutResourcePolicy` naming a channel ARN whose
/// id CloudTrail could never have minted, sent with a `ResourcePolicy` past the modelled
/// `@length` maximum, is that ARN refusal — "The ARN <value> is invalid." — and not the
/// clause about the document.
///
/// The reading itself is the state's one statement of it
/// (`crate::state::ComAmazonawsCloudtrailCloudtrail20131101State::unreadable_policy_resource_arn`),
/// which the handler's own resolution reads as well, so the pre-handler and the handler
/// cannot refuse one ARN two ways — and it changes nothing, so a request it does not refuse
/// is served exactly as before. `submitted` is the request's own leaves, where the ARN is
/// read from: no violation carries the value of a member that broke no constraint.
///
/// `None` when the `ResourceArn` member itself broke a modelled constraint: its `@length`
/// and (bar the ARN reader's own class, [`resource_arn_refusal`]) its `@pattern` are stated
/// in the `ValidationException` envelope the recorded answers to them carry, so a value
/// outside the model's own bounds is never reported as an unreadable ARN instead.
fn unreadable_resource_arn(
    violations: &[Violation],
    submitted: &[(String, String)],
    state: Option<&::engine::ServiceState<crate::state::ComAmazonawsCloudtrailCloudtrail20131101State>>,
) -> Option<String> {
    if violations
        .iter()
        .any(|violation| violation.path == RESOURCE_ARN_MEMBER)
    {
        return None;
    }
    let (_, value) = submitted
        .iter()
        .find(|(path, _)| path == RESOURCE_ARN_MEMBER)?;
    state?.lock().unreadable_policy_resource_arn(value)
}

/// The member an advanced field selector names its field at, as the validating walk spells
/// the last step of a member path (lowerCamel).
const SELECTOR_FIELD_MEMBER: &str = "field";

/// How CloudTrail states a condition inside an advanced field selector that it cannot read,
/// or `None` when no violation in the set is one.
///
/// Two classes, both `InvalidEventSelectorsException` — the error every operation carrying
/// `AdvancedEventSelectors` declares — and neither one the framework's generic
/// `ValidationException`, which those operations do not declare at all:
///
/// * an operator carrying an EMPTY list of condition values states no condition on its
///   field, which the service refuses as the selector being empty, naming the `Field` the
///   selector declared ([`crate::state::advanced_event_selectors::empty_selector_message`]).
///   It is the same sentence the handler words for a selector carrying no operator member
///   at all, so a caller is told which selector field is empty whether the emptiness is an
///   absent member or an empty list;
/// * a condition VALUE outside the length its modelled type admits — empty, or past the
///   maximum — is the one sentence that class carries
///   ([`crate::state::advanced_event_selectors::condition_value_length_message`]).
///
/// The field NAME the first sentence states is a SIBLING of the empty operator, which no
/// violation carries, so it is read off the request the violations were found in
/// (`submitted`, the leaves that walk's own deserializer read) at the position beside the
/// one the violation names. A request whose field name the reading's bounds declined to
/// collect keeps the framework's own clause, which is the fail-safe direction.
fn advanced_field_selector_refusal(
    violations: &[Violation],
    submitted: &[(String, String)],
) -> Option<String> {
    violations.iter().find_map(|violation| {
        if !matches!(
            violation.kind,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
        ) {
            return None;
        }
        if condition_value_position(&violation.path) {
            return Some(crate::state::advanced_event_selectors::condition_value_length_message());
        }
        if !matches!(violation.kind, ViolationKind::MinLength(_)) {
            return None;
        }
        let selector = empty_operator_selector(&violation.path)?;
        let field_path = format!("{selector}.{SELECTOR_FIELD_MEMBER}");
        let (_, field) = submitted.iter().find(|(path, _)| *path == field_path)?;
        Some(crate::state::advanced_event_selectors::empty_selector_message(field))
    })
}

/// Whether `path` names one CONDITION VALUE of an advanced field selector's operator —
/// `advancedEventSelectors.<i>.member.fieldSelectors.<j>.member.<operator>.<k>.member`, the
/// walk's spelling of the k-th element of that operator's list.
fn condition_value_position(path: &str) -> bool {
    let Some(element) = path.strip_suffix(&format!(".{COLLECTION_STEP}")) else {
        return false;
    };
    let Some((operator_path, position)) = element.rsplit_once('.') else {
        return false;
    };
    position.parse::<usize>().is_ok() && empty_operator_selector(operator_path).is_some()
}

/// The field selector a violation path walks into when that path names one of the OPERATOR
/// members of an advanced field selector, as the path of that selector itself; `None` for a
/// path that names anything else.
///
/// The validating walk spells a path in lowerCamel with a `<1-based-index>.member` step from
/// a list into one of its elements, so an operator of the first field selector of the first
/// advanced event selector is
/// `advancedEventSelectors.1.member.fieldSelectors.1.member.<operator>`. The operators are
/// the six condition members `AdvancedFieldSelector` declares
/// (`smithy_query(query="shape", shape="AdvancedFieldSelector")`), each a list of condition
/// values; `Field` is the only other member it has, and it is not one of them.
fn empty_operator_selector(path: &str) -> Option<&str> {
    let (selector, operator) = path.rsplit_once('.')?;
    const OPERATORS: [&str; 6] = [
        "equals",
        "startsWith",
        "endsWith",
        "notEquals",
        "notStartsWith",
        "notEndsWith",
    ];
    (event_selector_member(path) == Some("AdvancedEventSelectors")
        && OPERATORS.contains(&operator))
    .then_some(selector)
}

/// How a refusal names the parameter a constraint-violation path points at, as CloudTrail
/// names one: the parameter's API path INSIDE the selector it sits in
/// (`ReadWriteType`, `DataResources.Type`), in the model's own casing.
///
/// Two things are dropped from the walk's path, because neither is part of the parameter's
/// name: the top-level list member the selectors arrived in (`top_level`, which is what the
/// message is about anyway) and each step from a collection into one of its entries — the
/// position and the [`COLLECTION_STEP`] marker — since the parameter is the same one
/// whichever entry carried the value. What remains is re-cased from the walk's lowerCamel
/// spelling to the model's own, which is the first character and nothing else. A path that
/// names the list member itself leaves nothing inside it, and is named by that member.
fn refused_parameter(path: &str, top_level: &'static str) -> String {
    let segments: Vec<&str> = path.split('.').collect();
    let mut named: Vec<String> = Vec::new();
    for (position, segment) in segments.iter().enumerate().skip(1) {
        let collection_step = *segment == COLLECTION_STEP
            || segments.get(position + 1) == Some(&COLLECTION_STEP);
        if !collection_step {
            named.push(modelled_member_name(segment));
        }
    }
    if named.is_empty() {
        return top_level.to_string();
    }
    named.join(".")
}

/// The segment the validating walk writes between a collection and one of its entries
/// ([`aws_smithy_schema_server::constraints::path`]), which no parameter is named by.
const COLLECTION_STEP: &str = "member";

/// A member name as the MODEL spells it, from the lowerCamel spelling a violation path
/// carries it in: the walk lower-cases the first character of the Smithy name and changes
/// nothing else, so upper-casing that one character recovers the model's name.
fn modelled_member_name(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// The `com-amazonaws-cloudtrail-cloudtrail-20131101` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, routing through this service's AUDITED operations: every call
    /// it serves is a management event of this service, recorded in the account's event
    /// history where `LookupEvents` reads it (see [`management_events`]). Identity, the
    /// protocol and every framework error renderer stay the generated entry's.
    entry: AuditedDefinition<crate::ServiceDefinition<Eng>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // Every operation of this service, served through the audit recorder — and, for
        // the operations that need it, through [`InModelledEnvelope`] INSIDE that
        // recorder. Which operations are wrapped in which modelled refusal is stated
        // once, in [`management_events::audited_table`]:
        //
        // * the operations whose input carries a tag list — the `TagsList` of the
        //   tagging pair and of the three creates that seed tags, and `CreateChannel`'s
        //   `Tags` (`smithy_query(query="digest")`). An operation that takes no tag
        //   cannot break a tag's length, so it is not wrapped;
        // * the operations whose model declares `InvalidMaxResultsException` for the
        //   member it declares as its `@paginated` `pageSize`
        //   (`smithy_query(query="operation", operation="ListQueries,ListEventDataStores")`).
        //   Three paged operations are deliberately absent there:
        //
        //   - a paged operation whose model does NOT declare the shape keeps the
        //     framework's own refusal, because answering a code its model does not carry
        //     would be the same defect in the other direction;
        //   - `GetQueryResults`, whose `MaxQueryResults` its `@paginated` trait does not
        //     name as a page size at all, so a value outside that member's range is the
        //     generic `ValidationException` envelope the framework renders;
        //   - `LookupEvents`, whose maximum is stated of the results RETURNED ("The
        //     default number of results returned is 50, with a maximum of 50 possible"),
        //     so a larger limit is served with a capped page instead of being refused —
        //     the member carries `skip_validation` and the handler caps the page;
        //
        // * `LookupEvents`, for the two of ITS members the constraint walk can refuse
        //   ahead of its handler and whose model declares an error of its own:
        //   `EventCategory` and the `LookupAttributes` list;
        // * the operations whose input carries `AdvancedEventSelectors`
        //   (`PutEventSelectors`, `CreateEventDataStore`, `UpdateEventDataStore`), each of
        //   which declares `InvalidEventSelectorsException`: a field selector whose
        //   operator carries an empty list of condition values is the empty selector that
        //   error speaks for, and the sentence names the FIELD it was stated on — which a
        //   constraint clause, stated at a list position, cannot;
        // * the resource-policy operations, each of which declares
        //   `ResourceARNNotValidException` for a `ResourceArn` whose characters its ARN
        //   reader does not admit.
        let audited = management_events::audited_table(&engine);
        // The account's trail registry, handed to every service whose calls a trail logs:
        // the delivery of a data event is decided against the selectors a trail carries WHEN
        // THAT CALL IS SERVED, so what travels is a reader of this store rather than a copy
        // of it (see [`crate::state::delivering_trails`]). Registered at construction, so it
        // answers from the first call the emulator serves.
        crate::state::delivering_trails::register(&engine);
        Self {
            entry: AuditedDefinition::new(crate::ServiceDefinition::new(engine), audited),
        }
    }

    /// This service's model shape id, as the generated identity states it
    /// (`com.amazonaws.cloudtrail#CloudTrail_20131101`), whose LOCAL name is the last
    /// segment of every `X-Amz-Target` prefix a client writes for it. Read off the model
    /// rather than written out, so it cannot drift from it.
    fn shape_id(&self) -> &str {
        self.entry.identity().shape_id()
    }
}

/// One modelled operation, served with the tag refusal that precedes its handler
/// stated in the shape CloudTrail states it in.
///
/// A tag key or value outside the modelled `TagKey` / `TagValue` length is refused
/// before any handler runs, by the framework's own constraint walk. The framework's
/// pre-dispatch envelope gets the status right (400) but names the error type
/// `ValidationException` — a shape this model does not declare — and writes the prose
/// into a lowercase `message` key, while every error shape CloudTrail declares carries
/// `Message`. [`Service::override_refusal`] can replace that code and that message,
/// but not the SHAPE the envelope is rendered from, so the one way to answer in the
/// modelled shape is to refuse ahead of that walk — which is what this does.
///
/// The violations are the very ones the framework's own walk collects, from the
/// framework's own deserializer and constraint walk, so this cannot find a different
/// set from the walk that follows it. Nothing else is re-implemented: a request this
/// wrapper does not refuse is handed to the generated [`ErasedOperation::run`], which
/// owns deserialize -> validate -> handle -> serialize, telemetry and every modelled
/// error.
struct InModelledEnvelope {
    /// The operation as this service otherwise serves it, which a request this wrapper has
    /// nothing to say about is handed to untouched.
    served: Box<dyn ErasedOperation>,
    /// Which refusals this operation states in a shape its own model declares, read in
    /// order: an operation whose model declares a shape of its own for more than one
    /// pre-handler refusal states each of them in that shape.
    refusals: &'static [ModelledRefusal],
    /// What reading this operation's request needs its own input TYPE for
    /// ([`PreHandling`]).
    pre: PreHandling,
    /// This service's store, for the ONE pre-handler refusal that is about the state of the
    /// account rather than about the request alone: an ARN naming no channel
    /// ([`unreadable_resource_arn`]). `None` for an engine that carries no store at all,
    /// where that refusal states nothing and the handler answers the request.
    state: Option<::engine::ServiceState<crate::state::ComAmazonawsCloudtrailCloudtrail20131101State>>,
}

/// The readings of a request that need the OPERATION's input type, as values rather than as a
/// type parameter: its input schema, and the three walks over the input the framework's own
/// deserializer builds from it.
///
/// Why values: an emulator links every operation of every service at once, so a seam written
/// generically is one copy of its whole body per operation. Stating the per-operation part as
/// function pointers leaves [`refused_before_handling`] and [`InModelledEnvelope::run`] ONE
/// body each for this service, and what is instantiated per operation is the thin shim each
/// pointer names.
#[derive(Clone, Copy)]
struct PreHandling {
    /// The operation's input schema, which a clause's member path and the positions a class
    /// reaches are read off.
    schema: &'static ::aws_smithy_schema::Schema,
    /// Every value of the request outside the class this service's validator applies to its
    /// member's declared expression ([`whole_value_patterns`]).
    outside: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// Every violation the framework's own constraint walk collects.
    walked: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// The request's own leaves, which the one refusal whose sentence names a SIBLING of the
    /// member a violation points at reads.
    leaves: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(String, String)>,
}

impl PreHandling {
    /// The readings for the operation `O` — the one place this service names an operation's
    /// input type, and the only part of the seam instantiated per operation.
    fn of<O: Operation>() -> Self {
        Self {
            schema: O::INPUT_SCHEMA,
            outside: whole_value_patterns::violations_outside_the_class_applied::<O>,
            walked: ::service_common::validation::refusing_violations::<O>,
            leaves: ::service_common::validation::submitted_request_leaves::<O>,
        }
    }
}

/// A refusal that precedes a handler and that CloudTrail answers in a shape the
/// operation's own model declares, rather than in the framework's generic
/// `ValidationException`.
///
/// One variant per such shape, each named for the member or the rule the refusal speaks
/// for (the shape itself is named by the code the arm answers with). Which operations each
/// is wired to is stated once, where they are wrapped in [`EmulatedService::new`]: an
/// operation is wrapped for a variant only when its model declares that error, so this can
/// never answer a code the operation does not carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelledRefusal {
    /// A tag key or value outside the modelled `TagKey` / `TagValue` length — see
    /// [`tag_length_refusal`].
    TagParameter,
    /// A `MaxResults` outside the modelled range of the operation's page-size member
    /// — see [`max_results_refusal`].
    MaxResults,
    /// An `EventCategory` outside the values the modelled enum declares — see
    /// [`event_category_refusal`].
    EventCategory,
    /// A lookup attribute the service cannot read — a key outside the modelled
    /// `LookupAttributeKey` values, or a value outside its member's constraint — see
    /// [`lookup_attribute_refusal`].
    LookupAttributes,
    /// A `ResourceArn` this service's ARN reader cannot read — one whose characters fall
    /// outside the ones the modelled `ResourceArn` `@pattern` admits
    /// ([`resource_arn_refusal`]), or one whose FORM is not an ARN this service can read at
    /// all ([`unreadable_resource_arn`]).
    ResourceArn,
    /// A condition inside an advanced field selector the service cannot read — an operator
    /// carrying an empty list of values, or a value outside the length its modelled type
    /// admits — see [`advanced_field_selector_refusal`].
    AdvancedFieldSelector,
}

impl InModelledEnvelope {
    /// Wrap one operation, already constructed from the shared engine, with the readings its
    /// own input type provides ([`PreHandling::of`]) and this service's own store, which the
    /// one refusal about the account's resources reads.
    fn new(
        served: Box<dyn ErasedOperation>,
        refusals: &'static [ModelledRefusal],
        pre: PreHandling,
        state: Option<
            ::engine::ServiceState<crate::state::ComAmazonawsCloudtrailCloudtrail20131101State>,
        >,
    ) -> Self {
        Self {
            served,
            refusals,
            pre,
            state,
        }
    }
}

impl ErasedOperation for InModelledEnvelope {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Read the protocol out before the await: `&dyn ErasedServiceDefinition`
            // is not `Sync`, and this future is. The protocol itself is.
            let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
            if let Some(refused) =
                refused_before_handling(protocol, req, self.refusals, self.pre, self.state.as_ref())
            {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// The modelled error one of `refusals` states for `req`, or the constraint refusal a value
/// outside the class this service's validator applies to its member's declared expression
/// earns; `None` when the request breaks neither, so it reaches the handler.
///
/// A request this does not refuse is deserialized and walked a SECOND time by the
/// generated `ErasedOperation::run`. That is the cost of stating the refusal in the
/// modelled shape today: the framework's refusal seam carries a [`Refused`] code and
/// message, which cannot name the error SHAPE the envelope is rendered from. Should
/// `Refused` ever carry a shape, this layer can be dropped for `override_refusal` and
/// the second walk goes away with it.
///
/// The applied CLASS is read first ([`whole_value_patterns`]), because that reading is
/// decided off the operation's input SCHEMA and so costs an operation with no such member
/// nothing: an operation that states no modelled refusal either is handed straight on, without
/// the collecting walk below.
fn refused_before_handling(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    refusals: &[ModelledRefusal],
    pre: PreHandling,
    state: Option<&::engine::ServiceState<crate::state::ComAmazonawsCloudtrailCloudtrail20131101State>>,
) -> Option<RtResponse> {
    let outside = (pre.outside)(protocol, req);
    if refusals.is_empty() && outside.is_empty() {
        return None;
    }
    // A member the shape requires is found ABSENT while the request is read, and a value
    // outside a declared bound while the request that was read is walked. They are the same
    // refusal to a caller ([`Refusal::Invalid`] carries both), so both are collected by the
    // ONE shared collector every service that words its own pre-handler refusal reads
    // (`service_common::validation::refusing_violations`), from the framework's own
    // deserializer and constraint walk: this cannot find a different set from the walk that
    // follows it, and a modelled shape that speaks for a member speaks for it absent as well.
    let violations = (pre.walked)(protocol, req);
    // The two refusals whose sentence names something no violation carries read the
    // request's own leaves: the one naming a SIBLING of the member a violation points at,
    // and the one about an ARN that broke no constraint at all. Every other one is decided
    // from the violations alone, so the leaves are collected only for an operation that
    // states one of those two.
    let submitted = if refusals.iter().any(|refusal| {
        matches!(
            refusal,
            ModelledRefusal::AdvancedFieldSelector | ModelledRefusal::ResourceArn
        )
    }) {
        (pre.leaves)(protocol, req)
    } else {
        Vec::new()
    };
    refused_from(
        protocol,
        pre.schema,
        refusals,
        &violations,
        &submitted,
        outside,
        state,
    )
}

/// [`refused_before_handling`] once the request has been read: which refusal those violations
/// earn, and in which envelope.
///
/// Nothing here is about the operation's own TYPE — the schema, the violations and the leaves
/// are values — so it is one body for every operation of this service rather than one copy per
/// operation. An emulator links every operation of every service at once, which is what makes
/// the split worth making (the same reason `service_common`'s own walks are split that way).
fn refused_from(
    protocol: &dyn ServerHttpProtocol,
    schema: &'static ::aws_smithy_schema::Schema,
    refusals: &[ModelledRefusal],
    violations: &[Violation],
    submitted: &[(String, String)],
    outside: Vec<Violation>,
    state: Option<&::engine::ServiceState<crate::state::ComAmazonawsCloudtrailCloudtrail20131101State>>,
) -> Option<RtResponse> {
    // A refusal the model names a shape of its own for comes first: a client branches on that
    // code, and the generic constraint envelope would hide it.
    if let Some(refused) = refusals.iter().find_map(|refusal| {
        stated_in_modelled_shape(protocol, *refusal, violations, submitted, state)
    }) {
        return Some(refused);
    }
    if outside.is_empty() {
        return None;
    }
    whole_value_patterns::refusal(protocol, schema, violations.to_vec(), outside)
}

/// The response `refusal` states for `violations`, rendered FROM the modelled error
/// shape — so the body carries the member name that shape's model spells (`Message`)
/// rather than the lowercase `message` of the framework's generic envelope — or `None`
/// when no violation falls in the class that refusal speaks for.
///
/// `submitted` is the request's own leaves, which the two refusals whose sentence names
/// something no violation carries read ([`advanced_field_selector_refusal`],
/// [`unreadable_resource_arn`]); it is empty for every operation that states neither.
/// `state` is this service's store, which the one refusal about the account's own resources
/// reads.
fn stated_in_modelled_shape(
    protocol: &dyn ServerHttpProtocol,
    refusal: ModelledRefusal,
    violations: &[Violation],
    submitted: &[(String, String)],
    state: Option<&::engine::ServiceState<crate::state::ComAmazonawsCloudtrailCloudtrail20131101State>>,
) -> Option<RtResponse> {
    match refusal {
        ModelledRefusal::TagParameter => {
            let message = violations.iter().find_map(tag_parameter_refusal)?;
            protocol
                .serialize_error(
                    &crate::ops::types::shared_types::InvalidTagParameterException {
                        message: Some(message),
                    },
                    &crate::ops::types::shared_types::SCHEMA_INVALID_TAG_PARAMETER_EXCEPTION,
                    INVALID_TAG_PARAMETER_EXCEPTION,
                    INVALID_TAG_PARAMETER_EXCEPTION_STATUS,
                )
                .ok()
        }
        ModelledRefusal::MaxResults => {
            let message = violations.iter().find_map(max_results_refusal)?;
            protocol
                .serialize_error(
                    &crate::ops::types::shared_types::InvalidMaxResultsException {
                        message: Some(message),
                    },
                    &crate::ops::types::shared_types::SCHEMA_INVALID_MAX_RESULTS_EXCEPTION,
                    INVALID_MAX_RESULTS_EXCEPTION,
                    INVALID_MAX_RESULTS_EXCEPTION_STATUS,
                )
                .ok()
        }
        ModelledRefusal::EventCategory => {
            let message = violations.iter().find_map(event_category_refusal)?;
            protocol
                .serialize_error(
                    &crate::ops::types::lookup_events_types::InvalidEventCategoryException {
                        message: Some(message.to_string()),
                    },
                    &crate::ops::types::lookup_events_types::SCHEMA_INVALID_EVENT_CATEGORY_EXCEPTION,
                    INVALID_EVENT_CATEGORY_CODE,
                    INVALID_EVENT_CATEGORY_STATUS,
                )
                .ok()
        }
        ModelledRefusal::LookupAttributes => {
            let message = violations.iter().find_map(lookup_attribute_refusal)?;
            protocol
                .serialize_error(
                    &crate::ops::types::lookup_events_types::InvalidLookupAttributesException {
                        message: Some(message.to_string()),
                    },
                    &crate::ops::types::lookup_events_types::SCHEMA_INVALID_LOOKUP_ATTRIBUTES_EXCEPTION,
                    INVALID_LOOKUP_ATTRIBUTES_CODE,
                    INVALID_LOOKUP_ATTRIBUTES_STATUS,
                )
                .ok()
        }
        ModelledRefusal::ResourceArn => {
            let message = resource_arn_refusal(violations)
                .or_else(|| unreadable_resource_arn(violations, submitted, state))?;
            protocol
                .serialize_error(
                    &crate::ops::types::shared_types::ResourceARNNotValidException {
                        message: Some(message),
                    },
                    &crate::ops::types::shared_types::SCHEMA_RESOURCE_ARN_NOT_VALID_EXCEPTION,
                    RESOURCE_ARN_NOT_VALID_EXCEPTION,
                    RESOURCE_ARN_NOT_VALID_EXCEPTION_STATUS,
                )
                .ok()
        }
        ModelledRefusal::AdvancedFieldSelector => {
            // The field NAME one of these sentences states is a sibling of the empty
            // operator, so the request the violations were found in is read for it — the
            // same deserializer, so the leaves are the ones those violations were found in.
            let message = advanced_field_selector_refusal(violations, submitted)?;
            protocol
                .serialize_error(
                    &crate::ops::types::shared_types::InvalidEventSelectorsException {
                        message: Some(message),
                    },
                    &crate::ops::types::shared_types::SCHEMA_INVALID_EVENT_SELECTORS_EXCEPTION,
                    INVALID_EVENT_SELECTORS_EXCEPTION,
                    INVALID_EVENT_SELECTORS_EXCEPTION_STATUS,
                )
                .ok()
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl Service for EmulatedService<::engine::InMemoryEngine> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        if smithy_server_runtime::resolve_route_key(parts)
            .is_some_and(|key| key == self.entry.identity().signing_name())
        {
            return true;
        }
        // A request that carries no SigV4 credential scope is routed by its
        // `X-Amz-Target` before its `Host`, and the framework reads that signal as the
        // segment before the FIRST dot — which, for this service's fully qualified
        // target prefix, is a namespace label (`com`) that names no service. The target
        // still names THIS service, so read it by the same rule the operation is read
        // by: `service_common::rpc_target`, this emulator's one statement of the target
        // rule (the service is the last segment of the prefix, the operation the segment
        // after it).
        service_common::rpc_target::target_operation_of(&parts.headers, self.shape_id())
            .is_some()
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // This service's `X-Amz-Target` prefix is its fully qualified Coral service
        // name, so the prefix itself contains dots and the framework's first-dot split
        // leaves the whole `<namespace>.<Service>.<Operation>` tail as the routing key,
        // which matches no modelled operation and refuses every call with 501
        // `NotImplemented`. `service_common::rpc_target` states the rule once for every
        // service in this emulator whose prefix carries dots: the operation is the
        // segment after the LAST dot, which dispatches the target an SDK actually sends
        // and is the same answer for a single-identifier prefix. A target naming another
        // service, or an operation this model does not bind, still falls through to the
        // framework's own routing (and its routing error).
        //
        // The operation that name resolves to is the AUDITED table's own (see
        // [`management_events`]) — the same table this service's definition routes every
        // other request through, so no request reaches a path that records nothing. For
        // an operation whose input carries a tag list the audited call sits inside
        // `InModelledEnvelope`, which refuses a tag outside its modelled length in this
        // service's own error shape and hands every other request to the very same
        // generated operation. Nothing is re-routed.
        let operation = service_common::rpc_target::requested_operation(req, self.shape_id())?;
        self.entry.routing_table().get(operation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. Four classes are reworded, each from the model or a recorded
        // answer, and in this order because a request can break several:
        //
        // * a tag key or value outside its modelled length is
        //   `InvalidTagParameterException`, not a `ValidationException`
        //   ([`invalid_tag_parameter`]) — for a request `InModelledEnvelope` could not
        //   read as an input, which is what reaches this seam now that the wrapper
        //   answers that refusal in the modelled shape;
        // * a value inside `EventSelectors` / `AdvancedEventSelectors` outside its
        //   modelled constraint is `InvalidEventSelectorsException`, the error the
        //   model declares for exactly that case ([`invalid_event_selectors`]);
        // * a `LookupEvents` member for which THIS service models an error of its own AND
        //   which no other request shape carries at its root — `EventCategory` and the
        //   `LookupAttributes` list — is that modelled error
        //   (`InvalidEventCategoryException` / `InvalidLookupAttributesException`). Both
        //   the code and the message are replaced: a client branches on the code, and the
        //   message is the FIXED sentence CloudTrail words that error class with, which
        //   carries no part of the request ([`lookup_events_refusal`]);
        // * a violated `@pattern`, a value outside a modelled `@range` bound, a value
        //   outside an enumerated type's value set, and a `@required` member the request
        //   left out are a `ValidationException` whose clause names the member and the
        //   requirement WITHOUT the value that broke it — and, for an absent member,
        //   without any value token at all ([`value_free_envelope`]). The code stays the
        //   one the framework would have answered — a client branches on the code, so
        //   only the wording changes.
        //
        // NOT reworded HERE: a page-size member (`MaxResults` / `MaxQueryResults`). A
        // dozen operations carry one and they model DIFFERENT errors for a bad limit
        // (`InvalidMaxResultsException`, `InvalidParameterException`, or none at all),
        // and this seam is not told which operation was called — so the `@range` clause
        // above stays here, which is also the envelope the recorded answer to an
        // out-of-range `GetQueryResults` `MaxQueryResults` carries. The operations whose
        // model declares `InvalidMaxResultsException` for the member they declare as
        // their page size answer it through the per-operation seam instead
        // ([`ModelledRefusal::MaxResults`], wired in [`InModelledEnvelope`]), which
        // knows which operation it wraps. Every other refusal, authentication included,
        // keeps the framework's wording because every reader declines it.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        if let Some(refused) = invalid_tag_parameter(violations) {
            return Some(refused);
        }
        if let Some(refused) = invalid_event_selectors(violations) {
            return Some(refused);
        }
        if let Some(refused) = lookup_events_refusal(violations) {
            return Some(refused);
        }
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: value_free_envelope(violations)?,
        })
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

/// Whether `path` names `member` itself or something INSIDE it.
///
/// Anchored at a path separator, so a sibling member whose name merely starts with the
/// same characters (`lookupAttributesLimit`, say — in this model revision or a later one)
/// is not read as part of `member` and does not inherit its error code.
fn is_under(path: &str, member: &str) -> bool {
    path == member
        || path
            .strip_prefix(member)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// The member a lookup attribute's KEY sits at, as the validating walk spells a member
/// path (lowerCamel): the last step of `lookupAttributes.<1-based index>.member.<member>`.
const ATTRIBUTE_KEY_MEMBER: &str = "attributeKey";

/// The member a lookup attribute's VALUE sits at, as the validating walk spells a member
/// path (lowerCamel): the last step of `lookupAttributes.<1-based index>.member.<member>`.
const ATTRIBUTE_VALUE_MEMBER: &str = "attributeValue";

/// How this service answers a `LookupEvents` refusal the model declares an error OF ITS
/// OWN for: that error's code, and the fixed sentence CloudTrail words that error class
/// with.
///
/// Each of those sentences is FIXED text. It carries no part of the request — not the
/// value that was rejected, not the member path the validating walk spells, not the value
/// set the model declares — so every refusal of one class reads the same, which is what
/// lets a client match it. The sentences themselves live with the operation that words
/// them (`crate::ops::lookup_events`), so this seam cannot drift from the handler: a
/// value the boundary rejects (one outside a modelled enum, refused before any handler
/// runs) and one only the handler can judge (an attribute value outside the domain of its
/// key) are answered alike.
///
/// Which of the two lookup-attribute sentences is the class the violation falls in: an
/// attribute is read BY its key, so a key the service cannot read — absent, or outside
/// the keys lookup supports — is the absent-key sentence, and anything else about the
/// attribute is the attribute-not-valid one.
fn lookup_events_refusal(violations: &[Violation]) -> Option<Refused> {
    violations.iter().find_map(|violation| {
        if let Some(message) = event_category_refusal(violation) {
            return Some(Refused {
                code: INVALID_EVENT_CATEGORY_CODE.to_string(),
                message: message.to_string(),
            });
        }
        let message = lookup_attribute_refusal(violation)?;
        Some(Refused {
            code: INVALID_LOOKUP_ATTRIBUTES_CODE.to_string(),
            message: message.to_string(),
        })
    })
}

/// The sentence a `LookupEvents` `EventCategory` outside the modelled value set is refused
/// with, or `None` for a violation that is not that member's.
///
/// Read by both places this refusal can leave from, as [`tag_length_refusal`] is: the
/// modelled envelope [`InModelledEnvelope`] serializes, and the framework's pre-dispatch
/// envelope [`Service::override_refusal`] rewords for a request that wrapper could not read
/// as an input.
fn event_category_refusal(violation: &Violation) -> Option<&'static str> {
    (violation.path == EVENT_CATEGORY_PATH)
        .then_some(crate::ops::lookup_events::INVALID_EVENT_CATEGORY_MESSAGE)
}

/// The sentence a lookup attribute the service cannot read is refused with, or `None` for a
/// violation that is not one of that member's.
///
/// Which of the three sentences is the class the violation falls in: an attribute is read BY
/// its key, so a key the service cannot read — absent, or outside the keys lookup supports
/// — is the key sentence; a VALUE it cannot read — absent, or empty — is the sentence naming
/// the value; and anything else about the attribute is the attribute-not-valid one.
fn lookup_attribute_refusal(violation: &Violation) -> Option<&'static str> {
    if !is_under(&violation.path, LOOKUP_ATTRIBUTES_PATH) {
        return None;
    }
    let member = violation.path.rsplit('.').next();
    if member == Some(ATTRIBUTE_KEY_MEMBER) {
        return Some(crate::ops::lookup_events::ABSENT_LOOKUP_ATTRIBUTE_KEY_MESSAGE);
    }
    let unreadable_value = matches!(
        violation.kind,
        ViolationKind::MissingRequiredMember | ViolationKind::MinLength(_)
    );
    if member == Some(ATTRIBUTE_VALUE_MEMBER) && unreadable_value {
        return Some(crate::ops::lookup_events::ABSENT_LOOKUP_ATTRIBUTE_VALUE_MESSAGE);
    }
    Some(crate::ops::lookup_events::INVALID_LOOKUP_ATTRIBUTE_MESSAGE)
}
