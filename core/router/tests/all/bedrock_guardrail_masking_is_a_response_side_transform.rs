// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, so its rules are read there —
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/guardrail_masking_is_a_response_side_transform.rs`,
//! which mounts the Bedrock control plane and the Bedrock Runtime inference plane on one engine
//! exactly as this suite did (the inference plane is a DEPENDENCY of that crate, not a
//! dev-dependency, so its test target links both sides of the rule).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
