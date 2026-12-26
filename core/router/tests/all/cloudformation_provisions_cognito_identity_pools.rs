// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's driving of the Amazon Cognito Identity resource
//! types a template may declare, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a stack declaring an identity pool and the configurations held on it, created
//! in Amazon Cognito Identity and read back there, with what the stack publishes for each
//! resolving in that service.
//!
//! Where the rule stays pinned: the CloudFormation crate's own target mounts Amazon Cognito
//! Identity beside CloudFormation and drives the same provisioning —
//! `cognito_role_attachment_identity.rs` (the pool's role configuration really in force in
//! Amazon Cognito Identity, `GetIdentityPoolRoles` driven by nothing but the published `Ref`,
//! over the role sets a declaration states and the deployments that swap and re-point it),
//! `cognito_principal_tag_identity.rs` and `cognito_resource_types.rs` (what a declaration of
//! each type is admitted as and what it publishes) — all in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land, and a driving of rules the owning
//! crate already pins beside the service that owns them is the first thing to go.
//!
//! Nothing else in this directory reads anything from this file.
