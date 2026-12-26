// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the A2A agent card `GetAgentCard` reports — the document the code deployed to the
//! addressed endpoint of an agent runtime serves at the route a card is read at, read in the
//! session the request names, with an agent or alias that resolves to nothing refused as the
//! modelled 404 and a deployment that serves no card there as the modelled 424 — over the table
//! of resolutions that rule generalises over.
//!
//! All of it now runs, row for row, in the crate that owns the read:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/agent_card_is_the_deployed_agents_own.rs`,
//! whose test target mounts the same four services on one engine — the AgentCore data plane and
//! its control plane, Amazon S3 for the code artifact and IAM for the execution role, all of
//! which that crate already depends on and already mounts for the sibling suites that deploy an
//! agent — so nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
