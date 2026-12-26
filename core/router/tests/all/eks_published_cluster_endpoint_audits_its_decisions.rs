// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! test target links.
//!
//! It drove the ADDRESS an Amazon EKS cluster publishes for its Kubernetes API server —
//! that it is one this emulator answers that cluster's API on, that the access policies
//! its access entry associates decide what a client dialling it may do, and that each
//! decision is recorded in the cluster's own audit stream under the username the entry
//! maps — over IAM, STS, Amazon EKS and CloudWatch Logs on one engine. The Amazon EKS
//! crate depends on all three of those peers, so its own integration-test target links
//! every service the rule spans and the rule is pinned there, in
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/published_cluster_endpoint_audits_its_decisions.rs`,
//! beside the harness it drives.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget the merge gate measures. `automod` compiles every file beside it, so this one is
//! still declared; it asserts nothing, on purpose.
