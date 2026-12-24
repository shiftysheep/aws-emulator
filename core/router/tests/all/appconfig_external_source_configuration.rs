// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts, so every rule it read now lives there.
//!
//! It read how a configuration profile whose `LocationUri` names a Systems Manager Parameter
//! Store parameter is served — the content the deployed selector resolves to at both readers,
//! the version that answered reported back, and the two spellings the location may name the
//! parameter by. The AppConfig crate mounts Parameter Store and the AppConfig data plane beside
//! its own service on one engine, which is how the assembled emulator mounts them, so all of it
//! is read in
//! `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/parameter_sourced_configuration_selector.rs`:
//! `a_deployed_parameter_selector_is_resolved_at_every_read` follows the deployed selector
//! through `GetConfiguration` and the data plane's session poll, over a version number and over
//! a label that is moved between versions, and
//! `a_parameter_sourced_candidate_is_judged_at_the_source_under_either_spelling` reads the
//! control plane's own reader of a configuration version, `ValidateConfiguration`, and the gate
//! a deployment passes, over both the `ssm-parameter://` and the ARN spelling of the location.
//! Which store a `LocationUri` names at all is read by that crate's
//! `state::configuration_sources` unit tables.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
