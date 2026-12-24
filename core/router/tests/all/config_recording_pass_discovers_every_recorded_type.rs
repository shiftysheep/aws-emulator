// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over two resource types, of rules the OWNING crate
//! now pins over a far wider table.
//!
//! What it held: that a RECORDING customer managed configuration recorder records a
//! configuration item for every resource of a type its recording group covers whatever the
//! type is (driven over `AWS::SQS::Queue` and `AWS::S3::Bucket`), that the whole-type and the
//! batch reads answer from that same inventory and report a key it holds nothing for by
//! OMISSION at HTTP 200 rather than by an error, and that a recorder which has processed a
//! recording event reports `lastStatus` `Success` with a `lastStatusChangeTime` rather than
//! the transient `Pending` the start left behind.
//!
//! Where each of its readings is asserted now, all of it inside
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/`, which mounts
//! each owning service beside Config on one engine:
//!
//! * the rule itself, along the axis this suite generalised over — the resource TYPE — is
//!   driven there per type, each row reading the recorded item back through the discovered
//!   resources and the configuration history: `recorder_discovers_other_service_resources`
//!   (`AWS::S3::Bucket`, including a bucket's DELETION and every narrowing of the read),
//!   `recorded_queue_across_every_read_surface` and `queue_configuration_echo_and_deletion`
//!   for `AWS::SQS::Queue`, and `recorder_discovers_ec2_instances`,
//!   `recorder_discovers_iam_roles`, `recorder_discovers_iam_managed_policies`,
//!   `recorder_discovers_lightsail_resources`, `recorder_discovers_acm_certificates`,
//!   `recorder_discovers_apigatewayv2_stages` and `recorder_discovers_lambda_functions` for
//!   the rest — a dozen types against this suite's two;
//! * the batch surface over a SET of recorded and absent keys, in the orders one request can
//!   carry them — `batch_get_resource_config`;
//! * a well-formed key the account recorded nothing for, answered by omission by the batch and
//!   select reads and refused only by the history read — `unrecorded_resource_keys`;
//! * the inventory the select surface answers from — `select_resource_config` and
//!   `recorded_inventory_drives_the_read_surface`;
//! * the recorder's own status, `Pending` until an event has been processed and `Success` with
//!   the instant it changed at afterwards — `recorder_status_reports_the_event_it_processed`.
//!
//! So nothing it asserted is unasserted now, and the axis it existed for is covered more
//! widely than it covered it.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule the owning crate pins over a wider table is where
//! that reach is bought most cheaply, and this was the largest of them.
//!
//! What is left is this file, and only because `automod` declares one module per `.rs` file
//! beside it and the tooling that emptied this one cannot remove a file; `automod` declares it
//! as an empty module, which runs no test, and the next change to touch this directory should
//! delete it.
