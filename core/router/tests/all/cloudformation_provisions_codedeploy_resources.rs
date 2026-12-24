// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of the CodeDeploy resource types
//! declared by a stack, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring an application, a deployment group and a deployment
//! configuration, each created in CodeDeploy's own control plane and read back through that
//! service's own reads — over the rows a declaration varies along (which of the three types,
//! named or generated, the compute platform, the tag filters, the deployment style and
//! whether a revision deploys as soon as it is declared).
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation
//! and CodeDeploy on one engine itself rather than through `core/router/src/lib.rs`, which is
//! the same assembly the CloudFormation crate's own harness makes: its rows belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries for other resource types, where they cost
//! this binary nothing. Nothing else in this directory reads anything from this file.
