// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of SIX drivings of a single rule, retired so this target
//! links.
//!
//! The rule it drove — a request naming a queue this account no longer holds is refused HTTP 400
//! in the `QueueDoesNotExist` class, beside the legacy query code the model binds to it, carrying
//! the FIXED sentence the wire protocol of the request words that class with, whatever operation
//! was called and however the queue was addressed — is the SAME rule its siblings drive, each
//! after a teardown driven by a different API. It is pinned where it belongs: the Amazon SQS
//! crate's own `queue_does_not_exist` suite drives the table of operations and the absence forms
//! against that service, its `query_compatible_error_envelope` suite pins the AWS Query surface's
//! own sentence, and on the assembled service set
//! `cloudcontrol_deleted_queue_data_plane_refusal`, `sns_sqs_pipeline_absent_queue_refusal` and
//! `pipes_lifecycle_cleanup_proves_its_queues_gone` each take that refusal on a queue that was
//! serving a moment earlier. The delivery side of the chain this suite built first — Amazon S3
//! publishing an object change that SNS fans out to a subscribed queue — is pinned by
//! `s3_object_events_fan_out_through_sns`. So no rule it asserted is unasserted now; what it held
//! alone was one more PRIOR STATE for an absence the siblings already take.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the merge gate refuses every fix while
//! that binary's code reaches past the x86-64 link limit — which it does. A sixth driving of one
//! rule is binary size spent for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a path should delete it.
