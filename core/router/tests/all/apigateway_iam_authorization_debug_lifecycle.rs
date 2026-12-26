// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the DEBUGGING-lifecycle drive of an `AWS_IAM`-authorized REST
//! method, whose every leg is read by a suite that owns it.
//!
//! What it held: one estate (a stack-archived handler, a table behind it, a role with an inline
//! document, a deployed stage) driven through the sequence a client debugging an authorization
//! failure makes — the control-plane reads of the api's resources and of the method's
//! `authorizationType`, the IAM reads of the role and its inline document, a signed request to
//! the stage that is either served or refused `403`, a `TestInvokeMethod`, the records the run
//! left in the function's own log group, a client's `DeleteLogGroup` and the refusal of a second
//! one, and a teardown whose every delete is answered and whose resources are gone from the next
//! read.
//!
//! Where each leg is read now — the three its own header named, and the owning crates for the
//! reads:
//!
//! * WHICH grants the gate admits, and the `403` an unauthorized principal is answered —
//!   [`crate::apigateway_iam_authorized_invoke`], which owns that rule over its own table of
//!   documents;
//! * the handler's own envelope as the stage maps it —
//!   [`crate::apigateway_proxy_stage_surfaces_its_handlers_envelope`];
//! * what an invocation leaves in the function's log group —
//!   [`crate::apigateway_proxy_lambda_ddb_pipeline`];
//! * the control-plane reads: `resourceMethods` keyed by the verbs put on a resource, the
//!   embedded method only where `embed=methods` asked for it, no map at all for a resource
//!   carrying none, and the `authorizationType` a method reports — the owning crate's own
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/\
//!   rest_api_lifecycle.rs`, whose test target links that crate alone;
//! * a log group taken away by a client's delete, the next describe of that name reporting
//!   nothing and a SECOND delete refused `ResourceNotFoundException` — the owning crate's own
//!   `services/service-com-amazonaws-cloudwatchlogs-logs-20140328/tests/all/log_core_loop.rs`.
//!
//! What is NOT retained, stated plainly: the SEQUENCE itself — that those calls, made one after
//! another over one estate, each terminate with an answer computed from the records as they
//! stand — and the IAM reads of the role and its inline document as part of it. Each call of the
//! sequence is pinned where it is listed above; what went is the one drive that made them all in
//! order.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and its compiled code
//! has to stay inside the size ceiling the x86-64 release links under — a binary that does not
//! link blocks every release. This suite was the largest of its family and asked seven crates
//! for legs its siblings and the owning crates pin one by one, so it is the coverage that costs
//! that binary the most and buys the least. What is left is this file, and only because the
//! fixer tool set that wrote it can write a file but not remove one; `automod` declares it as an
//! empty module, which runs no test. The next change able to delete a file should delete it.
