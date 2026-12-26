// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's driving of an `AWS::ECR::SigningConfiguration`
//! declaration, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the call Amazon ECR's own `PutSigningConfiguration` is made with for such a
//! declaration, the configuration that registry then answers, the refusal a second declaration
//! gets while the registry already holds one, and the configuration's removal with the stack.
//!
//! What stays pinned, and what does not: the half of the rule CloudFormation owns on its own —
//! that the type is admitted from the published catalogue and reports the identity and return
//! values its own "Return values" section publishes — is pinned over its own table by
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/ecr_signing_configuration_resource_type.rs`,
//! which that suite's header already names as the division of labour between the two. The
//! cross-service half this file drove is retired with it, and its rows belong in that same
//! crate's target, which already links Amazon ECR
//! (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921` in its manifest) and can
//! mount it beside CloudFormation exactly as this suite did.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land.
//!
//! Nothing else in this directory reads anything from this file.
