// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's driving of an `AWS::EKS::AccessEntry` declaration,
//! kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring an access entry on a cluster, created through Amazon EKS's
//! own `CreateAccessEntry` and read back through that service's own read, with the policies a
//! declaration associates and the entry's removal with the stack.
//!
//! What stays pinned, and what does not: that a stack really creates its EKS resources in the
//! owning service and tears them down with the stack is pinned by the CloudFormation crate's
//! own `eks_cluster_workload_provisioning.rs` and `eks_cluster_workload_teardown.rs`, beside
//! `eks_cluster_nested_configurations.rs` for the members a declaration carries, all in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`. The access-entry
//! rows this file drove are retired with it, and they belong in that same crate's target, which
//! already links Amazon EKS and Amazon EC2 (`service-com-amazonaws-eks-awswesleyfrontend` and
//! `service-com-amazonaws-ec2-amazonec2` in its manifest) and can mount them beside
//! CloudFormation exactly as this suite did.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land.
//!
//! Nothing else in this directory reads anything from this file.
