// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the sibling
//! `apigateway_stage_execution_log_data_trace` made, and for the same reason.
//!
//! It crossed two rules the owning crate's suites each already read: WHICH `methodSettings` entry
//! of a deployed REST stage gates a served request's execution log (the entry keyed by the method
//! it reached, then the stage-wide one), and WHICH method-path key a resource at any depth — the
//! root, a child, a grandchild, a parameterised one — and its verb are addressed under.
//!
//! Both halves are read in
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/`, on a router
//! that crate builds with AWS IAM, CloudWatch Logs and (for the service-integration rows) Amazon
//! DynamoDB mounted beside API Gateway (`rest_api_lifecycle::gateway_with_iam_and_logs`,
//! `gateway_with_dynamodb_iam_and_logs`), so the assembled one adds nothing to either:
//!
//! * which ENTRY is in force, and that one method's entry decides nothing about a sibling's, is
//!   `stage_execution_log_method_key_scope.rs` (a per-method entry over no stage-wide entry, over
//!   a stage-wide `OFF` and under a stage-wide `INFO`, with the data trace of the entry in force
//!   against the one it overrides), beside `stage_method_level_logging_level.rs` (per-method keys
//!   over the VERBS of one resource) and `stage_execution_log_per_stage_scope.rs` (the entry one
//!   stage carries deciding nothing about another stage of the same api);
//! * what each level WRITES — nothing at `OFF`, only the failure entries of a request answered
//!   with an error at `ERROR`, those and the informational steps at `INFO` — is
//!   `stage_execution_log_failure_lines.rs` and
//!   `stage_execution_log_service_integration_levels.rs`;
//! * which KEY a method path at any resource depth, parameterised segments included, is written
//!   and reported under is `method_setting_documented_method_path_key.rs`,
//!   `stage_method_settings_key.rs`, `method_setting_one_token_method_path.rs` and
//!   `method_setting_resource_half_spellings.rs`;
//! * the group API Gateway publishes for the stage is `stage_execution_log_group_published.rs`.
//!
//! Each of those reads its outcome back through CloudWatch Logs' own `FilterLogEvents` on one
//! shared engine, exactly as this suite did, so nothing that only the assembled router could see
//! is lost.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that only
//! crosses two rules its siblings already pin costs that budget for nothing. `automod` declares
//! it as an empty module, which runs no test.
