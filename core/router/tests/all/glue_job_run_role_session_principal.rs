// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It drove a Glue job run whose script calls Amazon S3 as the run's own session, over Glue,
//! IAM, Amazon S3 and the token service — every one of them a dependency of the Glue service
//! crate — so it needed none of the other service crates this crate's one integration-test
//! target links, whose compiled code has to stay inside the link budget.
//!
//! It now lives, unchanged but for the router it builds and the two awsQuery wire readers it
//! carries itself, at
//! `services/service-com-amazonaws-glue-awsglue/tests/all/glue_job_run_role_session_principal.rs`.
