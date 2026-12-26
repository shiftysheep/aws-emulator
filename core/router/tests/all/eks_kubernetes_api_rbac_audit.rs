// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! test target links.
//!
//! It drove a cluster's Kubernetes API — the `rbac.authorization.k8s.io/v1` group it
//! serves, the identity an access entry maps an IAM principal to, the decision the RBAC
//! objects take, and the audit record each request leaves in the cluster's own log group
//! — over IAM, STS, Amazon EKS and CloudWatch Logs on one engine. The Amazon EKS crate
//! DEPENDS on all three of those peers (its `Cargo.toml` names the IAM, STS and
//! CloudWatch Logs crates, over the one shared engine), so its own integration-test
//! target links every service the rule spans and the rule is pinned there, in
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/kubernetes_api_rbac_audit.rs`,
//! with the harness it lent its two sibling suites beside it.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget the merge gate measures: a binary that does not link blocks every release.
//! `automod` compiles every file beside it, so this one is still declared; it asserts
//! nothing, on purpose.
