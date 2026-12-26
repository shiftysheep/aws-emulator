// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives in that crate instead of in this one's single integration-test
//! target, whose compiled code has to stay inside the link budget.
//!
//! The two halves of the rule it reads — an `AWS` integration naming an action of an AWS QUERY api
//! makes that call in that api's own wire form, and `IntegrationResponse$statusCode` maps the
//! answer onto the METHOD RESPONSE of that status or onto nothing at all — are read unchanged,
//! over the same rows, at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/apigateway_iam_query_integration.rs`,
//! beside the harness it shares with `apigateway_s3_service_integration` there.
