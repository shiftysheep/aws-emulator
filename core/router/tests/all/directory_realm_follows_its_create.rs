// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! What it held: which DOMAIN a Directory Service Data GROUP projection answers for — that a
//! realm-valued member reports the fully qualified domain name the create of THAT directory was
//! given. The sibling suite `ds_data_plane_access_and_realm`, which stays, pins that same
//! derivation for the USER projections and for the organizational unit the objects are named
//! in, and
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/data_realm_trust_and_account_activity.rs`
//! pins the realm SCOPE a data-plane call may ask about across both planes — so the rule itself
//! stays graded; what is gone with this file is a second reading of it over the group
//! projections.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release. This suite needed
//! the Directory Service control and data planes and nothing else (it used the harness that
//! mounts those two on a router of its own rather than the assembled one), so it was never a
//! suite of the target that links every service: the surviving suites of this family belong
//! beside the two already in that service's own crate, and the next change to the family should
//! move them there rather than grow this target again.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test.
