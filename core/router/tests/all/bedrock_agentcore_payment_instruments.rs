// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the AgentCore payments plane's instruments resolving their payment MANAGER against
//! the control plane that owns it — a minted manager served and listed from the data plane's
//! own records, and one nothing created refused `AccessDeniedException` (403) with the plane's
//! fixed sentence, leaving the store untouched — over both operations of that surface.
//!
//! All of it now runs, row for row, in the crate that owns the instrument surface:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/payment_instruments_resolve_their_manager.rs`,
//! whose test target mounts the AgentCore data plane and its control plane on one engine — the
//! control plane is one of that crate's own dependencies and is already mounted by the sibling
//! suites that resolve a data-plane call against it — so nothing it asserted is asserted
//! anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
