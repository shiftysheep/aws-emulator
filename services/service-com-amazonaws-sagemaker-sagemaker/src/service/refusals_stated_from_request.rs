// SPDX-License-Identifier: CC0-1.0

//! The refusals this service states from the REQUEST rather than from the violations
//! alone: the VALUE every clause quotes, a constraint a LIST's ELEMENTS break, stated at the
//! list member, a constraint a MAP's VALUES break, stated at the map member, and a clause
//! about a COLLECTION member, which quotes the collection the request carried.
//!
//! ## The rules
//!
//! **The VALUE a clause quotes.** A constraint clause reports the offending input back —
//! `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>` — and the
//! value between the quotes is the caller's own bytes, however long they are: it is the only
//! place the server states what it rejected, so a caller comparing the echo against what it
//! sent has to find its own value there. The framework's constraint walk stores an ELIDED
//! rendering instead past a ceiling of its own — a byte-bounded prefix closed with
//! `... [<n> bytes]` (`vendor/smithy-schema-server/src/constraints.rs`) — which is wire text
//! AWS never emits, and every refusal of a value past that ceiling quoted something no caller
//! submitted. A value one character past a modelled `@length` maximum of 256 or more is
//! exactly such a value, so the elision showed on every over-length refusal of this service.
//! The restoring is the shared collecting walk's
//! ([`::service_common::validation::refusing_violations_with_mapped_echoes`], which owns every
//! bound on what one clause may quote), and it needs the REQUEST, which is why it happens
//! here; this service states no ceiling of its own, so it quotes a value up to that module's
//! own per-value and per-message ceilings and past them the framework's text stands, which is
//! the fail-safe direction. A value that walk WITHHELD — a `@sensitive` member's — stays
//! withheld: this service's clause about such a member states no value at all.
//!
//! **A constraint a list's ELEMENTS or a map's VALUES break.** The framework's constraint
//! walk reports such a violation at the ELEMENT or ENTRY it found it on —
//! `'<list>.<1-based position>.member'`, `'<map member>.<key>'`, quoting that one value and
//! naming only the constraint it broke — because that is where the value is. SageMaker
//! reports it at the COLLECTION member: the subject is the WHOLE list or map that member
//! held, rendered the way one renders, and the requirement is the element (or value)
//! shape's own complete constraint set nested inside `Member must satisfy constraint:
//! [ … ]` / `Map value must satisfy constraint: [ … ]`. So a collection with two offending
//! entries is ONE validation error, and a caller is told everything an entry has to satisfy
//! rather than the one bound that happened to fail.
//!
//! **A clause about a COLLECTION member.** A `@length` on a map or a list is checked ON the
//! member, before the walk descends into the entries, so the only rendering the framework
//! has for the rejected value is a summary of that collection's SIZE — `<n> items` for a
//! list, `<n> entries` for a map (`vendor/smithy-schema-server/src/constraints.rs`) — which
//! is no value any caller sent. AWS states the collection itself: a map as
//! `{<key>=<value>, …}`, a list as `[<element>, …]` with each element rendered as its own
//! value. The rendering and every bound on it are the shared collecting walk's, and the
//! restoring is [`super::validation::quoting_submitted_values`], the one place this service
//! words it.
//!
//! Each is one rule about every member of every operation rather than one about a named
//! member, so each is applied over the violations the framework's own walk found
//! ([`super::validation::refusal`]) rather than in any handler: nothing here re-checks a
//! constraint that walk applies, and a request the framework would accept is refused here only
//! for a requirement the model STATES and that walk never applied at all.
//!
//! **A `@pattern` the framework's walk DECLARED and never applied.** That walk compiles a
//! member's expression with an engine that has no look-around and treats one it cannot compile
//! as satisfied, and it SEARCHES the expressions it does compile where this service's validator
//! measures an open expression against the WHOLE value — so for those members the requirement
//! the model publishes reached no request at all. Both are applied here, through the tree's
//! shared home for the rule ([`super::declared_patterns::unstated_at_the_boundary`]), and
//! stated TOGETHER with the walk's own violations
//! ([`::service_common::unapplied_patterns::stated_together`]), so a request breaking both is
//! ONE counted refusal with a clause for each. This too needs the REQUEST — the expressions are
//! applied to the operation's own input — which is why it is read from here.
//!
//! **The VALUE SET a gated enum member's refusal lists.** `AIRecommendationConstraint$Metric`
//! admits the metrics the constraint's own CONTEXT allows — whether that constraint carries a
//! `Target` and whether the job has a numeric performance target to carry at all
//! ([`crate::state::ai_recommendation_admissible_metrics`], which states the gating and its
//! sources) — so a refusal of a value outside the enum lists those metrics rather than every
//! member the model declares. The context is in the REQUEST and nowhere else: a violation
//! carries the member path and the value, not the sibling members of the structure the value
//! sat in, nor the job-level members that gate it. Nothing is re-checked here either; the
//! gating itself is enforced by the create.
//!
//! The grouping, the nested set and the envelope are shared with the rest of the tree —
//! the set is read off the MODEL (the operation's own input schema, since the refusal
//! carries only the constraints that FAILED) through
//! [`::service_common::validation_message::element_constraint_set`], and the wrapper around
//! it is that module's [`::service_common::validation_message::element_set_requirement`].
//! What this module owns is the collecting half; which LIST an element clause may quote is
//! [`super::list_element_refusals`]'s.
//!
//! ## Where it is applied
//!
//! In an operation wrapper every routable request of this service passes through
//! ([`StatedFromRequest`]), because the collecting half needs the REQUEST:
//! `Service::override_refusal` is handed violations alone — by then the value the framework
//! elided is gone, the list a failed ELEMENT belongs to was never on a violation, and neither
//! was the collection a clause about a collection member quotes. The cost is DELIBERATE: a
//! request is read twice — once here and once in the operation's own sequence — which
//! `services/common/src/validation.rs` records as the core seam this re-read exists only
//! until.
//!
//! The pass covers EVERY operation this crate serves: the collector table ([`collector`]) is
//! generated from the crate's own `src/ops/` surface by `build.rs`, so nothing about the
//! rules' reach is kept by hand and an operation added to that directory is collected the
//! moment it is added. Every one of them reads its request a second time, because the VALUE
//! rule is about every member of every operation — an input of scalars alone has a value to
//! quote just as one declaring a collection does — so there is no model-read that can decide
//! an operation out of the pass.
//!
//! One LIMIT of the ELEMENT rule, which is the SET rather than the collecting: the element
//! shape's constraints are read off the SHAPES handed to the clause builder — the operation's
//! own input, which is the schema codegen attaches a top-level collection member's element
//! constraints to, plus the structures an input NESTS that declare one of their own
//! ([`NESTED_COLLECTION_SHAPES`], named because a member schema carries its member's name and
//! type and nothing of the shape it targets). A collection nested inside a structure that is
//! not among them resolves to no set and keeps the framework's own per-element clause; a
//! recording that shows such a collection stated at its member is the signal to name its
//! declaring structure there, which is the one change that needs.
//!
//! One LIMIT of the COLLECTION clause, and it is the shared walk's rather than this
//! layer's: a collection renders only when every one of its elements does, and under the
//! structure form this service's recordings show — the members a structure SET, printed
//! under its shape's name — a structure reached as a struct MEMBER has no name to print,
//! because a member schema carries the member's name and nothing of its target shape
//! (`services/common/src/validation.rs` records that as a limit of the frozen schema crate).
//! So a collection whose elements themselves nest a structure (`CreateInferenceExperiment`'s
//! `ModelVariants`, whose elements carry an infrastructure configuration) keeps the
//! framework's own size summary, which is the fail-safe direction: a clause states the
//! member and the requirement rather than a value missing a part of itself. What would
//! change it is the shared walk's declared-members form, which names such a structure — and
//! which no recording of this service distinguishes from the set-members form yet, since
//! every structure a recorded clause quotes has all of its members set.
//!
//! The one collection clause that needs NO request is the EMPTY collection, which its own
//! summary determines completely (`0 items` is `[]`, `0 entries` is `{}`): that one is also
//! stated at the centralized refusal seam, through the same renderer
//! ([`super::validation::quoting_submitted_values`]), so it is worded identically whichever layer
//! answers the request.

