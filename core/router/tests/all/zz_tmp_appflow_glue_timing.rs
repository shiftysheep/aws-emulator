// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: what it drove now lives in the crate that owns the run
//! it drove, as
//! `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/tests/all/\
//! flow_run_outlives_its_caller.rs`.
//!
//! It drove a cataloging Amazon AppFlow flow run on the assembled emulator — the run record the
//! start reports, the terminal status it reaches and the Glue Data Catalog tables it registers.
//! It needs three services on one engine, and all three are ones the OWNING crate's test target
//! already mounts: Amazon S3 and Amazon Web Services Glue stand beside Amazon AppFlow there as
//! dev-dependencies.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against: a suite that needs none of that assembly belongs beside
//! the service it drives. (This fixer's tool set can write a file but not remove one; the next
//! change to touch this directory should delete it.)
