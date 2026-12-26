// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It drove a Glue job run whose terminal `Glue Job State Change` reaches the permissioned SQS
//! target of its rule, for the documents in the forms a client's SDK submits them in — over
//! Glue, IAM, Amazon S3, EventBridge and Amazon SQS, every one of them a dependency of the Glue
//! service crate — so it needed none of the other service crates this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget.
//!
//! It now lives, unchanged but for the router it builds and the awsQuery element reader it
//! carries itself, at
//! `services/service-com-amazonaws-glue-awsglue/tests/all/glue_job_run_reads_the_documents_a_client_submits.rs`.