use std::collections::HashMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::submitted_collections::submitted_scalar_map_entries_at;
use ::service_common::unapplied_patterns::stated_together;
use ::service_common::validation::{refusing_violations_with_mapped_echoes, SubmittedEcho};
use ::service_common::validation_message::element_constraint_set;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refused, ServerHttpProtocol, Service,
    Violation,
};

/// How one operation's refusing violations and submitted collections are collected: the
/// framework's own walk over that operation's input type, which is why a collector is
/// needed per operation rather than one for the service.
///
/// The WALK is the only thing about the operation, so it is the only thing this points at:
/// everything the collected violations are then judged by reads values — the operation's own
/// input SCHEMA and the walk's results — through [`stated_from_request`], which is compiled
/// once for this service instead of once per operation. A binary linking every service crate
/// of this workspace unoptimised pays for each body this table names as many times as the
/// service has operations, so each hop left in it costs that binary a body per operation.
type Collect = fn(
    &dyn ServerHttpProtocol,
    &RtRequest,
) -> (Vec<(Violation, SubmittedEcho)>, HashMap<String, String>);

/// How one operation's violations whose expression the framework's boundary never applied are
/// collected ([`super::declared_patterns::unstated_at_the_boundary`]) — the walk over that
/// operation's own input type, which is why this too is a pointer per operation rather than
/// one for the service.
type Unstated = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// What one operation contributes to the refusals this module states: its own input schema,
/// and the walk of its own input type ([`Collect`]). Both are read by the one non-generic
/// [`stated_from_request`] below.
#[derive(Clone, Copy)]
struct Collected {
    /// The operation's own input schema, which the element and map constraint sets are read
    /// off and which decides whether the request is read a second time at all.
    input: &'static Schema,
    /// The walk over that operation's input type.
    collect: Collect,
    /// The walk that states the expressions the boundary declared and never applied
    /// ([`Unstated`]).
    unstated: Unstated,
}

