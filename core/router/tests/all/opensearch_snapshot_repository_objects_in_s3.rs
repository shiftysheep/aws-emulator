// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: both halves of what it read are read in the crate that
//! owns the service it drove, the way the other empty suite files beside it are
//! (`opensearch_audit_log_publishing_prerequisite`, `opensearch_domain_vpc_network_interfaces`).
//! `automod` declares this file as a module of this target with nothing in it.
//!
//! What it read:
//!
//! * that a domain's snapshot API writes a repository's blobs into the bucket its settings name
//!   under the declared `base_path` and nowhere else, that deleting one snapshot removes exactly
//!   the blobs that snapshot wrote, and that every blob of ANOTHER repository of the same bucket
//!   is left byte for byte as it was with its own snapshot still readable and still restorable —
//!   moved, with its table of base-path arrangements (two siblings under one prefix, a
//!   repository at the bucket ROOT beside one under a prefix, and a path whose text is a prefix
//!   of the other's), into
//!   `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//!   snapshot_repositories.rs`, whose own rows already span the base-path forms, the restore and
//!   the refusals, and which reads every object back through the seam `s3:ListObjectsV2` and
//!   `s3:GetObject` serve, with Amazon S3 holding the bucket in the SAME shared engine;
//! * that the address `DomainStatus$Endpoint` publishes is one a client can open a connection to
//!   and that this emulator serves the whole OpenSearch REST surface at the root of it — read by
//!   that crate's `tests/all/domain_plane_address.rs`, which pins the FORM of the published value
//!   and what answers at its root over a table of requests and of domains, and, for the snapshot
//!   surface in particular, by its `tests/all/bulk_loaded_snapshot_to_s3.rs`, which registers an
//!   `s3` repository, takes the snapshot and reads the blobs it wrote back out of the bucket, all
//!   at the published endpoint host.
//!
//! It belongs there rather than here because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. The file itself stays only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change able to delete a path should remove it.
