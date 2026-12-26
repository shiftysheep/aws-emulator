// SPDX-License-Identifier: CC0-1.0

//! Intentionally EMPTY, and carrying no test.
//!
//! The `sagemaker` signing-name claim table — which of the nine services sharing that SigV4
//! name claims each request — stays where the router crate owns it, in
//! `core/router/tests/all/sagemaker_signing_name_routing.rs`, mounted beside every other
//! service of the workspace. Nothing of it is asserted here.
//!
//! The file exists only because the tool set that wrote it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change to
//! touch this directory should delete it.
