// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the `AWS/Bedrock-AgentCore` `ActiveSessionCount` gauge end to end — the gauge of each
//! built-in tool rising to the sessions a caller holds open on it, falling back as each one is
//! stopped or its time-to-live runs out, dimensioned on `Service` by the tool those sessions
//! belong to, and no series at all for a tool the account has started no session on — over a
//! table of tools, session counts and resource spreads.
//!
//! All of it now runs, row for row, in the crate that owns the sessions:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/active_session_count_gauge.rs`,
//! whose test target mounts the same three services on one engine — the AgentCore data plane, the
//! AgentCore control plane that owns the browsers and code interpreters, and Amazon CloudWatch,
//! both of which that crate already depends on for this very publication — so nothing it asserted
//! is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite that needs three of those crates belongs in a test target that links three.
