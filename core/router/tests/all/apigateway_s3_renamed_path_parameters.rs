// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives in that crate instead of in this one's single integration-test
//! target, whose compiled code has to stay inside the link budget.
//!
//! The rule it reads — a `NONE` method takes no identity decision, and every `{placeholder}` of an
//! `AWS` integration's `uri` is addressed at whatever its own mapped SOURCE carries for this
//! request, whatever the two are spelled — is read unchanged, over the same rows, at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/apigateway_s3_renamed_path_parameters.rs`,
//! beside the harness it shares with `apigateway_s3_service_integration` there.
