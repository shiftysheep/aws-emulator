// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-applicationautoscaling-anyscalefrontendservice` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE: the key and the handler stay the generated
//!   table's, but each operation is served through [`WithSubmittedValues`], so a request
//!   refused before the handler runs echoes the value the CALLER submitted — including a
//!   list-valued member, which the framework's walk can only summarise as `<n> items` — and
//!   is held to every `@pattern` this service's model declares, including the expressions the
//!   framework's own walk declares and cannot apply, each quoted as the expression this
//!   service publishes, and each clause stated as the layer that words it does.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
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

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{constraints, ProtocolError};
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The error code a constraint failure is named by: the one the framework's own refusal
/// channel picks for this service's protocol, restated here because a chosen [`Refused`]
/// replaces the code and the message TOGETHER — a client branches on the code, so one
/// without the other is worse than neither.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Whether IAM lets a request perform the action it names — the decision taken ahead of
/// every operation of this service.
mod authorization;

/// The members this service publishes a narrower expression for than their modelled shape
/// declares.
mod published_patterns;

/// The structures a request body of this service carries BELOW the input's own members, whose
/// members carry expressions of their own.
mod nested_body_shapes;

/// The `com-amazonaws-applicationautoscaling-anyscalefrontendservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`WithSubmittedValues`]. Keyed by the routing key the protocol resolves — the key
    /// the generated table uses — and built from the SAME shared engine, so a wrapped
    /// operation reads and writes the one store.
    with_submitted_values: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`WithSubmittedValues`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(WithSubmittedValues::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                    ::std::sync::Arc::clone(&$engine),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut with_submitted_values = OperationRoutingTable::new();
        wrap_operations!(
            with_submitted_values,
            engine,
            delete_scaling_policy::DeleteScalingPolicy,
            delete_scheduled_action::DeleteScheduledAction,
            deregister_scalable_target::DeregisterScalableTarget,
            describe_scalable_targets::DescribeScalableTargets,
            describe_scaling_activities::DescribeScalingActivities,
            describe_scaling_policies::DescribeScalingPolicies,
            describe_scheduled_actions::DescribeScheduledActions,
            get_predictive_scaling_forecast::GetPredictiveScalingForecast,
            list_tags_for_resource::ListTagsForResource,
            put_scaling_policy::PutScalingPolicy,
            put_scheduled_action::PutScheduledAction,
            register_scalable_target::RegisterScalableTarget,
            tag_resource::TagResource,
            untag_resource::UntagResource,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            with_submitted_values,
        }
    }
}

/// One modelled operation, served so that a refusal of a modelled CONSTRAINT echoes the
/// value the caller submitted.
///
/// An AWS constraint-validation message is built from the request — `1 validation error
/// detected: Value '<value>' at '<member path>' failed to satisfy constraint:
/// <requirement>` — so the value between the quotes is part of the rule rather than prose.
/// The framework's walk stores a RENDERING of that value on each violation, and for a
/// collection it has only the count (`<n> items`): a clause on `DescribeScalableTargets`'
/// `ResourceIds` (`@length` max 50) therefore reports `Value '51 items'` where AWS reports
/// the fifty-one resource ids. The framework's `override_refusal` seam cannot fix that —
/// it is handed the violations alone, never the request they came from — so the restoring
/// step happens here, per operation, where the input can be re-read.
///
/// The same request answers the other half of a clause stated at a COLLECTION member: a
/// constraint one of a list's ELEMENTS broke is reported by the framework at that element and
/// by AWS at the list, whose clause quotes the whole list the member held — which no violation
/// carries ([`refusal_message`]).
///
/// The other difference this wrapper restores is in the REQUIREMENT half, and is about the
/// member's constraint rather than about the request: a `@pattern` is quoted as the service
/// publishes the expression ([`as_published`]).
///
/// Nothing else is re-implemented, and no check is repeated with different words: the
/// violations come from the framework's own machinery (the protocol's deserializer and
/// `constraints::validate` over the built input), the sentence from the framework's own
/// `constraints::envelope`, and the code and status from the framework's refusal channel.
/// A request this wrapper does not refuse is handed to the generated
/// [`ErasedOperation::run`], which owns deserialize -> validate -> handle -> serialize,
/// telemetry and every modelled error. The cost is DELIBERATE: a valid request's body is
/// read twice, once here and once in the operation's own sequence, because the framework
/// hands no already-built input to an operation.
struct WithSubmittedValues<O, Eng> {
    operation: O,
    /// The shared engine, so the authorization gate can read the IAM and STS stores the
    /// decision is made from, and this service's own store for the target a request
    /// addresses. The framework hands `run` the SERVICE, which holds the engine behind an
    /// engine-erased accessor, so the gate reaches it through here.
    engine: Arc<Eng>,
}

