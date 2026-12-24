// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crates' own test
//! targets link, so both halves of what it read are read there — which call a delivered record
//! names, and its layout, by the INFERENCE plane's own
//! `model_invocation_log_cloud_watch_delivery.rs`, and the WIRING that decides whether anything
//! is delivered at all by
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/model_invocation_log_cloud_watch_destination_delivery.rs`,
//! which mounts this control plane, the inference plane, CloudWatch Logs and IAM on one engine
//! exactly as this suite did.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
