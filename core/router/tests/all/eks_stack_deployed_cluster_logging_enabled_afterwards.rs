// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the assembled router, of the COMBINATION of two
//! rules the suites beside it each pin whole.
//!
//! What it held: a CloudFormation-provisioned `AWS::EKS::Cluster` declaring no `Logging`, whose
//! `/aws/eks/<cluster name>/cluster` group is absent until an `UpdateClusterConfig` enabling log
//! types on it reports `Successful`, after which that group holds one stream per enabled type,
//! named after the control plane component whose logs the type carries — over a table of how
//! many types one enabling update turns on and which ones they are.
//!
//! Where those rules are asserted now: [`crate::cloudformation_eks_cluster_logging`] pins what a
//! stack's own `Logging` declaration carries to Amazon EKS and exports at CREATE time, with
//! CloudFormation making the create and CloudWatch Logs owning the group;
//! [`crate::eks_disabled_logging_then_enabled_reaches_cloudwatch_logs`] pins the
//! enabled-afterwards half — the absence while every type is off, the walk of the enabling
//! `UpdateClusterConfig` to `Successful`, and the group CloudWatch Logs then serves — over a
//! wider table of configurations with every request signed and verified; and
//! [`crate::eks_control_plane_logs`] pins the component each type's stream is named after. What
//! this file added was only their COMBINATION on one cluster: nothing in either rule is a
//! property of how the cluster came to exist, which is what the rule it stated says itself.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A driving of rules a sibling already pins, differing only in which
//! call made the cluster, is where that reach is bought most cheaply. The file stays because
//! `automod` declares one module per `.rs` file beside it and the tooling that emptied this one
//! cannot remove a file; the next change to touch this directory should delete it.
