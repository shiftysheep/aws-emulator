// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the sibling
//! `apigateway_sns_service_integration` made, and for the same reason.
//!
//! It read two rules, and the OWNING crate reads both of them over its own rows, on a router it
//! builds with Amazon DynamoDB and IAM mounted beside API Gateway
//! (`rest_api_lifecycle::gateway_with_dynamodb_and_iam`), so neither needs the assembled one:
//!
//! * that a deployed method whose integration is of type `AWS` is served by MAKING the call its
//!   `uri` names, under the role `Integration$credentials` names, and that the method response
//!   is that service's own answer mapped by the integration response the status selects, in
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/dynamodb_service_integration.rs`
//!   (a read, a key the table does not hold, a write the table then reports, a role whose
//!   policies do not allow the call), beside `dynamodb_integration_template_written_item.rs`
//!   and `dynamodb_query_integration.rs` in that same crate for what the rendered template
//!   wrote, and `integration_role_assume_gateway_response.rs` for the role this service cannot
//!   assume;
//! * that a method answered from a stage's cache cluster does NOT perform its integration
//!   again, and that an invalidation ask from a caller that may not invalidate is answered as
//!   `MethodSetting$unauthorizedCacheControlHeaderStrategy` says, in that crate's
//!   `stage_response_cache.rs` (rows over every modelled strategy value) and
//!   `stage_cache_hit_mapping.rs` (a hit that does not read the table again).
//!
//! That an `AWS` integration's hop is served by the ASSEMBLED emulator stays read by the
//! sibling router suites that drive one through the whole router —
//! `apigateway_sqs_service_integration`,
//! `apigateway_kinesis_backend_verb`, `apigateway_kinesis_read_path_and_void_answers` and
//! `apigateway_aws_integration_denial_names_the_role_session`. The hop to Amazon DynamoDB in
//! particular is read from here on in the owning crate's own harness, which mounts DynamoDB and
//! IAM beside API Gateway on one engine rather than through the assembled router.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that only
//! restates rules two sets of suites already pin costs that budget for nothing. `automod`
//! declares it as an empty module, which runs no test.
