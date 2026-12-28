// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove what a deployed agent WROTE being readable from the log group its runtime endpoint
//! vends — one log event per line, in the order written, in a stream named for the session,
//! whatever the run came to, with a card read delivering to the same code and a run that writes
//! nothing leaving the group as the create vended it — over the table of writes that rule
//! generalises over.
//!
//! All of it now runs, test for test and row for row, in the crate that owns the invocation:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/runtime_output_reaches_the_runtime_log_group.rs`,
//! whose test target mounts the same five services on one engine — the AgentCore data plane and
//! its control plane, Amazon S3 for the code artifact, IAM for the execution role and CloudWatch
//! Logs for the group — all of which that crate already depends on and already mounts for the
//! sibling suites that deploy an agent and read its log group, so nothing it asserted is
//! asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
