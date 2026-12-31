// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-eventbridge-awsevents` service: how it claims requests and how it words the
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
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly, or serve one THROUGH something of the service's own. This service
//!   serves every modelled operation through the wrapper that RECORDS the call as a
//!   management event of `events.amazonaws.com` (see [`management_events`]) inside the
//!   wrapper that lets a refusal of its collection members state the collection the
//!   request carried (see the inline note on `QuotingSubmittedValues`); `PutEvents` is
//!   served through the one that DELIVERS the CloudTrail data event of the publication
//!   it served (`state::cloudtrail_data_events`) instead, because a publication is a
//!   data event of the bus and not a management event of the account.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. This service words one here: the constraint clauses
//!   the framework states, with a `@pattern` requirement reported as the service
//!   publishes the expression and stated in the clause order the refused
//!   OPERATION's own front door takes (`clause_order`). See the inline note on
//!   that method.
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

use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service, Violation,
    ViolationKind,
};

use service_common::data_events::DeliveringDataEvents;
use service_common::validation::SubmittedEcho;
use std::collections::HashSet;
use std::sync::Arc;

use crate::state::cloudtrail_data_events::EventBusDataEvents;

/// The order this service lists an enumerated type's admissible values in, applied to
/// every refusal this file words.
pub mod enum_value_sets;

/// The order this service states the clauses of ONE refusal in: the members as the
/// validating walk found them, and within one member the two classes the refused
/// operation's own front door orders — the ceiling on the value's size and the
/// expression it must match — then the rest. The one statement of that order.
mod clause_order;

/// Which member positions of this model hold an ARN, and which of them this service words
/// the refusal of itself: reference data read off the model.
mod arn_valued_members;

/// Which values this service's front door admits for the DOT REPETITION this model writes for
/// a description: those that stay on one line, a `.` matching no line terminator.
mod single_line_values;

/// Where that reading is APPLIED: the modelled expressions of this model held to the whole
/// submitted value, at the request boundary and before any handler runs.
mod whole_value_patterns;

/// What this service answers instead of a length clause when the boundary refuses the ARN
/// of a dead-letter destination: the ARN-format refusal that member's form is checked with
/// wherever a handler writes it.
mod dead_letter_destination;

/// The one modelled requirement this service's front door declares and does not apply — the
/// minimum on the ARN of an event BUS's own dead-letter configuration — and how a request
/// whose only fault is that one is served.
mod unenforced_dead_letter_minimum;
/// Where this service reports a constraint one ELEMENT of a collection broke — at the member
/// the collection sat at, over the element shape's whole set — and how that clause is built.
mod collection_element_refusals;

/// How `PutTargets` is served so that the refusals this service words ITSELF about a
/// target's members — the keys of its maps, its path parameters and the parameter block its
/// own resource can have no use for — are answered in the order this API answers them, ahead
/// of the framework's constraint walk.
mod target_parameter_block_gate;

/// This front door's AUDIT leg: every control-plane call it serves is a management event of
/// this service, recorded in the account's event history where CloudTrail's `LookupEvents`
/// reads it.
pub mod management_events;

