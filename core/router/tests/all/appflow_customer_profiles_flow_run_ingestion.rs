// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the ingest it
//! drove, as
//! `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/tests/all/\
//! appflow_flow_run_ingestion.rs`.
//!
//! It drove an on-demand Amazon S3 → Amazon Connect Customer Profiles flow run and read what
//! the run left behind — the run's own accounting, the profiles and profile objects the keyed
//! records became, and the dead-letter reports the unkeyable ones were published as. It needs
//! four services on one engine, and all four are ones the OWNING crate's test target already
//! mounts: Amazon AppFlow is that crate's own dependency, and Amazon S3 and Amazon SQS stand
//! beside it as dev-dependencies. Every row, and the wire each of them drives, moved across
//! unchanged.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against: a suite that needs none of that assembly belongs beside
//! the service it drives. (This fixer's tool set can write a file but not remove one; the next
//! change to touch this directory should delete it.)