/// The expressions this service publishes exactly as the model declares them, anchors
/// included, keyed by the expression itself — what a service publishes belongs to the SHAPE,
/// so one row reaches every member targeting it.
///
/// One row: `AmazonResourceName`, the shape the tagging family's `ResourceARN` targets
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#AmazonResourceName")`).
/// Its expression is an ARN grammar rather than a character class, and its `^` and `$` are part
/// of what the service publishes for it: a caller that compiles the quoted expression to check
/// an ARN before sending it must get the whole-value grammar, which an unanchored rendering is
/// not. Every other expression of this model is published without the pair ([`as_published`]).
const PUBLISHED_AS_DECLARED: &[&str] =
    &[r"^arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+$"];

/// A `@pattern` requirement quoted as the expression this service PUBLISHES.
///
/// A Smithy `@pattern` is a find, so a model that requires the whole value to match writes
/// the expression with `^` and `$` around it; for nearly every member of this service those
/// anchors are the model's wrapping and not part of the grammar a value has to satisfy, so a
/// refusal quotes the expression without them ([`service_common::validation::unanchored`],
/// which is where that one reading lives) — except for the expressions the service publishes
/// as declared ([`PUBLISHED_AS_DECLARED`]).
/// The CHECK is still against the pattern as the model declares it: only the rendering
/// changes, and it changes for EVERY `@pattern` member of this service rather than for one
/// operation's — the one a member the walk reported broke, and the one nested in the
/// constraint set a COLLECTION member's clause states.
fn as_published(declared: &str) -> String {
    if PUBLISHED_AS_DECLARED.contains(&declared) {
        return declared.to_string();
    }
    service_common::validation::unanchored(declared)
}

/// `violation` as the request validator in FRONT of this service states it: a value carrying a
/// character that validator will not put in a sentence is reported by its MEMBER alone.
///
/// A constraint clause normally echoes the value it refused — `Value '<value>' at '<member>'
/// failed to satisfy constraint: <requirement>`. That validator states `Value at '<member>' …`
/// instead for a value carrying an unprintable character, naming the member and the requirement
/// and nothing of the value; the characters it will still state are the printable ones plus the
/// three whitespace characters these models' own expressions name (tab, carriage return, line
/// feed), each of which has a text form a sentence can carry.
///
/// Nothing but the ECHO changes: the member path, the requirement and the envelope stay the
/// framework's own, and the clause is still rendered by
/// [`constraints::Violation::message`] — which states no value for a violation flagged as one
/// whose value may not be shown, which is exactly this case.
fn quoting_only_a_statable_value(violation: &constraints::Violation) -> constraints::Violation {
    let statable = violation
        .value
        .as_deref()
        .is_none_or(|value| value.chars().all(can_be_stated));
    if statable {
        return violation.clone();
    }
    constraints::Violation {
        path: violation.path.clone(),
        kind: violation.kind.clone(),
        value: None,
        sensitive: true,
    }
}

/// `violation` as THIS SERVICE states it: the value exactly as submitted for a member the
/// service itself words a clause about ([`SERVICE_WORDED_MEMBER`]), and the request validator's
/// own wording for every other member ([`quoting_only_a_statable_value`]).
fn quoting_the_value_this_service_states(
    violation: &constraints::Violation,
) -> constraints::Violation {
    if names_a_service_worded_member(&violation.path) {
        return violation.clone();
    }
    quoting_only_a_statable_value(violation)
}

/// The member whose constraint clause this SERVICE words rather than the request validator in
/// front of it: the resource id, which is the member the service itself parses into the
/// resource a request addresses, and whose clause therefore states the value exactly as
/// submitted — a control character in it included.
const SERVICE_WORDED_MEMBER: &str = "resourceId";

/// Whether the member a violation's `path` names is [`SERVICE_WORDED_MEMBER`], at the input's
/// own members or inside a collection of them.
fn names_a_service_worded_member(path: &str) -> bool {
    path.split('.')
        .next()
        .is_some_and(|member| member == SERVICE_WORDED_MEMBER)
}

