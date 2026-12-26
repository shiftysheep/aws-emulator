// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! as `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/
//! published_event_names_its_execution.rs`, unchanged row for row.
//!
//! What a `Task` state's event publication names, and what a rejected entry makes of the
//! task, spans Step Functions, EventBridge and Amazon SQS — and that crate's own test
//! target already links all three, so nothing it reads needs the assembled emulator. The
//! file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64
//! release is measured against.
