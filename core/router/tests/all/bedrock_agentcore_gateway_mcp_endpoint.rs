// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove the MCP endpoint a gateway publishes: that exactly one emulated service claims the
//! host `CreateGateway` published — over the census of gateway, control-plane, data-plane and
//! Lambda request lines, where two claimants would be the router's `500 AmbiguousService` and
//! none its `404 UnknownService` — and that `tools/call` on that endpoint is translated into an
//! invocation of the target's own function, reported as a tool result carrying the one sentence
//! a failed invocation is told with, while a call naming no tool of the gateway never reaches an
//! invocation.
//!
//! All of it now runs, test for test and row for row, in the crate that owns the AgentCore data
//! plane:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/gateway_mcp_endpoint.rs`,
//! beside the relocated sibling that drives the same endpoint's addresses. That test target
//! mounts the same three services on one engine — both AgentCore planes and the Lambda a gateway
//! target resolves against, all three already dependencies of that crate — so nothing it
//! asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