/// The error code this service answers an input-constraint violation with: the
/// `ValidationException` the framework itself would have chosen for this
/// `awsJson1_1` service — restated here because `override_refusal` replaces the
/// code and the message together, so rewording one without the other would
/// change which code a client branches on.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Render one constraint violation the way this service states it: the value
/// that was rejected, the member path it sat at, and the requirement it failed.
///
/// Every requirement but two is worded exactly as the framework words it:
///
/// * `@pattern` is reported as the expression this service PUBLISHES for the
///   member's shape, which for most of this model's shapes is the modelled
///   expression without the whole-value anchor pair the model wraps it in and for
///   the shapes this service publishes as declared is the model's own text, that
///   pair included (`crate::state::pattern_requirement`): a caller lifts that
///   expression out of the message and compiles it, so it is the one the service
///   advertises rather than a normalisation of it. The CHECK still uses the
///   model's pattern as written.
/// * an enum value set is listed in the order this service lists that type's values
///   in, which is not the order the model declares them in: the violations are
///   restated through [`enum_value_sets`] before they are worded, so the requirement
///   SENTENCE here stays the framework's.
///
/// `None` for a violation class this service has no wording for, which lets
/// [`constraint_envelope`] decline the whole refusal and keep the framework's
/// wording rather than invent a sentence ([`ViolationKind`] is
/// `#[non_exhaustive]`, so a class can be added upstream).
fn constraint_clause(violation: &Violation) -> Option<String> {
    let requirement = match &violation.kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => {
            format!("Member must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => {
            format!("Member must have length less than or equal to {max}")
        }
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        ViolationKind::Pattern(pattern) => crate::state::pattern_requirement(pattern),
        // The admissible set as it reached this clause: the ORDER was already
        // restated by [`constraint_envelope`] ([`enum_value_sets`]), so what is
        // left here is the framework's own sentence over it.
        ViolationKind::EnumValue(allowed) => {
            format!("Member must satisfy enum value set: [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    };
    // An absent member carries no value, and is reported as the null it was.
    let value = match &violation.kind {
        ViolationKind::MissingRequiredMember => None,
        _ => violation.value.as_deref(),
    };
    Some(crate::state::constraint_clause(
        &violation.path,
        value,
        &requirement,
    ))
}

/// The `ValidationException` message for a refusal: the count of violated
/// constraints over one clause per violation.
///
/// Every violation is restated as this service states it before it is worded
/// ([`enum_value_sets`]), which is where an enum's admissible set takes the order
/// this service lists that type's values in — one place, so every refusal this
/// file words carries it, whichever operation and member the request broke.
///
/// The clauses are stated in the order this service states them
/// ([`clause_order::as_this_service_states_them`]): the members as the validating
/// walk found them, and within ONE member the two classes the OPERATION's own front
/// door orders — the CEILING on the value's size and the EXPRESSION it had to match —
/// in that front door's order, then the rest. `operation` is the modelled name of the
/// operation the request was refused for, and is empty where that name is not known.
///
/// A constraint one ELEMENT of a collection broke is stated at the member the
/// collection sat at, over the element shape's whole set and quoting the
/// collection `quoted_collection` answers with ([`collection_element_refusals`]);
/// every other violation keeps its own clause and its own path.
///
/// `None` declines the whole refusal — see [`constraint_clause`].
fn constraint_envelope(
    operation: &str,
    violations: &[Violation],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    // A dead-letter destination's ARN states the ARN-format refusal its form is
    // checked with wherever a handler writes it, rather than the model's
    // minimum-length clause ([`dead_letter_destination`]).
    if let Some(refusal) = dead_letter_destination::form_refusal(violations) {
        return Some(refusal);
    }
    let mut clauses: Vec<String> = Vec::new();
    // An identical clause is stated ONCE: a clause grouped at a collection member names
    // that member, the collection it held and the whole set its elements must satisfy, so
    // two offending elements of one list — and two constraints one element broke — are one
    // validation error about one member. Recognised through a set rather than by rescanning
    // the clauses already collected, so the cost stays linear in the violation count.
    let mut stated: HashSet<String> = HashSet::new();
    for violation in clause_order::as_this_service_states_them(operation, violations) {
        let violation = enum_value_sets::as_this_service_states_it(violation);
        let clause =
            match collection_element_refusals::element_set_clause(&violation, quoted_collection) {
                Some(grouped) => grouped,
                None => constraint_clause(&violation)?,
            };
        if stated.insert(clause.clone()) {
            clauses.push(clause);
        }
    }
    if clauses.is_empty() {
        return None;
    }
    Some(crate::state::validation_envelope(&clauses))
}

/// `violation` with the clause's value half replaced by the value the caller
/// submitted, where the framework stored a rendering of its own there instead.
///
/// A constraint clause of this service states the value that was rejected,
/// VERBATIM and in full: the echo is the only place the service reports the
/// offending input back, so a caller comparing it against what it sent — one of
/// several names it submitted, say — must read its own bytes. The framework's
/// constraint walk stores two renderings that are not those bytes, and the tree's
/// two shared restorers answer them from the echo the collecting walk re-read out
/// of the same request — the same composition this tree's other services word
/// their clauses through, so no reading of a stored rendering is spelled twice:
///
/// * `validation_message::quoting_the_whole_submitted_value` — a value longer
///   than the walk's own echo ceiling is stored ELIDED, a prefix plus
///   `... [<n> bytes]`, which is wire text AWS never emits;
/// * `validation_message::quoting_the_submitted_collection` — a clause on a
///   COLLECTION member has no leaf of its own, and the only rendering the walk has
///   for one is its size.
///
/// Every other clause keeps the framework's own rendering, which already states
/// the bytes the caller submitted, and a value the echo walk could not render
/// (one past the bounds it states) keeps what was stored rather than losing the
/// clause.
fn quoting_the_submitted_value(violation: Violation, echo: SubmittedEcho) -> Violation {
    use ::service_common::validation_message::{
        quoting_the_submitted_collection, quoting_the_whole_submitted_value,
    };

    // A value the boundary walk WITHHELD — a `@sensitive` member's, which this
    // model declares for the credential members of a connection
    // (`smithy_query(query="shape",shape="CreateConnectionApiKeyAuthRequestParameters")`
    // reports `ApiKeyValue` sensitive) — stays withheld: the clause states the
    // constraint and no value, so neither restorer is asked to put such a value
    // into a message. The value half of every other clause is the caller's own
    // bytes, restored whole.
    if violation.sensitive {
        return violation;
    }
    let violation = quoting_the_whole_submitted_value(violation, &echo);
    quoting_the_submitted_collection(violation, echo)
}

/// The member POSITIONS the echo-collecting walk may visit for one request of this
/// service, stated from this model rather than taken from the shared default
/// (256).
///
/// A COLLECTION is quoted in a clause only when every one of its elements was
/// walked, so the ceiling has to cover the list whose printed form this service
/// reproduces: `PutEvents$Entries` is the one a client sends PAST its bound
/// without validating it first (`PutEventsRequestEntryList` is `@length` max 10,
/// and a batch an order of magnitude longer is what a client that checks nothing
/// builds), and every entry of such a batch costs one position per member it
/// carries plus one for the entry itself. A hundred entries over the ten members
/// an entry is printed with therefore need about eleven hundred, which this
/// covers with room for the rest of the request. Past it the framework's own
/// count summary stands, and what bounds the TEXT one clause holds is the
/// separate byte ceiling below.
const MAX_ECHO_POSITIONS: usize = 2048;

/// The largest value one clause of this service QUOTES: one leaf's own text, and the whole
/// printed form of one collection, alike.
///
/// A clause about the `Entries` list quotes the list PRINTED — every entry of it
/// with each of its ten printed members ([`crate::ops::put_events::PRINTED_ENTRY_MEMBERS`])
/// — and a client that validates nothing of its own sends whatever batch it built, which
/// recordings show echoed whole. The printed form of one entry carrying the members an
/// event needs runs to a couple of hundred characters, so a batch of a hundred of them is
/// tens of kilobytes: past this tree's shared ceiling (16 KiB), which is what the wording
/// needs lifting. The ceiling is stated with room for SEVERAL such renderings, because the
/// walk holds each entry's own printed form and each of its members beside the list's — the
/// list is the last position it records, so a ceiling that only just covered the list would
/// be spent before it got there.
///
/// It is a CONSTANT of this service rather than a function of the request —
/// past it the framework's own count summary stands — so a caller cannot size a refusal by
/// what it sends, whatever it puts in one entry's `Detail` (which this model bounds at a
/// megabyte per request, [`crate::state::MAX_ENTRY_SIZE_BYTES`]).
const MAX_QUOTED_VALUE_BYTES: usize = 256 * 1024;

/// One modelled operation, served so that a refusal of one of its members states
/// the value the caller submitted — in full, and for a COLLECTION member the
/// collection itself.
///
/// Why it exists: [`Service::override_refusal`] is handed the violations alone,
/// never the request they were found in, so a clause whose value the framework
/// elided or could not render ([`quoting_the_submitted_value`]) cannot be
/// completed there. Here the input can be re-read.
///
/// Nothing is re-implemented and no check is repeated in other words: the
/// violations and the echoes come from the tree's shared collecting walk
/// (`service_common::validation::refusing_violations_with_printed_echoes_over`,
/// which runs the protocol's own deserializer and the framework's own
/// `constraints::validate` and owns every bound on what one clause may quote), the
/// sentence from the one envelope builder this file uses for every refusal, and the
/// status and the envelope from the framework's refusal channel. A request this
/// wrapper does not refuse is handed to the generated operation, which owns
/// deserialize -> validate -> handle -> serialize and every modelled error. The
/// cost is DELIBERATE: an accepted request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to
/// an operation.
struct QuotingSubmittedValues<Op> {
    operation: Op,
}

impl<Op> QuotingSubmittedValues<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: Op) -> Self {
        Self { operation }
    }
}

impl<Op> ErasedOperation for QuotingSubmittedValues<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> smithy_server_runtime::BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        // The ONE thing here that needs this operation's own type: the walk reads the
        // request through the operation's input schema. It is SYNCHRONOUS, so it runs
        // before the future is built — which also keeps the protocol it borrows out of
        // that future (`&dyn ErasedServiceDefinition` is not `Sync`, so holding it across
        // an await would make the future non-`Send`) — and everything that follows it is
        // ONE copy for the whole service ([`quoting_the_values_the_request_carried`])
        // rather than one per operation served through this wrapper.
        //
        // The walk hands back TWO things: each violation with how a clause can
        // state the value it is about, and how every member POSITION of the
        // request renders — which is what a clause stated at a COLLECTION
        // member quotes, a value no violation carries
        // ([`collection_element_refusals`]). A `@sensitive` value renders as
        // the marker that stands for a withheld one, so a quoted collection
        // discloses none of the credential members this model declares, and a
        // MAP renders as the entries it holds, which is what a clause about a
        // map's own `@length` quotes and what one stated at a map member for a
        // constraint its VALUES broke quotes.
        let (collected, collections) =
            ::service_common::validation::refusing_violations_with_printed_mapped_echoes_redacting_quoting_up_to::<Op>(
                svc.definition().protocol(),
                req,
                MAX_ECHO_POSITIONS,
                crate::ops::put_events::PRINTED_ENTRY_MEMBERS,
                MAX_QUOTED_VALUE_BYTES,
            );
        // The values whose member's expression this front door accounts for differently from
        // the boundary walk above: a dot repetition admits a value only while it stays on one
        // line ([`whole_value_patterns`]). Read from the same request through this
        // operation's own input schema, and stated together with the walk's own clauses
        // below, so a request breaking both classes is ONE counted refusal.
        let unaccounted = whole_value_patterns::outside_the_applied_class::<Op>(svc, req);
        Box::pin(quoting_the_values_the_request_carried(
            svc,
            req,
            ctx,
            &self.operation,
            Op::NAME,
            Op::INPUT_SCHEMA,
            collected,
            collections,
            unaccounted,
        ))
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must
    /// not change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Serve one request whose values have already been walked: word the refusal this service
/// states for them, or hand the request to the operation behind this wrapper.
///
/// It names NO operation type — the operation arrives as the framework's own trait object and
/// its modelled name beside it — so ONE copy of this body serves every operation this service
/// wraps instead of one copy per operation. Nothing else about it is different from the body
/// it was lifted out of: the violations and the echoes are the walk's, the sentence the one
/// envelope builder's, and the status and envelope the framework's refusal channel's.
#[allow(clippy::too_many_arguments)]
async fn quoting_the_values_the_request_carried(
    svc: &dyn Service,
    req: &aws_smithy_runtime_api::http::Request,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    operation: &dyn ErasedOperation,
    name: &'static str,
    schema: &'static aws_smithy_schema::Schema,
    collected: Vec<(Violation, SubmittedEcho)>,
    collections: std::collections::HashMap<String, String>,
    unaccounted: Vec<(Violation, SubmittedEcho)>,
) -> aws_smithy_runtime_api::http::Response {
    let refused: Vec<Violation> = collected
        .into_iter()
        .map(|(violation, echo)| quoting_the_submitted_value(violation, echo))
        .collect();
    // The clauses the boundary walk found and the ones this service's own front door states
    // ([`whole_value_patterns`]) are ONE refusal: the members in the order the operation's
    // input shape declares them, and the clauses about one member left as they were
    // collected, because the order THIS service states two clauses of one member in is
    // applied where every refusal of this file takes it ([`clause_order`]).
    let unaccounted: Vec<Violation> = unaccounted
        .into_iter()
        .map(|(violation, echo)| quoting_the_submitted_value(violation, echo))
        .collect();
    let refused = ::service_common::unapplied_patterns::stated_together_keeping_clause_order(
        schema,
        refused,
        unaccounted,
    );
    // The one requirement this service DECLARES and does not APPLY is dropped
    // before anything is worded, so no refusal states it
    // ([`unenforced_dead_letter_minimum`]) — on the one operation it is unapplied
    // on, which is why the served operation's own name decides it.
    let applied = unenforced_dead_letter_minimum::applied(name, &refused);
    if let Some(message) = constraint_envelope(name, &applied, &|path| collections.get(path).cloned())
    {
        return svc.definition().refusal_response(
            aws_smithy_schema_server::ProtocolError::Invalid(applied),
            Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message,
            }),
            req,
        );
    }
    // A request the walk would have refused for that one requirement alone is served
    // with the member taken OUT of its body, which states the same configuration —
    // one naming no queue — and leaves every other requirement, the handler and the
    // modelled status to the framework's own sequence
    // ([`unenforced_dead_letter_minimum`]).
    let served = (applied.len() < refused.len())
        .then(|| unenforced_dead_letter_minimum::without_the_empty_dead_letter_arn(req))
        .flatten();
    // The answer is the operation's own, with the one member this
    // service's wire renames moved ([`WIRE_RENAMED_ERROR_SHAPES`]): every
    // other response, success or failure, is returned byte for byte.
    let answered = match served.as_ref() {
        Some(served) => operation.run(svc, served, ctx).await,
        None => operation.run(svc, req, ctx).await,
    };
    ::service_common::error_detail_member::with_renamed_detail_member(
        answered,
        &WIRE_RENAMED_ERROR_SHAPES,
        MODELLED_DETAIL_MEMBER,
        WIRE_DETAIL_MEMBER,
    )
}

