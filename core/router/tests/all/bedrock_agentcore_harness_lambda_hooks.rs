// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — a harness hook whose Lambda target answers NOTHING (a deployment package
//! that cannot be read, a function Lambda does not hold) being settled by the `failureMode`
//! in force, and that decision being reported as a `hookEvent` and acted on — needs the
//! AgentCore control plane, the AgentCore data plane and AWS Lambda, which are all normal
//! dependencies of the crate that OWNS `InvokeHarness` and are already mounted by that
//! crate's own harness-hook harness. It moved unchanged, row for row, into
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/harness_hook_target_that_cannot_answer.rs`,
//! which drives the same five rows over the same three services on one shared engine, beside
//! the sibling suite that pins what a target which DOES answer decides — so nothing it
//! asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures — a binary that does not link blocks every release: a suite whose
//! services the OWNING crate's own test harness already mounts belongs in that crate's test
//! binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
