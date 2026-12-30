// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the siblings
//! `apigateway_dynamodb_service_integration` and `apigateway_sns_service_integration` made, and
//! for the same reason.
//!
//! It read what a deployed REST stage's EXECUTION LOG carries about the requests its `AWS`
//! service integration served and what the DATA TRACE adds to it: nothing at `OFF`, only the
//! entries reporting the failure of a request the stage answered with an error at `ERROR`, those
//! and the informational steps at `INFO`, and the payload line per transformation point the
//! request crossed only where the entry's own data trace is on.
//!
//! The OWNING crate reads that same rule over a WIDER table, on a router it builds with Amazon
//! DynamoDB, AWS IAM and CloudWatch Logs mounted beside API Gateway
//! (`rest_api_lifecycle::gateway_with_dynamodb_iam_and_logs`), so the assembled one adds nothing
//! to it:
//!
//! * `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_execution_log_service_integration_levels.rs`
//!   drives the PRODUCT of every documented `MethodSetting$loggingLevel` with the data trace both
//!   ways, each over a request the stage SERVED through its integration and one whose
//!   `Integration$credentials` names a role the account holds nothing under — where this suite
//!   drove the same pair of outcomes over a subset of those rows;
//! * `stage_execution_log_failure_lines.rs` in that crate pins WHICH lines of a trace each level
//!   writes, and `stage_execution_log_data_trace_gate.rs` the same gate over an `AWS_PROXY`
//!   integration;
//! * `stage_execution_log_group_published.rs` pins the group API Gateway publishes for the stage,
//!   and `account_logging_role.rs` the account CloudWatch role the whole gate stands on.
//!
//! Every one of those reads its outcome back through CloudWatch Logs' own `FilterLogEvents` on
//! one shared engine, exactly as this suite did, so nothing that only the assembled router could
//! see is lost. That an `AWS` integration's hop is served by the ASSEMBLED emulator stays read by
//! the sibling router suites that drive one through the whole router —
//! `apigateway_sqs_service_integration`, `apigateway_kinesis_backend_verb`,
//! `apigateway_kinesis_read_path_and_void_answers` and
//! `apigateway_aws_integration_denial_names_the_role_session`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that only
//! restates rules the owning crate already pins over wider rows costs that budget for nothing.
//! `automod` declares it as an empty module, which runs no test.
