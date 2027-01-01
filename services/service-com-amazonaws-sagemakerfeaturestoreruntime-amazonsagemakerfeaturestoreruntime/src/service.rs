// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE. The routing DECISION is still the model's: this
//!   service serves the operation the generated table names, through a wrapper that states
//!   the refusal of a request the model's own constraints reject — the clause a constraint
//!   broken by a list's ELEMENTS earns, the value half each clause quotes, and the one
//!   modelled expression the framework's boundary declares and does not apply — none of
//!   which the `override_refusal` seam can state, because it never sees the request. See
//!   [`stated_refusal`] and "How a clause on a LIST member states its value" below.
//! - `override_refusal` — EDITED HERE. A request refused for violating a modelled
//!   `@pattern` reports that pattern as the EXPRESSION this service PUBLISHES for the
//!   member's shape. Everything else about the refusal —
//!   the envelope, the clause, the echoed value, the error code — stays the
//!   framework's. See "How a `@pattern` is reported" below.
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
//!
//! # How a `@pattern` is reported
//!
//! A constraint-violation message is BUILT FROM THE REQUEST —
//! `N validation error(s) detected: Value '<what was sent>' at '<member path>' failed to
//! satisfy constraint: <requirement>` — and for a `@pattern` the requirement states the
//! expression this service PUBLISHES for the member's SHAPE, which is the modelled
//! expression less the whole-value anchoring the Smithy export writes around it. How much
//! of that anchoring the published expression carries differs per shape and cannot be read
//! off the text, because every one of them is spelled `^…$` in the model, so it is
//! reference data about the shape
//! ([`::service_common::validation::unanchored_at_the_open_where_published`], this tree's
//! home for that keying):
//!
//! * the `$` that CLOSES an expression is dropped for every shape this model declares — it
//!   is how a Smithy `@pattern`, which is a find rather than a total match, is made total
//!   at that end, not part of the grammar a caller has to satisfy;
//! * the `^` that OPENS one is dropped for the shapes listed in
//!   [`PUBLISHED_UNANCHORED_AT_THE_OPEN`] — this model publishes `FeatureGroupNameOrArn`
//!   that way (the feature group name of all seven operations, whether it arrives as an
//!   `@httpLabel` or nested inside a batch entry) and `FeatureName` with its opening anchor
//!   kept.
//!
//! `ValueAsString`'s `.*` carries no anchor at either end and is therefore reported exactly
//! as declared. [`as_this_service_quotes_it`] states the rendering once, for every clause
//! of every operation — whether the walk reports the violation at the member itself or
//! nests the requirement inside a collection member's set ([`stated_refusal`]) — because a
//! published expression belongs to the SHAPE and so holds wherever a member targets it.
//!
//! The MATCH is untouched: the framework still checks the fully anchored pattern the model
//! declares, so a value that would satisfy the expression only as a substring is still
//! refused.
//!
//! Everything else stays the framework's, deliberately: the envelope and its violation
//! count ([`aws_smithy_schema_server::constraints::envelope`]), the clause wording, the
//! echoed value, and the `ValidationException` code a client branches on. A refusal with
//! no `@pattern` violation in it is not reworded at all.
//!
//! # How a clause on a LIST member states its value
//!
//! The same rule — a constraint message is BUILT FROM THE REQUEST — decides what a clause
//! about a collection member states: AWS attributes a constraint broken by a list's ELEMENTS
//! to the LIST member, quotes the collection itself rendered the way a list renders, and
//! nests the element shape's whole requirement set in it. The framework's validating walk
//! reports such a violation at the element and has no rendering for a collection at all,
//! storing its own summary of one (`<n> items`), which no caller ever sent — so both halves
//! are completed from the request in [`stated_refusal`], which [`QuotingSubmittedCollections`]
//! reads because [`Service::override_refusal`] is handed the violations alone and never the
//! request they were found in. Every other clause keeps the framework's own rendering.
//!
//! # What an ANSWER states
//!
//! A success document of this data plane carries the body members its output shape declares —
//! every one of them — and states a member the read has no value for with nothing (JSON
//! `null`) rather than leaving it out: an "empty result" of `GetRecord` is its output shape
//! with `Record` and `ExpiresAt` both named and carrying nothing. That statement is made over
//! the body the framework's own serializer rendered, at the same wrapper, and is
//! [`stated_output_members`].

