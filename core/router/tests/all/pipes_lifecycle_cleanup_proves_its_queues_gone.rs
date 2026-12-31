// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of SIX drivings of a single rule, retired so this target
//! links.
//!
//! The rule it drove — a request naming a queue this account no longer holds is refused HTTP 400
//! in the `QueueDoesNotExist` class, beside the legacy query code the model binds to it, carrying
//! the FIXED sentence the wire protocol of the request words that class with, whatever operation
//! was called and however the queue was addressed — is the SAME rule its siblings drive, each
//! after a teardown driven by a different API: `cloudcontrol_deleted_queue_data_plane_refusal`
//! after a uniform control plane's delete, `sns_sqs_pipeline_absent_queue_refusal` and
//! `sns_fan_out_teardown_absence_sentence` on a queue a live fan-out was delivering to. The table
//! of operations and absence forms is the Amazon SQS crate's own `queue_does_not_exist` suite and
//! the AWS Query surface's sentence its `query_compatible_error_envelope` suite. That a pipe runs
//! records from its source queue to its target under the role it is given, and that stopping and
//! deleting it leaves neither behind, is pinned by the EventBridge Pipes suites that drive that
//! lifecycle. So no rule it asserted is unasserted now; what it held alone was one more PRIOR
//! STATE for an absence the siblings already take.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the merge gate refuses every fix while
//! that binary's code reaches past the x86-64 link limit — which it does. A further driving of
//! one rule is binary size spent for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a path should delete it.