/// The collector for each operation of this service, resolved by the operation's own wire
/// name ([`Operation::NAME`], so no name is spelled twice).
///
/// The operation TYPE is named with a placeholder engine, because nothing here constructs
/// one: only the operation's name and its input schema are read, and both are associated
/// constants of the type.
macro_rules! collected_per_operation {
    ( $( $module:ident :: $operation:ident ),* $(,)? ) => {
        /// The collector for the operation `key` names, or `None` when the key names no
        /// operation of this service.
        fn collector(key: &str) -> Option<Collected> {
            $(
                if key == <crate::ops::$module::$operation<()> as Operation>::NAME {
                    return Some(Collected {
                        input: <crate::ops::$module::$operation<()> as Operation>::INPUT_SCHEMA,
                        collect: refusing_violations_with_mapped_echoes::<
                            crate::ops::$module::$operation<()>,
                        >,
                        unstated: super::declared_patterns::unstated_at_the_boundary::<
                            crate::ops::$module::$operation<()>,
                        >,
                    });
                }
            )*
            None
        }
    };
}

// EVERY operation this crate serves, generated from its own `src/ops/` surface by
// `build.rs` — the rules above are about every member of every operation, so the pass is
// applied over the whole surface and nothing about its reach is kept by hand.
include!(concat!(env!("OUT_DIR"), "/collected_operations.rs"));

/// The refusal this service states for `req` under the operation `collected` was resolved
/// for, or `None` when the request breaks no constraint this module words from the request —
/// which leaves the framework's own answer, and this service's other wording of it, exactly
/// as they are.
///
/// Nothing here is about the operation's input TYPE: the walk that is reaches this body as
/// the function pointer `collected` carries, and the schema beside it is a value, so this is
/// ONE body for every operation of this service rather than one per operation — the same
/// reason `::service_common::validation` hands its own walk over as a pointer.
fn stated_from_request(
    collected: Collected,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    // The violations with the value each one is about restored to the bytes the caller sent,
    // the RENDERINGS of those values and the lists the request carried, out of ONE walk: the
    // value a clause quotes is elided on the violation past the framework's own ceiling, the
    // value half of a clause stated at a list member is that member's own value, and the value
    // half of a clause about a collection member is that collection — none of which a
    // violation carries.
    let (refusing, submitted) = (collected.collect)(protocol, req);
    // And the violations whose expression that walk DECLARED and never applied, which no
    // reading of the violations alone can recover either.
    let unstated = (collected.unstated)(protocol, req);
    stated_from_collected(collected.input, refusing, submitted, unstated, req)
}

