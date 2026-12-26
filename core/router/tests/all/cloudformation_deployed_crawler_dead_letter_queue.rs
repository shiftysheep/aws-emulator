// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the rule it
//! drove.
//!
//! It drove an event-mode Glue crawler whose whole estate — the bucket with its notification
//! configuration, the event queue, the dead-letter queue its `RedrivePolicy` names, the queue policy
//! admitting the object store's publication, the crawl role, the catalog database and the crawler —
//! is deployed as ONE CloudFormation stack, over three rows of `maxReceiveCount` and three forms of
//! a body no object change can be read out of: the body drained by the receive that read it, nothing
//! published to the `DlqEventQueueArn` queue, the change the bucket itself published catalogued as a
//! partition, and the crawler back at `READY` with its last crawl `SUCCEEDED`.
//!
//! Every row of it now runs in the Glue crate's own
//! `services/service-com-amazonaws-glue-awsglue/tests/all/cfn_deployed_event_mode_crawler_dead_letter_queue.rs`,
//! which mounts CloudFormation, IAM, Amazon S3 and Amazon SQS beside Glue on one engine — the same
//! services the template reaches — deploys the same template through CloudFormation's own API and
//! makes the same assertions.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