use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

/// How this service states the refusal of a request that broke a modelled constraint: the
/// clause a constraint broken by a list's ELEMENTS earns, the value half each clause quotes,
/// and the one modelled expression the framework's boundary declares and does not apply.
/// Read from [`QuotingSubmittedCollections`], the one place the request is still in hand.
mod stated_refusal;

/// WHICH members an ANSWER of this data plane states, and what it states for one the read has
/// no value for: the one rule over the body the framework's own serializer rendered. Applied
/// from [`QuotingSubmittedCollections`], the seam every answered request already runs through.
mod stated_output_members;

/// The wire error code for a request refused before any handler ran: the framework's
/// own code for a constraint violation, restated here because [`Refused`] replaces the
/// code and the message together. Every operation of this service also declares the
/// modelled `ValidationError` with `@httpError` 400, which a handler answers with; the
/// pre-handler refusal keeps the framework's `ValidationException`, which is what a
/// client sees in `x-amzn-errortype`.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expressions this service publishes WITHOUT the `^` that opens them, keyed by the
/// expression the MODEL declares — reference data about the SHAPE, which is why it is keyed
/// by the expression rather than by a member path: what is published holds for every member
/// targeting that shape, in any operation, in whatever binding carried the value, and inside
/// the requirement set stated at a collection of them.
///
/// The one row is `FeatureGroupNameOrArn`
/// (`smithy_query(query="shape", shape="FeatureGroupNameOrArn")`), the feature group name
/// every operation of this data plane takes, whose published pattern opens with the optional
/// ARN group and no anchor. The other two expressions this model declares are published with
/// what the model writes at that end: `FeatureName`
/// (`smithy_query(query="shape", shape="FeatureName")`) keeps its opening `^`, and
/// `ValueAsString`'s `.*` opens with no anchor to drop.
const PUBLISHED_UNANCHORED_AT_THE_OPEN: &[&str] = &[
    r"^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:feature-group/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63})$",
];

/// The `@pattern` rendering every clause of this service carries: the expression this
/// service publishes for the member's shape (see "How a `@pattern` is reported" in the
/// module docs) — the modelled expression less the `$` that closes it, and less the `^` that
/// opens it for the shapes [`PUBLISHED_UNANCHORED_AT_THE_OPEN`] names.
///
/// Both drops are the shared renderings', called rather than restated, so this service's
/// clause cannot disagree with the tree's reading of an anchor; the CHECK is always the
/// model's pattern as written.
///
/// Taken as a function so the one rendering serves the refusal this service states itself
/// ([`stated_refusal`]), the requirement set nested at a collection member, and the
/// framework's own refusal channel ([`as_stated`]).
fn as_this_service_quotes_it(pattern: &str) -> String {
    ::service_common::validation::unanchored_at_the_close(
        &::service_common::validation::unanchored_at_the_open_where_published(
            pattern,
            PUBLISHED_UNANCHORED_AT_THE_OPEN,
        ),
    )
}

/// The same violation with a `@pattern` reported as this service publishes it; every other
/// class is returned untouched, so the requirement each one words stays the framework's.
fn as_stated(violation: &Violation) -> Violation {
    let ViolationKind::Pattern(pattern) = &violation.kind else {
        return violation.clone();
    };
    Violation {
        kind: ViolationKind::Pattern(as_this_service_quotes_it(pattern)),
        ..violation.clone()
    }
}

/// The member POSITIONS the echo-collecting walk may visit for one request of this
/// service, stated from this model rather than taken from the shared default (256).
///
/// A collection is quoted in a clause only when every one of its elements was walked, and
/// the largest collection of STRUCTURES this model declares is `BatchGetRecordIdentifiers`
/// (`@length` max 100 over `BatchGetRecordIdentifier`:
/// `smithy_query(query="shape", shape="BatchGetRecordIdentifiers")`), so the ceiling has
/// to cover the 101 elements that break that bound. Each element contributes a position
/// per leaf its three members bottom out in and one per composite it and its two list
/// members are — eight for an identifier asking for two records and two features — so 101
/// of them need a little over 800. Past this the framework's own count summary stands,
/// which is the fail-safe direction: a request whose identifiers each ask for a hundred
/// records (`RecordIdentifiers` is itself `@length` max 100) is not quoted at all rather
/// than quoted short.
const MAX_ECHO_POSITIONS: usize = 1024;

