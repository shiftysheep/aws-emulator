// SPDX-License-Identifier: CC0-1.0

//! A RELOCATED suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, so it is read there instead.
//!
//! What it held — that a deployed method whose integration is of type `AWS` MAKES the call its
//! `uri` and its integration request name against the named service, under the role
//! `Integration$credentials` names, and answers with that service's own document mapped through
//! the integration response whose `selectionPattern` matches the status it answered with, for
//! every action, `uri` form, parameter source and message body in its table, with the role
//! deciding whether the call is made at all — now lives in API Gateway's own crate, at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/sqs_service_integration.rs`,
//! beside the siblings that pin the same rule for the other service backends
//! (`kinesis_service_integration`, `sns_service_integration`, `dynamodb_service_integration`,
//! `step_functions_service_integration`, `apigateway_s3_service_integration`). That crate takes
//! IAM as a dependency and Amazon SQS as a dev-dependency, so its test target mounts all three
//! on one engine exactly as `core/router/src/lib.rs` mounts them; the two helpers the suite took
//! from `crate::sqs_query_documents` (the document reader and the refusal reader) travelled with
//! it as its own.
//!
//! Why it moved: this crate's one integration-test target links EVERY service crate of the
//! workspace, and its compiled code has to stay inside the link budget the merge gate enforces for
//! the x86-64 release — a binary that does not link blocks every release. A suite whose services
//! one service crate already mounts is where that reach is bought most cheaply, so it is bought
//! there. It asserts nothing here, on purpose, and is kept only because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare; the
//! next change to touch this directory should delete it.
