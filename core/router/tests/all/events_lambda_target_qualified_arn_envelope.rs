// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! dependencies mount, so it now lives there, in
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/lambda_target_qualified_arn_envelope.rs`,
//! with every row and every assertion it carried — the envelope a rule hands its Lambda
//! target, and the qualifier a target ARN naming a version or an alias addresses.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a suite
//! whose services one crate already mounts costs that budget nothing when it runs there.