/// Whether a clause can carry `character` as part of the value it echoes: anything but a
/// character a sentence has no form for — a control character, or a code point Unicode
/// permanently reserves as a NON-character (`U+FDD0`–`U+FDEF` and the last two code points of
/// every plane) — with the three whitespace control characters these models' own expressions
/// name kept, each of which does have a text form.
fn can_be_stated(character: char) -> bool {
    /// The contiguous block of non-characters inside the Arabic Presentation Forms-A block.
    const RESERVED: std::ops::RangeInclusive<u32> = 0xFDD0..=0xFDEF;
    /// The last two code points of a plane: `…FFFE` and `…FFFF`, non-characters in every one.
    const LAST_TWO_OF_A_PLANE: u32 = 0xFFFE;

    let code_point = u32::from(character);
    let noncharacter =
        RESERVED.contains(&code_point) || code_point & LAST_TWO_OF_A_PLANE == LAST_TWO_OF_A_PLANE;
    !noncharacter && (!character.is_control() || matches!(character, '\t' | '\r' | '\n'))
}

/// The `@pattern` the model declares on `PolicyName`, as the MODEL declares it
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#PolicyName")`).
///
/// `\p{Print}` is the POSIX compatibility property, which is the printable 7-bit characters —
/// `[\x20-\x7E]`, every graphic character and the space — so the expression admits a non-empty
/// value of those and nothing else. Neither regular-expression engine this tree reaches reads
/// that property name, which is why the class it names is stated as a predicate over the value
/// ([`PRINTABLE_CLASS`]) rather than matched; what a CLAUSE quotes is still this declared
/// expression, so the requirement a refusal publishes is the model's own.
const POLICY_NAME_PATTERN: &str = r"^\p{Print}+$";

/// Which values [`POLICY_NAME_PATTERN`] admits, read as one pass over the value.
const PRINTABLE_CLASS: service_common::unapplied_patterns::AdmittedValues = |value| {
    /// The first and the last character the POSIX `print` class holds: the space and the
    /// tilde.
    const PRINTABLE: std::ops::RangeInclusive<char> = ' '..='~';

    !value.is_empty() && value.chars().all(|character| PRINTABLE.contains(&character))
};

/// The class this service's validator holds a member to where the engines behind `@pattern`
/// read neither the expression the model declares nor a respelling of it, keyed by that
/// expression.
///
/// One entry, and the model is what put it there: `PolicyName`'s expression names a character
/// class by a POSIX property name, which no engine here compiles, so without this the
/// requirement the model publishes for that member would reach no request —
/// `service_common::unapplied_patterns` leaves an expression nothing can evaluate SATISFIED,
/// the framework's own treatment. Every other expression of this service's model is read by
/// one of those engines and is applied as written, which is why no other entry belongs here.
fn applied_class(declared: &str) -> Option<service_common::unapplied_patterns::AdmittedValues> {
    (declared == POLICY_NAME_PATTERN).then_some(PRINTABLE_CLASS)
}

/// The member every error shape of this service carries its text in, as the model declares it
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ValidationException")`:
/// `Message`).
const MESSAGE_MEMBER: &str = "Message";

/// The error shape a refusal reached before any handler runs names, and the only one of this
/// service's model that such a refusal can name: the constraint channel answers
/// [`VALIDATION_EXCEPTION`], which the model declares with a `Message` member. An
/// authorization refusal names a shape this model does NOT declare, so its body is left as the
/// renderer wrote it.
const MODELLED_REFUSAL_SHAPES: &[&str] = &[VALIDATION_EXCEPTION];

/// `rendered` with the refusal's text under the member this service's error shapes DECLARE,
/// beside the one the protocol's pre-dispatch envelope writes it under.
///
/// A refusal reached before any handler runs is rendered from the protocol's own synthetic
/// error shape, whose detail member is the Smithy default spelling (`message`), while every
/// error shape THIS service's model declares carries its text in [`MESSAGE_MEMBER`] — so a
/// client reading the member the model documents finds nothing in a pre-handler refusal, and
/// one reading the protocol's finds nothing in a modelled one. Both members carry the refusal
/// here, each worded by the layer that owns it: the synthetic member carries the clause the
/// request validator in front of this service states, and this one the clause the SERVICE
/// states, which differ only in the value half of a clause about a member the service words
/// itself ([`quoting_the_value_this_service_states`]).
///
/// The rewrite itself is the shared one ([`service_common::error_detail_member`], the home for
/// writing a member the rendering layer had no value for): it is non-destructive, so a member a
/// handler already serialized keeps the text THAT handler stated, it corrects the advertised
/// length, and it touches only a body whose `__type` names a shape this service's model
/// declares ([`MODELLED_REFUSAL_SHAPES`]).
fn stating_the_modelled_message(rendered: RtResponse, message: &str) -> RtResponse {
    service_common::error_detail_member::with_error_body_members(
        rendered,
        MODELLED_REFUSAL_SHAPES,
        &[(MESSAGE_MEMBER, message)],
    )
}

