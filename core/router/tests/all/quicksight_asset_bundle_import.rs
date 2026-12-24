// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests, as
//! `services/service-com-amazonaws-quicksight-quicksight-20180401/tests/all/asset_bundle_import.rs`,
//! beside the export suite it is the other half of.
//!
//! Every call it made reached Amazon QuickSight or the object store a staged bundle is read
//! from — both of them crates the QuickSight crate already mounts in its own suites — so it
//! needed no service this crate alone assembles.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a suite that
//! needs a single service costs that budget nothing where it belongs.
