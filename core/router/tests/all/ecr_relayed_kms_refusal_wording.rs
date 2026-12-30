// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read what Amazon ECR tells a caller when the KMS key its `CreateRepository` names cannot
//! be granted on — this service's own fixed opening for a relayed failure, with KMS's answer
//! behind it — a rule that needs Amazon ECR and the key service it DEPENDS on
//! (`service-com-amazonaws-kms-trentservice`, a regular dependency of that crate, reached through
//! the in-process callback) and nothing else. Its rows were MOVED, assertion for assertion, into
//! the owning crate's own test binary, at
//! `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/tests/all/\
//! relayed_kms_refusal_wording.rs`, where KMS is mounted beside the registry over ONE engine
//! exactly as it is here — the arrangement that crate's `tests/all/layer_object_data_key.rs`
//! already uses — so nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs a service and a service that one depends on belongs in the owning service's
//! own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
