// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate now carries.
//!
//! What it held — that the WorkSpace Instance `CreateWorkspaceInstance` reports IS a managed
//! Amazon EC2 instance of the account, launched with the configuration `ManagedInstance`
//! carries, reported under the `InstanceId` EC2 minted, refused as EC2 refuses it, and shut
//! down when the WorkSpace Instance is torn down — needs WorkSpaces Instances and Amazon EC2
//! and nothing else, and the WorkSpaces Instances crate DEPENDS on the service that owns
//! instances, so it mounts both on one engine in its own test binary exactly as
//! `core/router/src/lib.rs` mounts them.
//!
//! Its rows are read there, over the same axes — the image, the instance type, how the network
//! is named, the storage and user data a launch carries, and where the instance's tags come
//! from — in
//! `services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/tests/all/\
//! ec2_managed_instance_propagation.rs`, which believes the instance exists only because
//! `ec2:DescribeInstances` reported it. Nothing it asserted is unasserted now.
//!
//! It is empty rather than kept because this crate's ONE integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
