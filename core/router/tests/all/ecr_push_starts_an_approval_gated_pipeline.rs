// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a third driving of the Amazon ECR -> EventBridge ->
//! CodePipeline chain, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a push an enabled rule's `EventPattern` matches starting ONE execution of the
//! rule's CodePipeline target under the role that target names — while that pipeline was
//! already holding an earlier execution parked on a manual approval — with the delivery made
//! only where the documents in force on the role allow `codepipeline:StartPipelineExecution` on
//! that pipeline, over four role-document rows (the action on exactly that pipeline, the action
//! on every resource, an unrelated action, the action on a DIFFERENT pipeline).
//!
//! Who holds that rule now: [`crate::ecr_push_triggers_its_pipeline`], which drives the same
//! chain over the same five crates and spans the same role-grant dimension over a WIDER table —
//! whether the target's role carries the grant the invocation needs, including the topology in
//! which two rules target the SAME pipeline and only one of the two roles carries it, so the
//! grant is decided per target rather than per pipeline — beside the dimensions only it carries
//! (the tag the push bears against the tag the rule filters on, how many pushes are made and the
//! digest of each, and whether the repository the push names is the one the pattern names).
//!
//! What is knowingly given up: the one dimension this file added, the pipeline's own state at
//! the moment of delivery — an execution parked on a manual approval not standing in the way of
//! the one the delivery starts. That is a rule of the pipeline rather than of the chain: whether
//! a pipeline admits a second execution while a stage of it holds work is CodePipeline's own,
//! driven in that crate's own test binary against that service's operations, which is where a
//! rule one service decides belongs.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A further driving of a chain a sibling already spans over a wider table is
//! where that reach is bought most cheaply. It asserts nothing, on purpose; the next change
//! that can delete a path should remove the file.
