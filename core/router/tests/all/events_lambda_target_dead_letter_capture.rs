// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! dependencies mount, so it now lives there, in
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/lambda_target_dead_letter_capture.rs`,
//! with every row and every assertion it carried — what an undeliverable Lambda target's
//! `DeadLetterConfig` queue holds: the bytes that target would have received, beside the
//! `RULE_ARN`, `TARGET_ARN`, `ERROR_CODE` and `ERROR_MESSAGE` of the handover that failed.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a suite
//! whose services one crate already mounts costs that budget nothing when it runs there.
