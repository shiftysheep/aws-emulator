// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — which of the two services sharing the `servicecatalog` signing name
//! claims each request, and the claimant serving it out of its own store and its own
//! modelled refusals — needs AWS Service Catalog and Service Catalog AppRegistry and
//! nothing else: those two are the whole membership of that signing name, and it mounted
//! them on a router of its own rather than the assembled one. It moved unchanged, assertion
//! for assertion, into
//! `services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/tests/all/shared_signing_name_routing.rs`,
//! where both are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs one signing name's two services belongs in one of their own test
//! binaries.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