impl<O, Eng> WithSubmittedValues<O, Eng> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O, engine: Arc<Eng>) -> Self {
        Self { operation, engine }
    }
}

impl<O, Eng> ErasedOperation for WithSubmittedValues<O, Eng>
where
    O: Operation + ErasedOperation,
    Eng: Send + Sync + 'static,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one block:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the
            // await below would make this future non-`Send`.
            let (refused, service_worded, submitted_lists) = {
                let protocol = svc.definition().protocol();
                let (walked, submitted_lists) =
                    service_common::validation::refusing_violations_with_lists::<O>(protocol, req);
                // The expressions the walk above DECLARES and cannot apply, applied: a
                // `@pattern` the engine that walk validates with will not compile is treated
                // there as satisfied, so the requirement the model states for such a member
                // would otherwise reach no request at all
                // ([`service_common::unapplied_patterns`]).
                // Over the input's own members AND the members of the structures its body nests
                // under them, which a walk over the input schema alone cannot name
                // ([`nested_body_shapes`]): a metric a policy tracks is described several levels
                // down inside those structures, and each of its members carries the expression
                // its own shape declares exactly as a top-level member does.
                let nested = nested_body_shapes::of(O::NAME);
                let unapplied = service_common::unapplied_patterns::unapplied_violations_under::<O>(
                    protocol, req, nested,
                );
                // And the expression neither engine READS, applied as the class it names
                // ([`applied_class`]).
                let outside: Vec<constraints::Violation> =
                    service_common::unapplied_patterns::violations_outside_the_applied_class::<O>(
                        protocol,
                        req,
                        applied_class,
                        nested,
                    )
                    .into_iter()
                    .map(|(violation, _echo)| violation)
                    .collect();
                // One request breaking an expression the walk applies AND one it skips is still
                // ONE counted refusal, with each clause stated where its member sits.
                let stated = service_common::unapplied_patterns::stated_together(
                    O::INPUT_SCHEMA,
                    walked,
                    unapplied,
                );
                let stated = service_common::unapplied_patterns::stated_together(
                    O::INPUT_SCHEMA,
                    stated,
                    outside,
                );
                // And the member whose published expression is narrower than the one its
                // modelled shape declares, held to the one this service publishes: the clause
                // the declared expression would have stated for it is dropped, so one broken
                // expression is stated once ([`published_patterns`]).
                let narrowed = if published_patterns::declares(O::NAME) {
                    published_patterns::violations(
                        O::NAME,
                        &service_common::validation::submitted_request_leaves::<O>(protocol, req),
                    )
                } else {
                    Vec::new()
                };
                let stated: Vec<constraints::Violation> = stated
                    .into_iter()
                    .filter(|violation| {
                        !matches!(violation.kind, constraints::ViolationKind::Pattern(_))
                            || !published_patterns::restates(O::NAME, &violation.path)
                    })
                    .collect();
                let stated = service_common::unapplied_patterns::stated_together(
                    O::INPUT_SCHEMA,
                    stated,
                    narrowed,
                );
                // A clause naming an enumerated type's admissible set lists that set in the
                // order the validator's own table of those values is walked, which is
                // neither the order the model declares them in nor a sorted one
                // ([`crate::state::enum_value_sets`]).
                let stated: Vec<constraints::Violation> = stated
                    .iter()
                    .map(crate::state::enum_value_sets::listing_the_value_set)
                    .collect();
                // The same clauses as each of the two layers that can word them states them:
                // the request validator in front of this service, which withholds a value it
                // has no sentence form for ([`quoting_only_a_statable_value`]), and this
                // service itself, which states the value as submitted for the member it words
                // a clause about ([`quoting_the_value_this_service_states`]).
                let refused: Vec<constraints::Violation> = stated
                    .iter()
                    .map(quoting_only_a_statable_value)
                    .collect();
                let service_worded: Vec<constraints::Violation> = stated
                    .iter()
                    .map(quoting_the_value_this_service_states)
                    .collect();
                (refused, service_worded, submitted_lists)
            };
            if let Some(rendered) = refusal_answer(
                svc,
                req,
                refused,
                &service_worded,
                O::INPUT_SCHEMA,
                &submitted_lists,
            ) {
                return rendered;
            }
            // The authorization gate, ahead of the handler: whether the caller may perform
            // the action at all is a fact of the CREDENTIAL the request presented and the IAM
            // policies in force on the principal it speaks for, not of the store the handler
            // would read ([`authorization::authorize`]). It is asked AFTER the request has
            // been read, because the condition keys IAM decides a grant by are members OF
            // that request.
            if let Some(denied) = authorization_refusal(&*self.engine, svc, req, ctx, O::NAME) {
                return denied;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// This service's answer to a request the clauses in `refused` refuse, or `None` for a request
/// it accepts.
///
/// The body states the refusal TWICE, once per layer that can word a clause about it: the
/// protocol's pre-dispatch envelope writes the request validator's wording under its own
/// synthetic detail member, and [`stating_the_modelled_message`] writes this service's wording
/// under the member its error shapes declare. `service_worded` is the same clause set as
/// `refused`, worded by the service rather than by the validator in front of it, so the two
/// differ only in the value half of a clause about a member the service words itself.
///
/// Takes the operation's `input_schema` as a value rather than being generic over the
/// operation, so the one copy of this answer serves every operation of this service instead of
/// one copy per operation inside [`ErasedOperation::run`].
fn refusal_answer(
    svc: &dyn Service,
    req: &RtRequest,
    refused: Vec<constraints::Violation>,
    service_worded: &[constraints::Violation],
    input_schema: &'static Schema,
    submitted_lists: &HashMap<String, String>,
) -> Option<RtResponse> {
    let message = refusal_message(req, &refused, input_schema, submitted_lists)?;
    let modelled = refusal_message(req, service_worded, input_schema, submitted_lists)
        .unwrap_or_else(|| message.clone());
    let rendered = svc.definition().refusal_response(
        ProtocolError::Invalid(refused),
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
        }),
        req,
    );
    Some(stating_the_modelled_message(rendered, &modelled))
}

