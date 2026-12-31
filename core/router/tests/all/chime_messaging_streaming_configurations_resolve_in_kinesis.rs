// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a `PutMessagingStreamingConfigurations` resolves every
//! `ResourceArn` it carries against Amazon Kinesis and stores the setting only while Kinesis
//! reports that data stream as one it holds and as server-side encrypted, re-reading that
//! verdict from current Kinesis state at every put. It needed only two of the service crates
//! this crate's one integration-test target links, whose compiled code has to stay inside the
//! link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the Chime
//! SDK Messaging crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/streaming_configurations_resolve_in_kinesis.rs`,
//! which states the harness there.