/// The error shapes whose detail text this service's WIRE reports under a
/// different member from the one its model declares, and the two member names.
///
/// `AccessDeniedException` declares `message`
/// (`smithy_query(query="shape",shape="AccessDeniedException")`), and this
/// service's recorded answers carry that error's sentence under `Message` — the
/// member AWS's own authorization refusals use — while every other error of this
/// service reports it under `message`. A client reading an access refusal's
/// sentence must find it where the service puts it, so the ONE renaming of a
/// detail member (`service_common::error_detail_member`) moves it.
const WIRE_RENAMED_ERROR_SHAPES: [&str; 1] = ["AccessDeniedException"];

/// The member the framework's renderers and this service's handlers write a
/// refusal's sentence into, and the member the shapes above report it in.
const MODELLED_DETAIL_MEMBER: &str = "message";
const WIRE_DETAIL_MEMBER: &str = "Message";

/// The first URI path segment EVERY request to this service carries: the ROOT path.
///
/// This model is `awsJson1_1` and binds no `smithy.api#http` trait to any operation
/// (`smithy_query(query="digest",
/// model_path="services/service-com-amazonaws-eventbridge-awsevents/smithy-model/\
/// com-amazonaws-eventbridge-awsevents.json")` reports protocol `awsJson1_1` and no
/// `http` binding), so every EventBridge request is `POST /` with
/// `X-Amz-Target: AWSEvents.<Operation>` — the crate's `OPERATIONS.md`, "Wire
/// protocol". `emulator_server::ROOT_PATH_SEGMENT` is the framework's sentinel for
/// exactly that path.
///
/// It is claimed EXPLICITLY, rather than through the generated `ROUTE_PATH_SEGMENTS`
/// (EMPTY for a service with no http bindings, which claims EVERY path under the
/// signing name): the `events` signing name is shared with the EventBridge V2
/// endpoint, whose `rpcv2Cbor` requests arrive at
/// `POST /service/AWSEventsV2/operation/<Operation>`. Claiming every path would make
/// both services claim that request and the router would answer `500
/// AmbiguousService` — a code that exists in no AWS model — instead of serving it.
const OWN_PATH_SEGMENTS: &[&str] = &[emulator_server::ROOT_PATH_SEGMENT];

