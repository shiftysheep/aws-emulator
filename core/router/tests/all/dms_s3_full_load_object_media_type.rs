// SPDX-License-Identifier: CC0-1.0

//! Merged suite, intentionally empty.
//!
//! It read ONE rule — Amazon S3 reports the media type a write DECLARED on every later read,
//! so a DMS full-load file is served under the type the load's own write declared, whatever
//! media type the source object it moved was stored under — over a full load driven end to
//! end, which is the same rule, driven the same way, as the sibling suite
//! `dms_s3_full_load_target_object_read`.
//!
//! Its rows now live there, as that suite's own media-type dimension: a source staged under a
//! vendor type carrying a parameter and one staged under the generic binary type itself, the
//! `HeadObject` reading of each loaded object beside the `GetObject` one, the reading of each
//! SOURCE object's own declared type, and the two control objects a client writes into the
//! same target bucket — one declaring a type, one declaring none — that tell a writer's
//! declaration apart from the store's default.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate in the workspace, and its compiled code has to stay inside the link
//! budget: two suites driving one rule through one harness is two copies of that drive.
