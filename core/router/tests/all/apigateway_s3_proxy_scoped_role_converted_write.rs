// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives in that crate instead of in this one's single integration-test
//! target, whose compiled code has to stay inside the link budget.
//!
//! The rule it reads — the conversion an `AWS` integration states about its request payload is
//! independent of whether the `credentials` role may make the call, so a write the grant admits
//! stores exactly the converted bytes and one it does not stores nothing — is read unchanged, over
//! the same rows, at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/apigateway_s3_proxy_scoped_role_converted_write.rs`,
//! beside the harness it shares with `apigateway_s3_service_integration` there.
