// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! control plane it drives.
//!
//! What it drove: `AttachClusterNodeVolume` resolving the EBS volume it names against Amazon
//! EC2 before the cluster the request addresses — the accepted attach of a volume
//! `ec2:CreateVolume` handed out, and the relayed refusal of an identifier EC2 holds no volume
//! for, in both of the id forms the member admits and with the addressed cluster present and
//! absent.
//!
//! It needed SageMaker and Amazon EC2 and nothing else, and the SageMaker crate's own test
//! binary already mounts that pair on one engine (`tests/all/hyperpod_node_placement.rs`), so
//! every row of it now runs at
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/cluster_node_volume_resolves_in_ec2.rs`,
//! over the same two services on one shared engine and over the same rows.
//!
//! It is relocated rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A driving that needs only services the owning crate's own test binary
//! mounts is where that reach is bought most cheaply. Nothing here is imported by another
//! suite.
