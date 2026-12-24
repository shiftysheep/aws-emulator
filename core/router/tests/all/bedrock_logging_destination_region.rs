// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, so its rules are read there —
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/logging_destination_region.rs`,
//! which mounts Amazon S3 beside the Bedrock control plane on one engine exactly as this suite
//! did (the object store is a dev-dependency of that crate, so its test target stages the very
//! buckets the control plane's in-process callback asks about).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
