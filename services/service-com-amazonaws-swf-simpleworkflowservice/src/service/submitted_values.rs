// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service states about the VALUE that broke the
//! constraint: the bytes the request carried, at every member but the ones carrying a
//! caller's own execution payload.
//!
//! # The rule
//!
//! An Amazon SWF constraint refusal is `400 ValidationException` with the envelope
//! `<N> validation error(s) detected: ` over one clause per offending member. The clause
//! QUOTES the value the request carried at that member, byte for byte and however long it
//! was — `Value '<the submitted value>' at '<member path>' failed to satisfy constraint:
//! <requirement>` — EXCEPT at a member whose value is the caller's own opaque execution
//! payload, where it states the member and the requirement alone, `Value at '<member path>'
//! failed to satisfy constraint: <requirement>`, with nothing between `Value` and `at`.
//!
//! Which members those are is read off the model rather than listed per operation: a
//! payload member targets one of the free-form shapes this service only TRANSPORTS and
//! records into an execution's history — `Data`, `LimitedData`, `FunctionInput`,
//! `FailureReason` and `TerminateReason`
//! (`smithy_query(query="shape", shape="Data,LimitedData,FunctionInput,FailureReason,\
//! TerminateReason")` reports a bare `@length` bound on each, and the members targeting
//! them document their content as user defined) — and every one of them is named
//! `control`, `details`, `executionContext`, `input`, `reason` or `result`
//! ([`EXECUTION_PAYLOAD_MEMBERS`], pinned against the model by this module's own test).
//! Every other member — a domain, workflow or activity name, a task token, a run id, an
//! identity, a page token, a tag, a timeout — has its value quoted.
//!
//! # Why the two halves sit where they do
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE, so the value the framework's validating walk elided past its own
//! echo ceiling (a byte-bounded prefix plus a marker naming the whole value's byte count,
//! `vendor/smithy-schema-server/src/constraints.rs`) is gone by the time that seam runs and
//! the request it came from is out of reach. So the value is restored where the request
//! still is — around the operation, by the shared wrapper that owns that rule and every
//! bound on what one clause may quote ([`QuotedRefusals::restoring_elided_values`], which
//! re-reads the request through the framework's OWN deserializer and constraint walk and so
//! cannot find a different set of violations from the walk behind it) — and the choice of
//! which clause states no value at all, which needs only the member path, is taken in that
//! seam ([`refused`]). Neither half words a clause of its own: the requirement, the member
//! path and the envelope stay the framework's and `service_common`'s.
//!
//! The cost is DELIBERATE: a refused request's body is read twice, here and by the walk
//! inside the operation, because the framework hands no already-built input to an operation.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable, Refusal, Refused};
use ::std::sync::Arc;

/// The member names whose constraint clause states NO value — the members carrying a
/// caller's own opaque execution payload, as the module docs state the rule.
///
/// A member name rather than a whole path, because the same payload member is reached at
/// several depths: `reason` directly on `RespondActivityTaskFailed`, and
/// `decisions.<n>.member.failWorkflowExecutionDecisionAttributes.reason` inside a
/// decider's answer. Sorted, and pinned against the model by
/// [`tests::every_payload_member_is_named_and_nothing_else_is`].
const EXECUTION_PAYLOAD_MEMBERS: [&str; 6] = [
    "control",
    "details",
    "executionContext",
    "input",
    "reason",
    "result",
];

/// Whether the clause stated at `member_path` states no value: true for a member carrying
/// a caller's own execution payload, false for every other member.
fn states_no_value(member_path: &str) -> bool {
    let member = member_path.split('.').next_back().unwrap_or(member_path);
    EXECUTION_PAYLOAD_MEMBERS.contains(&member)
}

