// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove the address a gateway's published MCP endpoint answers on — the published
//! `gatewayUrl` as handed back, with a trailing separator, with repeated separators, with the
//! protocol's transport path joined on once and twice, and the four addresses under it that
//! publish nothing — for both kinds of client the endpoint is composed for, each served address
//! shown to be the same endpoint by the tool listing it answers with and to apply the gateway's
//! `AWS_IAM` authorizer to an unsigned request.
//!
//! All of it now runs, test for test and row for row, in the crate that owns the AgentCore data
//! plane:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/gateway_mcp_transport_path.rs`,
//! whose test target mounts the same three services on one engine — both AgentCore planes and
//! the Lambda a gateway target resolves against, all three already dependencies of that crate —
//! so nothing it asserted is asserted anywhere less. The one reading of the transport it shared
//! with the sibling suite beside this file is a handful of lines, which the relocated suite
//! states for itself.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
