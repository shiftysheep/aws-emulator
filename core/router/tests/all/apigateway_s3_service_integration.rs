// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives in that crate instead of in this one's single integration-test
//! target, whose compiled code has to stay inside the link budget.
//!
//! It mounted Amazon API Gateway, Amazon S3 and IAM on ONE engine of its own — never the
//! assembled router — and the API Gateway crate's suites mount exactly those three the same way,
//! so the rule it reads (a deployed method whose integration is of type `AWS` is served by MAKING
//! the call its `uri` names, under the role `Integration$credentials` names, with the method
//! response mapped from that service's own answer, for an object and for a bucket alike) is read
//! unchanged at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/apigateway_s3_service_integration.rs`.
//!
//! It is also the harness the `apigateway_s3_*` and `apigateway_iam_query_integration` suites
//! share, so all six moved together and each of them reaches it as `crate::` there exactly as it
//! did here.
