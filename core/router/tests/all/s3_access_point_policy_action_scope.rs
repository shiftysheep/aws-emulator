// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate's own test target
//! and a live sibling of this directory already drive between them.
//!
//! It read which calls an ACCESS POINT's own policy decides and over which resource: an access
//! point is a named data path onto one bucket, so a call addressed to it is authorized against
//! that document in addition to the caller's identity documents and the bucket's policy, and an
//! explicit `Deny` in it refuses the call 403 `AccessDenied` while the same call addressed to the
//! bucket is served.
//!
//! Where its axes are read now, as its own header already recorded:
//!
//! * `services/service-com-amazonaws-s3-amazons3/tests/all/access_point_data_plane.rs` spans the
//!   same tables over a SUPERSET of its rows — every OPERATION (the read, the HEAD, the write,
//!   the listing and the delete, each read back through the bucket), every ADDRESS form (the ARN
//!   and the alias as the first path segment and the `<name>-<account-id>` endpoint host label),
//!   the form of the key, what the policy says, and where the grant comes from;
//! * `core/router/tests/all/s3_access_point_policy_denial.rs`, which stays, drives that same
//!   chain through BOTH services' own APIs, so the access point created by S3 Control's own
//!   `CreateAccessPoint` is still what a data-plane call is judged against.
//!
//! What those two do NOT carry between them, stated plainly rather than glossed over: the
//! owning crate's suite records the access point and its policy through the store methods S3
//! Control writes them with rather than through `CreateAccessPoint` and `PutAccessPointPolicy`
//! themselves, and the sibling that does drive both services' own APIs drives the object READ
//! alone — so the WRITE, the DELETE and the bucket-level LISTING through an access point minted
//! by S3 Control's own API are the one axis this file held that nothing drives now. The rule
//! they were rows of is pinned; this address of it is not, and a change that can afford the
//! reach should add those three operations to
//! `core/router/tests/all/s3_access_point_policy_denial.rs` rather than restore this file.
//!
//! Why it is empty rather than kept: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release, and the gate refuses every fix while it is over. A second driving of rows the owning
//! crate's own target already carries is where that reach is bought most cheaply, which is the
//! trade the other husks of this directory record.
//!
//! `automod` declares it as an empty module, which runs no test, because this target refuses a
//! file it cannot declare and the fixer tool set that wrote this file can write a path but not
//! remove one; the next change able to remove a path should delete it. It asserts nothing, on
//! purpose.
