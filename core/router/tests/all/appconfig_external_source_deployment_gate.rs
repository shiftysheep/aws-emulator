// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts, so the rule it read now lives there.
//!
//! It read that the candidate a configuration profile's validators judge when a deployment is
//! started is the content the named version has AT THE STORE the profile's `LocationUri` names,
//! so a deployment whose version's content at that store the validators reject is refused and
//! writes no deployment record. The AppConfig crate mounts Parameter Store and the AppConfig
//! data plane beside its own service on one engine, so that rule is read in
//! `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/parameter_sourced_configuration_selector.rs`
//! by `a_parameter_sourced_candidate_is_judged_at_the_source_under_either_spelling`, over both
//! readers of a configuration version and over both spellings of the location; the verdicts a
//! `JSON_SCHEMA` validator itself reports are tabled by that crate's
//! `json_schema_validator_gate` and `validate_configuration_verdict`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