/// The shapes a clause stated at a COLLECTION member reads the element (or map value) shape's
/// constraint set off, beside the operation's own input: the structures an input of this
/// service NESTS whose own members declare one.
///
/// A member schema carries its member's NAME and TYPE and nothing of the shape it targets
/// (`services/common/src/validation.rs` records that as a limit of the frozen schema crate), so
/// a collection nested inside a structure an input carries is out of reach of a walk over the
/// input schema alone — which is why the declaring structures are named here, the one change
/// that reach needs. The clause itself is unchanged: the same rule about every collection
/// member, stated at the position the validating walk reports and quoting the collection the
/// request sent.
const NESTED_COLLECTION_SHAPES: &[&Schema] = &[&crate::ops::types::CapacityReservationFilter::SCHEMA];

/// The tail of [`stated_from_request`]: the refusal this service states from the violations
/// one walk found, the renderings it collected, the violations whose expression that walk never
/// applied and the request, under the input schema `input`.
fn stated_from_collected(
    input: &'static Schema,
    refusing: Vec<(Violation, SubmittedEcho)>,
    submitted: HashMap<String, String>,
    unstated: Vec<Violation>,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let (found, echoes): (Vec<Violation>, Vec<SubmittedEcho>) = refusing.into_iter().unzip();
    // A request that breaks no constraint at all is served untouched: nothing here re-checks a
    // constraint the framework's own walk applies, so the only thing this layer can answer is a
    // refusal that walk found or one whose expression it never applied at all.
    if found.is_empty() && unstated.is_empty() {
        return None;
    }
    // The maps a clause stated at a MAP member quotes, read back out of the request the
    // same way the lists above are: a map reaches the validating walk as the built input's
    // own unordered map, so the member's own value is in the REQUEST and nowhere else.
    let maps = submitted_maps(input, &found, req);
    let violations = super::validation::quoting_submitted_values(found, &echoes);
    // The clauses of one request stated TOGETHER, the walk's and the ones whose expression it
    // declared and never applied, so a request breaking both is ONE counted refusal with a
    // clause for each — the members in the order the input shape declares them, and a member's
    // expression clause before its other requirements.
    let violations = stated_together(input, violations, unstated);
    // And the VALUE SET a refusal of a performance constraint's metric lists, narrowed to
    // the metrics that constraint could have named — which is a fact of the request too.
    let violations = admissible_metric_sets(violations, req);
    let quoted = super::list_element_refusals::quotable_lists(&violations, submitted);
    let mut schemas: Vec<&'static Schema> = Vec::with_capacity(1 + NESTED_COLLECTION_SHAPES.len());
    schemas.push(input);
    schemas.extend_from_slice(NESTED_COLLECTION_SHAPES);
    let stated = super::validation::refusal(&violations, &schemas, &quoted, &maps)?;
    Some((violations, stated))
}

/// The dotted path a refusal of one performance constraint's `Metric` carries, as the
/// framework's walk builds it: the member path of the list, the 1-based position of the
/// element in it, and the element member the value sat at.
const PERFORMANCE_CONSTRAINTS_PATH: &str = "performanceTarget.constraints.";
/// See [`PERFORMANCE_CONSTRAINTS_PATH`].
const METRIC_ELEMENT_PATH: &str = ".member.metric";

