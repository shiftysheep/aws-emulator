// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove the AgentCore CONTROL plane's three dataset LISTINGS through the front door that
//! has to tell two services sharing one SigV4 signing name apart — each listing at both of the
//! request lines it is addressed by, under an emulator that booted the control plane alone and
//! one that booted both planes, over every endpoint host — and the claim census of every
//! `/datasets…` request line the two models bind in that one path space.
//!
//! All of it now runs, test for test and row for row, in the crate that owns the data plane of
//! that path space:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/dataset_listings_reach_the_control_plane.rs`,
//! whose test target mounts BOTH AgentCore planes on one engine — the control plane is a
//! dependency of that crate and is already mounted by the sibling suites that create a dataset
//! and read its generations — so nothing it asserted is asserted anywhere less. The control
//! plane's own crate cannot host it: the data plane depends on that crate, so that crate cannot
//! mount the data plane beside itself.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