/// The member every operation that takes a `TagMap` names it by, as the API spells it on the
/// wire.
const TAGS_MEMBER: &str = "tags";

/// The `ValidationException` message a request refused BEFORE any handler ran is stated with,
/// or `None` for a request this service accepts.
///
/// Two sets of clauses go into one sentence. The framework's own constraint walk reaches every
/// modelled constraint it can — but NOT a map's keys, and it states a map's values as the
/// element it found them at (`tags.<key>`) rather than as the member a map constraint belongs
/// to. A tag map is therefore judged here, by the one reading of `TagKey`'s and `TagValue`'s
/// lengths this service has ([`crate::state::tag_constraints`]), and its clauses are stated
/// beside whatever else the walk found, inside the one envelope both use.
///
/// The walk's own clauses are grouped before they are stated: a constraint one ELEMENT of a
/// list-valued member broke is reported by the walk at that element
/// (`<member>.<position>.member`) with the one constraint that failed, where AWS states it at
/// the LIST member, quotes the whole list the member held and nests the element shape's WHOLE
/// declared constraint set. `submitted_lists` is that rendering, read from the same walk the
/// violations came from, and the element set is read off `input_schema`; both the grouping and
/// the sentence are the shared ones
/// ([`service_common::validation_message::aws_validation_clauses_over_collections_quoting`]),
/// which is also where the clause this service's own tag-key list refusal states comes from, so
/// one collection cannot be worded two ways.
fn refusal_message(
    req: &RtRequest,
    refused: &[constraints::Violation],
    input_schema: &'static Schema,
    submitted_lists: &HashMap<String, String>,
) -> Option<String> {
    let tags = submitted_tags(req);
    let tag_clauses = crate::state::tag_constraints::tag_map_length_clauses(
        TAGS_MEMBER,
        tags.iter().map(|(key, value)| (key.as_str(), value.as_str())),
    );
    // A violation the walk found INSIDE the tag map is one of the clauses above, stated as
    // the member rather than as the entry, so it is not stated twice.
    let walked: Vec<constraints::Violation> = refused
        .iter()
        .filter(|violation| !names_a_tag_entry(&violation.path.to_string()))
        .cloned()
        .collect();
    let mut clauses =
        service_common::validation_message::aws_validation_clauses_over_collections_quoting(
            &Refusal::Invalid(walked),
            &[input_schema],
            as_published,
            |collection| submitted_lists.get(collection).cloned(),
            |_| None,
        );
    clauses.extend(tag_clauses);
    service_common::validation_message::envelope_over(&clauses)
}