/// The OPERATION PREFIX this model's wire protocol publishes, normalised the way the
/// framework normalises a routing key: the part of `X-Amz-Target` before the first `.`,
/// lower-cased.
///
/// It is the LAST routing signal a request to this service can carry. A request whose
/// SigV4 scope the framework cannot read — one signed for a GLOBAL ENDPOINT, which is
/// signed with the SigV4A algorithm whose `Authorization` header the framework's scope
/// reader does not parse, and whose host is the endpoint's own
/// (`<endpoint id>.endpoint.events.amazonaws.com`) rather than this service's — resolves
/// to this prefix instead of to the signing name (`emulator_server::resolve_route_key`
/// reads the SigV4 scope, then a presigned scope, then this prefix, then the host), so
/// claiming the signing name alone leaves such a request claimed by NO service and
/// answered as a service that is not registered. A publication through a global endpoint
/// is a call of this service, and the member that addresses it (`PutEvents$EndpointId`)
/// is this model's own, so this service claims it and answers it from its own request
/// validation.
///
/// Claiming it contends with nothing: the only other models publishing an `AWSEvents.`
/// target are the LEGACY CloudWatch Events alias of this very service, which claims its
/// own sdkId-derived key and never this one, and the V2 endpoint, whose targets read
/// `AWSEventsV2.` and resolve to a different prefix.
const OWN_TARGET_PREFIX_KEY: &str = "awsevents";