/// `violations` with the value set of a refusal of a performance constraint's `Metric`
/// narrowed to the metrics THAT constraint could have named.
///
/// `AIRecommendationConstraint$Metric`'s admissible values are gated by the constraint's own
/// context ([`crate::state::ai_recommendation_admissible_metrics`], which states the gating
/// and its sources), so a refusal of a value outside the enum lists the metrics the request
/// could have named there rather than every member the model declares: a constraint that
/// carries no `Target` can name only the metrics recommendations are ranked by, and a job with
/// no numeric performance target of its own ([`crate::state::NumericTargetsUnavailable`] — one
/// carrying `AdapterSource`, one benchmarked on a HyperPod cluster) supports none whichever
/// way its constraints are written.
///
/// The context is in the REQUEST and nowhere else — a violation carries the member path and
/// the value, not the sibling members of the structure the value sat in — which is why this
/// is stated from here. Only a violation whose set IS the whole modelled enum is narrowed, so
/// a set this layer did not recognise is handed on exactly as the walk found it.
fn admissible_metric_sets(violations: Vec<Violation>, req: &RtRequest) -> Vec<Violation> {
    let declared = crate::ops::types::A_I_RECOMMENDATION_METRIC_VALUES;
    if !violations.iter().any(|violation| {
        constraint_position(&violation.path).is_some() && states_the_whole_set(violation, declared)
    }) {
        return violations;
    }
    let body: serde_json::Value =
        serde_json::from_slice(req.body().bytes().unwrap_or_default()).unwrap_or_default();
    // The two job-level facts that leave a constraint no numeric performance target, read
    // from the request the create reads them from
    // (`crate::state::NumericTargetsUnavailable::of`).
    let unavailable = crate::state::NumericTargetsUnavailable::of(
        !body["AdapterSource"].is_null(),
        !body["ComputeSpec"]["ClusterConfig"].is_null(),
    );
    violations
        .into_iter()
        .map(|violation| {
            let Some(position) = constraint_position(&violation.path) else {
                return violation;
            };
            if !states_the_whole_set(&violation, declared) {
                return violation;
            }
            // The position the path carries is 1-based, as the framework's walk writes it.
            let constraint = &body["PerformanceTarget"]["Constraints"][position.saturating_sub(1)];
            let carries_target = !constraint["Target"].is_null();
            Violation {
                path: violation.path,
                kind: ViolationKind::EnumValue(
                    crate::state::ai_recommendation_admissible_metrics(
                        carries_target,
                        unavailable,
                    )
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                ),
                value: violation.value,
                sensitive: violation.sensitive,
            }
        })
        .collect()
}

/// The 1-based position of the performance constraint `path` is the `Metric` of, or `None`
/// when the path is about another member.
fn constraint_position(path: &str) -> Option<usize> {
    path.strip_prefix(PERFORMANCE_CONSTRAINTS_PATH)?
        .strip_suffix(METRIC_ELEMENT_PATH)?
        .parse()
        .ok()
}

/// Whether `violation` is a refusal of a value outside the whole modelled set `declared`.
fn states_the_whole_set(violation: &Violation, declared: &[&str]) -> bool {
    match &violation.kind {
        ViolationKind::EnumValue(values) => {
            values.len() == declared.len()
                && declared
                    .iter()
                    .all(|wanted| values.iter().any(|value| value == wanted))
        }
        _ => false,
    }
}

/// The most distinct MAP members one refusal reads the request's body for.
///
/// The read count has to be bounded by the MODEL and not by the request: a constraint
/// broken by one of a map's VALUES is reported at `<map member>.<key>`, where the key is
/// the caller's own text, so one request can present as many distinct paths as it sent
/// entries. This bounds the DISTINCT members read instead — well above the map members any
/// input of this model declares, and a constant — so one refusal reads the body a fixed
/// number of times whatever a request chooses. The same bound
/// `::service_common::submitted_collections` states for its own reader, restated here
/// because this layer reads through that module's per-path entry point rather than through
/// its private table.
const MAX_PARSED_MAP_MEMBERS: usize = 16;

