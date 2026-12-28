// SPDX-License-Identifier: CC0-1.0

//! Retired suite, reduced to the two readers its neighbour calls.
//!
//! What it held: the whole distributed trace a request to a tracing-enabled REST stage leaves
//! behind — API Gateway -> AWS Lambda -> Amazon DynamoDB / Amazon S3 — read back out of AWS
//! X-Ray as ONE tree, and the `GetTraceSummaries` window and filter-expression rows a client
//! that holds no trace id finds that chain with.
//!
//! Where each half is read now:
//!
//! * that a stage whose `Stage$tracingEnabled` is set stamps a trace context on the invocation
//!   it makes, and that Lambda reports that context to the handler, is driven over the same
//!   four crates and a WIDER table of caller-supplied headers by
//!   [`crate::apigateway_stage_trace_header_form`];
//! * that the stage's `AWS_PROXY` integration answers with the handler's own response and that
//!   the work the handler did is really in the downstream store is driven by
//!   [`crate::apigateway_proxy_lambda_ddb_pipeline`], which asserts the status and body the
//!   client was served and the item Amazon DynamoDB holds afterwards;
//! * the tree itself — one node per entity, every edge a `parent_id` resolving to the entity
//!   that opened it, however deep and in whichever order the documents arrived — is pinned by
//!   the X-Ray crate's own `tests/all/trace_tree_assembly.rs`, the `inferred` node X-Ray
//!   synthesises per downstream resource by its `tests/all/inferred_downstream_nodes.rs` and
//!   `tests/all/inferred_service_type.rs`, the service graph of a chain by its
//!   `tests/all/trace_graph.rs` and `tests/all/service_graph.rs`, and the summary rules — one
//!   summary per trace, its entry point, its service ids, and which windows and filter
//!   expressions select it — by its `tests/all/trace_summaries_window_paging.rs`,
//!   `tests/all/trace_summary_client_service_id.rs` and `tests/all/filter_expression_*.rs`,
//!   each over its own table.
//!
//! What is NOT retained, stated plainly rather than claimed away: the JOIN of those halves —
//! that the documents the tree is assembled from are the ones real API Gateway, Lambda,
//! DynamoDB and Amazon S3 traffic produced for one chain (the stage's own
//! `AWS::ApiGateway::Stage` segment, the `AWS::Lambda` and `AWS::Lambda::Function` segments and
//! the handler's aws-namespace subsegments) — the Amazon S3 leg of that chain, and the
//! `tracingEnabled`-off row that asserted a stage records no segment at all.
//!
//! Why it is reduced rather than kept: this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and its compiled code has
//! to stay inside the size ceiling the x86-64 release links under — a binary that does not link
//! blocks every release, and refuses every fix until it is smaller. A second driving of rules
//! the owning crates already pin over their own tables, through a six-service estate that waits
//! on a CloudFormation stack, is the coverage that costs that binary the most and buys the
//! least, so it is the one to go. The two id readers below stay because a sibling suite calls
//! them; the file itself stays because the fixer tool set that wrote it can write a file but
//! not remove one, and `automod` declares one module per `.rs` file under `tests/all/`.

/// Whether `text` is `width` hexadecimal digits, as a trace id's fields and a
/// span id are.
///
/// `pub(crate)` so a sibling suite of this target reading the same grammar — the
/// `apigateway_stage_trace_header_form` one — shares this reading rather than
/// keeping a second copy of X-Ray's id widths.
pub(crate) fn is_hex(text: &str, width: usize) -> bool {
    text.len() == width && text.chars().all(|digit| digit.is_ascii_hexdigit())
}

/// Whether `text` is a trace id of X-Ray's own form, `1-<8 hex>-<24 hex>`.
///
/// `pub(crate)` for the reason [`is_hex`] is.
pub(crate) fn is_trace_id(text: &str) -> bool {
    let mut fields = text.split('-');
    matches!(
        (fields.next(), fields.next(), fields.next(), fields.next()),
        (Some("1"), Some(epoch), Some(unique), None)
            if is_hex(epoch, 8) && is_hex(unique, 24)
    )
}