/// Whether the request these `parts` came from matches a routing key this service answers
/// under — its SigV4 signing name or the operation prefix its wire protocol publishes
/// ([`OWN_TARGET_PREFIX_KEY`]) — AND the one URI path that protocol publishes
/// ([`OWN_PATH_SEGMENTS`]).
///
/// `emulator_server::can_handle_based_on_route_key_and_path` is the agent-immutable
/// owner of that rule, and it is CALLED here rather than re-implemented: the request's
/// route key must match the key passed AND its first URI path segment must
/// be one of the segments passed, by exact segment equality. The keys are tried in turn
/// through that one predicate, so each is matched by the framework's own resolution
/// rather than by a second reading of the request here.
///
/// The helper takes a whole `http::Request` while [`Service::can_handle`] is handed only
/// the request's parts, so the two things it reads — the URI and the headers — are
/// re-presented to it as a bodiless request. It reads neither the body nor the method, so
/// nothing it decides on is missing.
///
/// Each key is matched by its own call, which resolves the request's routing key once per
/// key rather than once per request. That is the deliberate trade: resolving the key here
/// instead (`emulator_server::resolve_route_key`) and comparing it against both keys would
/// resolve it once, but would leave this file re-implementing the path-segment half of the
/// framework's rule, which is the half that keeps this service out of the V2 endpoint's path
/// space. Two resolutions of one request's headers cost a few header reads and no allocation
/// past the key itself.
fn claims_route_key_and_root_path(parts: &http::request::Parts) -> bool {
    let Ok(mut request) = http::Request::builder()
        .uri(parts.uri.clone())
        .body(bytes::Bytes::new())
    else {
        return false;
    };
    *request.headers_mut() = parts.headers.clone();
    [crate::ROUTE_KEY, OWN_TARGET_PREFIX_KEY].iter().any(|key| {
        emulator_server::can_handle_based_on_route_key_and_path(&request, key, OWN_PATH_SEGMENTS)
    })
}