/// The maps the request carried at the members a clause of the MAP-VALUE class is stated
/// at, keyed by that member and rendered the way a clause quotes one
/// ([`super::validation::rendered_submitted_map`]).
///
/// A member is read only when the operation's own input declares a VALUE constraint set for
/// it ([`element_constraint_set`], which answers for a collection member and for nothing
/// else), so a nested structure member whose body happens to be an object of strings is
/// never read and never quoted; a violation whose value the validating walk WITHHELD (a
/// `@sensitive` member's) is skipped, so no map a refusal may not disclose is read back at
/// all; and only [`MAX_PARSED_MAP_MEMBERS`] distinct members are read. The entries come
/// from the shared reader, which reads the body the server has already buffered, over that
/// one member, through the codec's own parser.
fn submitted_maps(
    input: &'static Schema,
    violations: &[Violation],
    req: &RtRequest,
) -> HashMap<String, String> {
    let body = req.body().bytes().unwrap_or_default();
    let mut members: Vec<&str> = violations
        .iter()
        .filter(|violation| !violation.sensitive)
        .filter_map(|violation| violation.path.split_once('.'))
        .map(|(member, _)| member)
        .filter(|member| element_constraint_set(&[input], member).is_some())
        .collect();
    members.sort_unstable();
    members.dedup();
    members
        .into_iter()
        .take(MAX_PARSED_MAP_MEMBERS)
        .filter_map(|member| {
            let entries = submitted_scalar_map_entries_at(body, &[member])?;
            Some((
                member.to_string(),
                super::validation::rendered_submitted_map(&entries),
            ))
        })
        .collect()
}

/// The refusal this service states for one request from the request itself, by the operation
/// its routing key names, or `None` for an operation these classes cannot arise in and for a
/// request that breaks no such constraint.
fn stated(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let key = protocol.routing_key(req).ok()?;
    stated_from_request(collector(key)?, protocol, req)
}

/// The modelled operation this service's routing table names for this request, or `None`
/// when the request names none.
fn modeled_operation<'s>(svc: &'s dyn Service, req: &RtRequest) -> Option<&'s dyn ErasedOperation> {
    let key = svc.definition().protocol().routing_key(req).ok()?;
    svc.definition().routing_table().get(key)
}

/// Serves a modelled operation through the framework exactly as the routing table would,
/// after answering the refusals this service states from the REQUEST rather than from the
/// violations alone (see the module header).
///
/// It stores no operation of its own: the one it delegates to is the one the service's
/// routing table names for the request, so the framework still owns the whole
/// deserialize → validate → handle → serialize sequence, every status, code and message it
/// answers with, and that operation's own telemetry.
pub struct StatedFromRequest;

impl ErasedOperation for StatedFromRequest {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = stated(svc.definition().protocol(), req);
            if let Some((violations, stated)) = refused {
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    Some(stated),
                    req,
                );
            }
            match modeled_operation(svc, req) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable through `Service::override_operation`, which hands this
                // wrapper back only for a request the routing table holds the key of;
                // answered as the framework answers an unroutable request rather than
                // guessed at.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names" — the operation
        // this wrapper delegates to, so its model-declared schemes decide and wrapping an
        // operation cannot weaken them.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every operation this crate serves is collected — the table is the whole
    /// `src/ops/` surface — and a key that names no operation of this service is not.
    #[test]
    fn every_operation_of_this_service_is_collected() {
        // Rows span the operation surface: the batch node calls and the lineage updates
        // whose input declares a list of scalars, the two the recordings of this rule
        // reached, a create whose only collections are nested in structures, and the
        // readers and deletes whose input declares nothing but scalars.
        for key in [
            "BatchDeleteClusterNodes",
            "BatchRebootClusterNodes",
            "BatchReplaceClusterNodes",
            "BatchDescribeModelPackage",
            "DeleteTags",
            "CreateOptimizationJob",
            "UpdateTrialComponent",
            "Search",
            "StopInferenceExperiment",
            "CreateInferenceExperiment",
            "UpdateInferenceExperiment",
            "CreateTrainingJob",
            "AttachClusterNodeVolume",
            "CreateComputeQuota",
            "CreateMlflowTrackingServer",
            "DescribeCluster",
            "DeletePipeline",
        ] {
            assert!(
                collector(key).is_some(),
                "case {key:?}: expected the operation to be collected"
            );
        }
        for key in ["NotAnOperation", "", "Search "] {
            assert!(
                collector(key).is_none(),
                "case {key:?}: expected a key naming no operation not to be collected"
            );
        }
    }
}