/// One modelled operation, served so that a refusal of this request states what only the
/// request can answer: the collection a clause about a COLLECTION member quotes, the value
/// half the framework's walk elided, and a violation of the one modelled expression that
/// walk declares and does not apply ([`stated_refusal`]).
///
/// Why it exists: [`Service::override_refusal`] is handed the violations alone, never the
/// request they were found in, so none of those three can be completed there. Here the input
/// can be re-read.
///
/// Nothing is re-implemented and no check is repeated in other words: the violations, the
/// echoes and the collections come from the tree's shared collecting walk (which runs the
/// protocol's own deserializer and the framework's own `constraints::validate` and owns
/// every bound on what one clause may quote), the restoring rules and the grouping from
/// `service_common::validation_message` and `service_common::quoted_refusals`, each clause
/// and the envelope from the framework, and the status and the error body from the
/// framework's refusal channel. A request this wrapper does not refuse is handed to the
/// generated operation, which owns deserialize -> validate -> handle -> serialize and every
/// modelled error.
/// The cost is DELIBERATE: an accepted request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation.
struct QuotingSubmittedCollections<Op> {
    operation: Op,
}

impl<Op> QuotingSubmittedCollections<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: Op) -> Self {
        Self { operation }
    }
}

impl<Op> ErasedOperation for QuotingSubmittedCollections<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> smithy_server_runtime::BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that await
            // would make this future non-`Send`.
            if let Some(response) = stated_refusal::refusal::<Op>(svc, req) {
                return response;
            }
            // Every answer of this service states the body members its output shape declares,
            // with nothing for one the read had no value for ([`stated_output_members`]).
            let answered = self.operation.run(svc, req, ctx).await;
            ::service_common::success_body_members::with_rewritten_success_body(
                answered,
                |body| {
                    stated_output_members::stated_success_body(
                        <Op as Operation>::OUTPUT_SCHEMA,
                        body,
                    )
                },
            )
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`QuotingSubmittedCollections`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(QuotingSubmittedCollections::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// The `com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`QuotingSubmittedCollections`]. Keyed by the routing key the protocol resolves —
    /// the key the generated table uses — and built from the SAME shared engine, so a
    /// wrapped operation reads and writes the one store. Held on the service because
    /// [`Service::override_operation`] hands back a borrow of `self`.
    quoting_submitted_collections: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut quoting_submitted_collections = OperationRoutingTable::new();
        wrap_operations!(
            quoting_submitted_collections,
            engine,
            batch_get_record::BatchGetRecord,
            batch_write_record::BatchWriteRecord,
            delete_record::DeleteRecord,
            get_record::GetRecord,
            list_records::ListRecords,
            put_record::PutRecord,
            update_record::UpdateRecord,
        );
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            quoting_submitted_collections,
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `sagemaker` — a signing name it SHARES with every other
        // SageMaker-family service, while serving its own endpoint
        // (`featurestore-runtime.sagemaker`). The router resolves the routing key from
        // the SigV4 credential scope first, so every one of them sees the key
        // `sagemaker`: claiming on the signing name ALONE claims the siblings' traffic
        // too, and the router — which refuses rather than guesses — answers
        // `500 AmbiguousService` for ALL of it.
        //
        // So the claim is narrowed to this service's own modelled wire surface, by the
        // one rule `service-common` states for every service under a shared signing
        // name. This model is `restJson1`: its surface is the URI path space its
        // operations bind (`/FeatureGroup/…`, `/BatchGetRecord`, `/BatchWriteRecord`),
        // which is what `claims_request` matches against the generated
        // `ROUTE_PATH_SEGMENTS` when a service declares no RPC protocol.
        service_common::claims_request(
            parts,
            self.entry.identity().signing_name(),
            crate::ROUTE_PATH_SEGMENTS,
            None,
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Serve the operation the generated routing table names, through the wrapper that
        // lets a refusal of a collection member state the collection the request carried
        // (see [`QuotingSubmittedCollections`]). The routing DECISION is not overridden:
        // the key is resolved by the model's own protocol, and a request the table cannot
        // serve is declined here so the framework's routing-error path stays exactly as
        // it was.
        let operation = self.definition().protocol().routing_key(req).ok()?;
        self.definition().routing_table().get(operation)?;
        self.quoting_submitted_collections.get(operation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. The ONE thing this service states differently is how a `@pattern`
        // requirement is rendered — the expression this service publishes for the
        // member's shape (see "How a `@pattern` is reported" in the module docs).
        let Refusal::Invalid(violations) = refusal else {
            // Authentication is the framework's to word: the request never reached an
            // operation, so there is nothing of this service's own to say about it.
            return None;
        };
        // Nothing else is worded differently, so a refusal carrying no `@pattern`
        // violation keeps the framework's own rendering rather than being re-rendered
        // here: the blast radius stays on the one rule above.
        if !violations
            .iter()
            .any(|violation| matches!(violation.kind, ViolationKind::Pattern(_)))
        {
            return None;
        }
        let stated: Vec<Violation> = violations.iter().map(as_stated).collect();
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            // The framework's own envelope and clause (`1 validation error detected:
            // Value '<sent>' at '<path>' failed to satisfy constraint: …`), rendered
            // from the restated violations, so the count and the wording stay in the
            // one place that owns them and only the pattern text differs.
            message: aws_smithy_schema_server::constraints::envelope(&stated)?,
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

#[cfg(test)]
mod tests {
    use super::{as_stated, as_this_service_quotes_it};
    use smithy_server_runtime::{Violation, ViolationKind};

    /// RULE: a clause quotes the expression this service PUBLISHES for the member's shape
    /// — the modelled expression less the `$` that closes it, and less the `^` that opens
    /// it only for the shapes this service publishes unanchored at that end.
    ///
    /// The first three rows are this service's own modelled patterns
    /// (`FeatureGroupNameOrArn`, `FeatureName`, `ValueAsString`, from
    /// `smithy_query(query="shape")` on each); the rest are the forms the rule has to
    /// decide for an expression this model does not happen to contain — none of them is
    /// published unanchored at the open, so each keeps whatever it writes at that end and
    /// loses only a closing anchor.
    #[test]
    fn a_clause_quotes_the_published_expression() {
        let cases = [
            (
                "the feature group name or ARN, published with neither anchor",
                r"^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:feature-group/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63})$",
                r"(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:feature-group/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63})",
            ),
            (
                "a feature name, published with its opening anchor",
                "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$",
                "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}",
            ),
            ("an unanchored expression", ".*", ".*"),
            ("anchored at the start only", "^arn:", "^arn:"),
            ("anchored at the end only", "[0-9]+$", "[0-9]+"),
            ("no anchor at all", r"\d{3}", r"\d{3}"),
            ("a fully anchored alternation", "^a$|^b$", "^a$|^b"),
            ("an escaped trailing dollar", r"^cost\$", r"^cost\$"),
            ("an escaped dollar before the anchor", r"^cost\\$", r"^cost\\"),
            ("the empty expression", "", ""),
        ];
        for (case, modelled, expected) in cases {
            let actual = as_this_service_quotes_it(modelled);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Only the `@pattern` class is restated: the clause of every other constraint —
    /// and the member path and the echoed value of a pattern clause — stays exactly
    /// what the framework rendered.
    #[test]
    fn only_a_pattern_clause_is_restated() {
        let outside_pattern = Violation {
            path: "identifiers.1.member.featureGroupName".to_string(),
            kind: ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_string()),
            value: Some("not a valid name!!".to_string()),
            sensitive: false,
        };
        assert_eq!(
            as_stated(&outside_pattern).message(),
            "Value 'not a valid name!!' at 'identifiers.1.member.featureGroupName' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9]+",
            "the pattern is quoted as published; the path and the echoed value do not change"
        );
        let out_of_range = Violation {
            path: "maxResults".to_string(),
            kind: ViolationKind::MaxValue("100".to_string()),
            value: Some("1000".to_string()),
            sensitive: false,
        };
        assert_eq!(
            as_stated(&out_of_range),
            out_of_range,
            "a non-pattern violation is untouched"
        );
    }
}
