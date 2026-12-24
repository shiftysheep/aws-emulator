// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, so the rule it read is read there —
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/model_invocation_log_cloud_watch_destination_delivery.rs`,
//! which mounts this control plane, the inference plane, CloudWatch Logs and IAM on one engine
//! exactly as this suite did and reads both directions of the switch: an installed destination
//! is delivered to by every invocation, a withdrawn one stops the events and leaves what was
//! delivered where it is, and an account that configured none has nothing put in its group — so
//! a configuration put again is delivered to again. What a delivered record CARRIES is pinned
//! by the inference plane's own `model_invocation_log_cloud_watch_delivery.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