/// Whether a violation's member path names an ENTRY of the tag map — the clause the renderer
/// above states as the member instead.
///
/// The map member itself is not an entry: a violation the walk reaches at `tags` is about the
/// map rather than about a key or a value of it — an absent `@required` map, or a map outside a
/// bound of its own — and this seam restates none of those, so each keeps the framework's own
/// clause.
fn names_a_tag_entry(path: &str) -> bool {
    path.starts_with(&format!("{TAGS_MEMBER}."))
}

/// The `Tags` map the request carries, as `(key, value)` pairs — empty for a request that
/// carries none, or whose body is not an object.
///
/// Read from the request document, which is where the member a map constraint belongs to lives:
/// the framework's walk hands this seam the violations alone, never the request they came from.
/// A body that does not MENTION the member carries none, which is answered without parsing it:
/// most operations of this service take no tag map at all.
fn submitted_tags(req: &RtRequest) -> Vec<(String, String)> {
    const TAGS_WIRE_MEMBER: &[u8] = b"\"Tags\"";

    let Some(body) = req.body().bytes() else {
        return Vec::new();
    };
    if !body
        .windows(TAGS_WIRE_MEMBER.len())
        .any(|window| window == TAGS_WIRE_MEMBER)
    {
        return Vec::new();
    }
    let Some(document) = serde_json::from_slice::<serde_json::Value>(body).ok() else {
        return Vec::new();
    };
    document
        .get("Tags")
        .and_then(serde_json::Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// This service's `AccessDeniedException` response for a request whose caller the IAM
/// policies in force do not permit to perform the action it named, or `None` when they do.
///
/// `operation` is the operation's own name ([`Operation::NAME`]), which is the action the
/// request asked for; the request DOCUMENT is read for the members IAM's condition keys come
/// from — an awsJson request carries them in its body, and a body that is no object carries
/// none, which is decided as a request that names neither a namespace nor a dimension.
///
/// The code and the status are this service's own, held once for every refusal about the
/// caller's ACCESS ([`crate::state::wire_refusals::ACCESS_DENIED_CODE`] and its status), and
/// the sentence is IAM's ([`authorization::Denied::message`]). The envelope is the
/// protocol's, so this refusal is rendered exactly like every other pre-dispatch one: the
/// code and the message the renderer would otherwise pick are REPLACED, and it is rendered
/// from an empty violation list because an authorization refusal names no member of the
/// request.
fn authorization_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
    operation: &str,
) -> Option<RtResponse> {
    let document = req
        .body()
        .bytes()
        .and_then(|body| serde_json::from_slice::<serde_json::Value>(body).ok())
        .unwrap_or(serde_json::Value::Null);
    let refusal = authorization::authorize(engine, ctx, operation, &document).err()?;
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: crate::state::wire_refusals::ACCESS_DENIED_CODE.to_string(),
            message: refusal.message(),
        }),
        req,
    ))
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
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in
        // [`WithSubmittedValues`] so a constraint refusal echoes the submitted value. A
        // key the model does not name resolves to `None` here exactly as it does in the
        // generated table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.with_submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording, which is what this service wants: the only thing it changes
        // about a constraint refusal is which value the clause echoes, and that
        // needs the request — which this seam is not handed, and
        // [`WithSubmittedValues`] answers before the walk reaches here.
        let _ = refusal;
        None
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

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained `wrap_operations!` list is the WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-applicationautoscaling-anyscalefrontendservice.json"
    );

    /// RULE applied to the whole surface: every operation the model declares is served
    /// behind [`WithSubmittedValues`], under the same key the generated routing table is
    /// keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to `wrap_operations!` fails here instead of silently
    /// echoing a summarised value in a refusal — and a key spelled differently from the
    /// generated table's fails here instead of silently never being reached by
    /// `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_with_its_submitted_values() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            operations.len() > 10,
            "case the model's surface: expected this service's operations, got {operations:?}"
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.with_submitted_values.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind \
                 WithSubmittedValues; this one is missing from wrap_operations!, so a \
                 constraint refusal of it echoes the framework's summary of a value instead \
                 of the value the caller submitted"
            );
        }
    }
}
