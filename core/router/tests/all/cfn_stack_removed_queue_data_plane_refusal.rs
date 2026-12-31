// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of SIX drivings of a single rule, retired so this target
//! links.
//!
//! The rule it drove — a request naming a queue this account no longer holds is refused HTTP 400
//! in the `QueueDoesNotExist` class, beside the legacy query code the model binds to it, carrying
//! the FIXED sentence the wire protocol of the request words that class with, whatever operation
//! was called and however the queue was addressed — is the SAME rule its siblings drive, each
//! after a teardown driven by a different API. Its own sibling
//! `cloudcontrol_deleted_queue_data_plane_refusal` takes that refusal after a uniform control
//! plane removed the queue, which is the same write-through negative control over the same two
//! planes; the Amazon SQS crate's `queue_does_not_exist` suite drives the table of operations and
//! the absence forms against that service, and its `query_compatible_error_envelope` suite pins
//! the AWS Query surface's own sentence. That a stack's teardown really removes the
//! `AWS::SQS::Queue` resources it owned is pinned by the CloudFormation suites that provision and
//! tear those queues down. So no rule it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the merge gate refuses every fix while
//! that binary's code reaches past the x86-64 link limit — which it does. A further driving of
//! one rule is binary size spent for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a path should delete it.
