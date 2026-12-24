// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: each half of the rule it read is read where that
//! half belongs, and nothing it asserted is unasserted now.
//!
//! It read the id a DynamoDB answer names its request by as a Step Functions `Task` state
//! RELAYS it: one unbroken run of upper-case letters and digits, carried through verbatim
//! rather than minted again, in the request-id token of the SDK exception sentence a failed
//! task reports and in the `SdkResponseMetadata.RequestId` of a succeeded one, with no two
//! calls repeating an id.
//!
//! Where each half is read now:
//!
//! * the refusal path, over both integration families, four actions and two refusal
//!   classes, by
//!   `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/dynamodb_task_refusal_relay.rs`,
//!   which masks the id out of the compared sentence and holds it to the FORM read off
//!   DynamoDB's own answer to the same call;
//! * the success path and the per-call uniqueness, over a write, a read and a delete, by
//!   that crate's `tests/all/dynamodb_relayed_request_id.rs`, with the envelope the id sits
//!   in pinned by its `tests/all/sdk_response_envelope.rs`;
//! * the id DynamoDB's OWN answer carries, which the relay reads it out of, by
//!   `all/per_service_response_request_id_form.rs` for every service at once.
//!
//! Both of those crate suites mount Step Functions and DynamoDB on one engine exactly as
//! `core/router/src/lib.rs` mounts them. The file is left without items because this
//! crate's one integration-test target links every service crate, and its compiled code has
//! to stay inside the link budget.
