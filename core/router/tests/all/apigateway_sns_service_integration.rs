// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It was, by its own header, "the cross-service twin of the owning crate's own
//! `tests/all/sns_service_integration.rs`": the SAME rule — a deployed method whose `AWS`
//! integration names an Amazon SNS topic action is served by MAKING that call, and the message
//! attributes the integration sets are the ones the topic's subscribers are delivered — asked of
//! the assembled router rather than of a suite's own services. Both halves of what it read
//! survive:
//!
//! * the rule itself, over more `uri` forms, more parameter sources, more bodies and more roles,
//!   in `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/sns_service_integration.rs`,
//!   which mounts Amazon SNS and Amazon SQS beside API Gateway on its own engine and reads the
//!   delivered message back through the subscriber's own queue;
//! * that an `AWS` integration's hop is served by the ASSEMBLED emulator, in the sibling router
//!   suites that drive one through the whole router — `apigateway_sqs_service_integration`,
//!   `apigateway_kinesis_backend_verb`,
//!   `apigateway_kinesis_read_path_and_void_answers` and
//!   `apigateway_aws_integration_denial_names_the_role_session`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that only
//! restates a rule two sets of suites already pin costs that budget for nothing.
