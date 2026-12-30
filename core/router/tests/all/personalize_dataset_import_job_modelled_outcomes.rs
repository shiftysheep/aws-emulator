// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! operation it drove.
//!
//! It read that every `CreateDatasetImportJob` submission is answered with one of the
//! operation's own modelled outcomes, and that the provisioning chain the import carries
//! ends in a campaign the inference plane serves. Every service it needed — the Amazon
//! Personalize control plane, Amazon Personalize Runtime and Amazon S3 on one shared
//! engine — is one the OWNING crate's own test harness already mounts, so the table and
//! the chain now run there, in
//! `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/inference_pipeline/dataset_import_job_modelled_outcomes.rs`,
//! with a row added for a submission that names no service role.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
