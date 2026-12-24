// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate now carries.
//!
//! What it held — that a volume `CreateVolume` of WorkSpaces Instances reports IS an Amazon EBS
//! volume of the account, so EC2's own reads resolve the reported id to a volume of the
//! requested zone, size, type, performance, encryption state and tags, EC2's own writes act on
//! it, a delete makes it disappear there, and a refusal leaves that reading exactly as it was —
//! needs WorkSpaces Instances and Amazon EC2 and nothing else, and the WorkSpaces Instances
//! crate DEPENDS on the service that owns EBS volumes, so it mounts both on one engine in its
//! own test binary exactly as `core/router/src/lib.rs` mounts them.
//!
//! Its rows are read there, over the same axes — the volume type, the size, the performance
//! members, the encryption state and key, the zone, and where the tags come from — in
//! `services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/tests/all/\
//! ebs_volume_propagation.rs`, with the refusal halves in that crate's `volume_lifecycle.rs`,
//! `volume_configuration_validation.rs` and `ebs_attachment_propagation.rs`. Nothing it
//! asserted is unasserted now.
//!
//! It is empty rather than kept because this crate's ONE integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