/// How this service states a refusal the request boundary reached — the whole
/// `Service::override_refusal` body.
///
/// The clauses, their requirements, their member paths and the envelope around them are the
/// framework's and `service_common`'s; the one thing chosen here is which clause states no
/// value ([`states_no_value`]). `None` for anything that is not a constraint refusal, which
/// keeps the framework's own wording — an unauthenticated caller included.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    ::service_common::validation_message::aws_validation_refusal_withholding(
        refusal,
        states_no_value,
    )
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(QuotedRefusals::restoring_elided_values(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`], so a constraint clause of any of them quotes the value the request
/// carried.
pub(crate) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        count_closed_workflow_executions::CountClosedWorkflowExecutions,
        count_open_workflow_executions::CountOpenWorkflowExecutions,
        count_pending_activity_tasks::CountPendingActivityTasks,
        count_pending_decision_tasks::CountPendingDecisionTasks,
        delete_activity_type::DeleteActivityType,
        delete_workflow_type::DeleteWorkflowType,
        deprecate_activity_type::DeprecateActivityType,
        deprecate_domain::DeprecateDomain,
        deprecate_workflow_type::DeprecateWorkflowType,
        describe_activity_type::DescribeActivityType,
        describe_domain::DescribeDomain,
        describe_workflow_execution::DescribeWorkflowExecution,
        describe_workflow_type::DescribeWorkflowType,
        get_workflow_execution_history::GetWorkflowExecutionHistory,
        list_activity_types::ListActivityTypes,
        list_closed_workflow_executions::ListClosedWorkflowExecutions,
        list_domains::ListDomains,
        list_open_workflow_executions::ListOpenWorkflowExecutions,
        list_tags_for_resource::ListTagsForResource,
        list_workflow_types::ListWorkflowTypes,
        poll_for_activity_task::PollForActivityTask,
        poll_for_decision_task::PollForDecisionTask,
        record_activity_task_heartbeat::RecordActivityTaskHeartbeat,
        register_activity_type::RegisterActivityType,
        register_domain::RegisterDomain,
        register_workflow_type::RegisterWorkflowType,
        request_cancel_workflow_execution::RequestCancelWorkflowExecution,
        respond_activity_task_canceled::RespondActivityTaskCanceled,
        respond_activity_task_completed::RespondActivityTaskCompleted,
        respond_activity_task_failed::RespondActivityTaskFailed,
        respond_decision_task_completed::RespondDecisionTaskCompleted,
        signal_workflow_execution::SignalWorkflowExecution,
        start_workflow_execution::StartWorkflowExecution,
        tag_resource::TagResource,
        terminate_workflow_execution::TerminateWorkflowExecution,
        undeprecate_activity_type::UndeprecateActivityType,
        undeprecate_domain::UndeprecateDomain,
        undeprecate_workflow_type::UndeprecateWorkflowType,
        untag_resource::UntagResource,
    );
    table
}

#[cfg(test)]
mod tests {
    //! The two things about the wiring above that no wire test can see: that the member set
    //! a clause withholds its value at is the MODEL's own, and that the hand-maintained
    //! operation list is the WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-swf-simpleworkflowservice.json"
    );

    /// The free-form shapes this service only transports and records: a member targeting one
    /// of them carries the caller's own execution payload, which is what a clause states no
    /// value for.
    const PAYLOAD_SHAPES: [&str; 5] = [
        "com.amazonaws.swf#Data",
        "com.amazonaws.swf#FailureReason",
        "com.amazonaws.swf#FunctionInput",
        "com.amazonaws.swf#LimitedData",
        "com.amazonaws.swf#TerminateReason",
    ];

    /// The model, parsed once per test that reads it.
    fn model() -> ::serde_json::Value {
        let model = ::std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        ::serde_json::from_str(&model).expect("the model that generated this crate is JSON")
    }

    /// Every member a REQUEST of this service can carry, as `<shape id>$<member>` paired
    /// with the shape it targets: the structure members reachable from an operation's input
    /// shape, which is the tree the request boundary walks and the only one a constraint
    /// clause is ever stated inside. An output-only member (a reported execution's
    /// `latestExecutionContext`) is deliberately not among them.
    fn request_members(model: &::serde_json::Value) -> Vec<(String, String)> {
        let shapes = model["shapes"]
            .as_object()
            .expect("the model declares a shape map");
        let target_of = |declaration: &::serde_json::Value| {
            declaration
                .get("target")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let mut pending: Vec<String> = shapes
            .values()
            .filter(|shape| shape.get("type").and_then(::serde_json::Value::as_str) == Some("operation"))
            .filter_map(|shape| shape.get("input").map(&target_of))
            .collect();
        let mut seen: ::std::collections::BTreeSet<String> = pending.iter().cloned().collect();
        let mut members: Vec<(String, String)> = Vec::new();
        while let Some(shape_id) = pending.pop() {
            let Some(shape) = shapes.get(&shape_id) else {
                continue;
            };
            let mut reached: Vec<(Option<String>, String)> = Vec::new();
            if let Some(declared) = shape.get("members").and_then(::serde_json::Value::as_object) {
                for (member, declaration) in declared {
                    reached.push((Some(member.clone()), target_of(declaration)));
                }
            }
            for collection in ["member", "key", "value"] {
                if let Some(declaration) = shape.get(collection) {
                    reached.push((None, target_of(declaration)));
                }
            }
            for (member, target) in reached {
                if let Some(member) = member {
                    members.push((format!("{shape_id}${member}"), target.clone()));
                }
                if seen.insert(target.clone()) {
                    pending.push(target);
                }
            }
        }
        members
    }

    /// RULE over every member a request can carry: a member whose target is one of the
    /// free-form payload shapes is named in [`EXECUTION_PAYLOAD_MEMBERS`], and a member with
    /// one of those names targets nothing else — so the set is the model's own rather than a
    /// list that can drift from it, and no member whose value this service interprets (a
    /// name, a token, an id, a timeout) loses the value half of its clause.
    #[test]
    fn every_payload_member_is_named_and_nothing_else_is() {
        let model = model();
        let mut payload_members: Vec<(String, String)> = Vec::new();
        let mut interpreted_members: Vec<(String, String)> = Vec::new();
        for (path, target) in request_members(&model) {
            let member = path
                .split('$')
                .next_back()
                .unwrap_or(path.as_str())
                .to_string();
            if PAYLOAD_SHAPES.contains(&target.as_str()) {
                payload_members.push((path, target));
            } else if EXECUTION_PAYLOAD_MEMBERS.contains(&member.as_str()) {
                interpreted_members.push((path, target));
            }
        }
        assert!(
            !payload_members.is_empty(),
            "the model must declare members targeting {PAYLOAD_SHAPES:?}, found none"
        );
        let unnamed: Vec<&(String, String)> = payload_members
            .iter()
            .filter(|(path, _)| {
                let member = path.split('$').next_back().unwrap_or(path);
                !EXECUTION_PAYLOAD_MEMBERS.contains(&member)
            })
            .collect();
        assert!(
            unnamed.is_empty(),
            "every member carrying execution payload must be named in \
             {EXECUTION_PAYLOAD_MEMBERS:?}, these are not: {unnamed:?}"
        );        assert!(
            interpreted_members.is_empty(),
            "a member named in {EXECUTION_PAYLOAD_MEMBERS:?} must carry execution payload, \
             these carry something else: {interpreted_members:?}"
        );
    }

    /// RULE over the whole surface: every operation the MODEL declares is served behind the
    /// quoted-refusals wrapper ([`operations`]), under the same key the generated routing
    /// table is keyed by.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation added to the model and not to that one fails here — instead of silently
    /// falling back to the generated table, where its refusals would quote the framework's
    /// elision of a value — and a key spelled differently from the generated table's fails
    /// here rather than silently never being reached.
    #[test]
    fn every_modelled_operation_quotes_its_submitted_values() {
        let model = model();
        let shapes = model["shapes"]
            .as_object()
            .expect("the model declares a shape map");
        let declared: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape.get("type").and_then(::serde_json::Value::as_str) == Some("operation"))
            .filter_map(|(id, _)| id.split('#').next_back())
            .collect();
        assert!(
            !declared.is_empty(),
            "the model must declare at least one operation, found none"
        );
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let table = operations(&engine);
        for operation in declared {
            assert!(
                table.get(operation).is_some(),
                "case {operation:?}: the model declares it, so it must be served behind the \
                 quoted-refusals wrapper, which holds no entry for it"
            );
        }
    }

    /// RULE: the value half is dropped at a payload member at EVERY depth it is reached, and
    /// kept at every other member — including one whose path merely ENDS inside a payload
    /// member's collection.
    #[test]
    fn the_value_half_is_dropped_only_at_a_payload_member() {
        // (the member path a clause is stated at, whether that clause states no value)
        let rows: &[(&str, bool)] = &[
            ("reason", true),
            ("details", true),
            ("input", true),
            ("result", true),
            ("control", true),
            ("executionContext", true),
            (
                "decisions.1.member.failWorkflowExecutionDecisionAttributes.reason",
                true,
            ),
            (
                "decisions.3.member.scheduleLambdaFunctionDecisionAttributes.input",
                true,
            ),
            ("identity", false),
            ("domain", false),
            ("taskToken", false),
            ("taskList.name", false),
            ("nextPageToken", false),
            ("tagList.1.member", false),
            ("reasonable", false),
            ("childPolicy", false),
        ];
        for (path, withheld) in rows {
            assert_eq!(
                states_no_value(path),
                *withheld,
                "case {path:?}: expected states_no_value to be {withheld}, got {}",
                states_no_value(path)
            );
        }
    }
}
