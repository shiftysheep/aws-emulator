// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its
//! in-process sibling pins whole.
//!
//! What it held — an add-on the control plane reports `ACTIVE` IS a workload of the cluster it
//! was installed on, so the replica count its `configurationValues` names is the count that
//! workload reports and converges to, an `UpdateAddon` carrying another count moves both, and a
//! `DeleteAddon` that preserves nothing takes the workload off the cluster — is driven over the
//! SAME rows (the count the install asks for, the count the update then asks for, and whether
//! the install pins a build of the catalogue) by the owning crate's own suite
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/addon_configuration_reaches_the_workload.rs`
//! (the in-process driving beside this file,
//! [`crate::eks_addon_configuration_runs_in_the_dialled_cluster`], has since been husked for the
//! same link budget, and the nodes such a workload converges over stay pinned by
//! [`crate::eks_nodegroup_nodes_join_the_cluster_api`]).
//! What is DROPPED is the second driving of those rows on the started binary's front door: the
//! signed front door, the TLS dial of the published Kubernetes address verified by the published
//! authority alone, and the presigned kubeconfig token that dial carries are no longer read for
//! THIS rule — they stay read, over the same front door, by the started-binary suites beside
//! this file.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a second driving of rows a sibling already carries is what that budget
//! buys least with.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
