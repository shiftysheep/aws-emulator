// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives in that crate instead of in this one's single integration-test
//! target, whose compiled code has to stay inside the link budget.
//!
//! The rule it reads — a method whose integration is of type `AWS` relays the refusing service's
//! own status and its own error document, whose contextual element names the resource the MAPPED
//! integration request addressed — is read unchanged, over the same rows, at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/apigateway_s3_relayed_refusal_document.rs`,
//! beside the harness it shares with `apigateway_s3_service_integration` there.