/// The `com-amazonaws-eventbridge-awsevents` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each served AUDITED —
    /// every control-plane call of this service is a management event of
    /// `events.amazonaws.com`, recorded where CloudTrail's `LookupEvents` reads it
    /// ([`management_events::audited_table`]) — and each wrapped in
    /// [`QuotingSubmittedValues`], with the audited call INSIDE, so a refusal of a
    /// collection member still states the collection the request carried. Keyed by the
    /// routing key the protocol resolves — the key the generated table uses — and built
    /// from the SAME shared engine, so a wrapped operation reads and writes the one
    /// store. Held on the service because [`Service::override_operation`] hands back a
    /// borrow of `self`.
    quoting_submitted_values: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // Every modelled operation but the publication, each constructed from this same
        // shared engine and served behind the audit recorder inside the refusal wrapper.
        let mut quoting_submitted_values = management_events::audited_table(&engine);
        // This service's DATA plane: publishing an event acts on the CONTENTS of an
        // event bus, which CloudTrail records as a data event of that bus rather
        // than as a management event of the account. So the publication is served
        // behind the wrapper that DELIVERS the record its handler holds, into the
        // bucket of every trail whose event selectors admit it (see
        // [`crate::state::cloudtrail_data_events`]). That wrapper is OUTERMOST,
        // because the record names the request the CALLER was answered under and
        // that id exists only once the response has been rendered. A publication is
        // still a call of this service, so its refusals state the entries the
        // request carried exactly as every row above does, through the same inner
        // wrapper.
        let data_events = Arc::new(EventBusDataEvents::new(Arc::clone(&engine)));
        quoting_submitted_values.add_operation(
            <crate::ops::put_events::PutEvents<::engine::InMemoryEngine> as Operation>::NAME,
            ::std::boxed::Box::new(DeliveringDataEvents::new(
                QuotingSubmittedValues::new(crate::ops::put_events::PutEvents::new(Arc::clone(
                    &engine,
                ))),
                data_events,
            )) as ::std::boxed::Box<dyn ErasedOperation>,
        );
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            quoting_submitted_values,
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

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `events` — a signing name it SHARES with the
        // EventBridge V2 endpoint (`services/service-com-amazonaws-eventbridgev2-\
        // awseventsv2`, `aws.auth#sigv4` name `events`, endpointPrefix `eventsv2`) and
        // with the LEGACY CloudWatch Events model of this very service. Claiming on the
        // signing name alone makes several services claim one request, which the router
        // answers `500 AmbiguousService` instead of serving any of them.
        //
        // So the claim is narrowed to this service's own request space: the route key
        // AND the single URI path its `awsJson1_1` wire protocol publishes (`POST /`),
        // leaving the V2 endpoint's `rpcv2Cbor` path space to that service. The legacy
        // CloudWatch Events crate — same shape, version, protocol, endpoint prefix and
        // signing name, a strict SUBSET of this model's operations — claims nothing, so
        // this service owns the `events` key deterministically.
        //
        // The key is this service's signing name OR the operation prefix its wire
        // protocol publishes, which is what a request signed for a GLOBAL ENDPOINT
        // resolves to — see [`OWN_TARGET_PREFIX_KEY`].
        claims_route_key_and_root_path(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Serve the operation the generated routing table names, through the
        // wrapper that lets a refusal of a collection member state the collection
        // the request carried (see [`QuotingSubmittedValues`]). The routing
        // DECISION is not overridden: the key is resolved by the model's own
        // protocol, and a request the table cannot serve is declined here so the
        // framework's routing-error path stays exactly as it was.
        let operation = self.definition().protocol().routing_key(req).ok()?;
        self.definition().routing_table().get(operation)?;
        self.quoting_submitted_values.get(operation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // This service states a constraint violation through the one builder in
        // `crate::state`, which is also what a handler enforcing an unmodelled
        // constraint reaches, so a refusal found at the boundary and one found in a
        // handler read identically. The requirement sentences are the framework's
        // own, save for the two [`constraint_clause`] states otherwise, and the
        // clauses are stated in this service's order ([`constraint_envelope`]).
        //
        // The code stays `ValidationException` (HTTP 400), which is what the
        // framework would have answered; `override_refusal` replaces the code and
        // the message together, so it is restated rather than changed.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                // This seam is handed the violations ALONE, never the request they
                // were found in, so no collection of that request can be quoted
                // here: a constraint one element of a collection broke keeps the
                // framework's own clause about the element rather than being
                // grouped without the value AWS states beside it
                // ([`collection_element_refusals`]). Every refusal of a modelled
                // operation is worded in the wrapper above, which holds the
                // request; what reaches here is a refusal found after it
                // (a body the collecting walk could not read at all).
                // The served operation is not known here, so the clauses about one
                // member take this API's usual order ([`clause_order`]).
                message: constraint_envelope("", violations, &|_| None)?,
            }),
            _ => None,
        }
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
