// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read, over a mini-router holding four services, that each member of the two pairs sharing
//! one SigV4 signing name — Amazon S3 with S3 Control under `s3`, and IAM with IAM Toolbox under
//! `iam` — claims only the requests its OWN modelled path space binds, so the assembled router
//! answers neither `AmbiguousService` (two claimants) nor `UnknownService` (none) for a route one
//! of them owns.
//!
//! Both halves are pinned by live suites that drive those same pairs over the PRODUCTION router
//! and assert each service's own answer rather than the absence of a routing refusal:
//!
//! * the `iam` half by [`crate::iam_and_signer_signing_name_routing`], which this suite's own
//!   header already named as carrying it, with the host-style routing signal and the envelope each
//!   service answers in beside it;
//! * the `s3` half by the suites that call BOTH services in one estate — among them
//!   [`crate::s3control_tags_a_general_purpose_bucket`], where a bucket tagged through S3 Control's
//!   `/v20180820/…` path space reports those tags through Amazon S3's own, and
//!   [`crate::s3control_account_prefixed_host_serves_the_access_point_chain`], where the access
//!   point S3 Control creates is read through S3. Neither answer is reachable unless exactly one
//!   service claimed each request, so each of them states this rule over a wider estate than the
//!   five rows this file held.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A second
//! driving of a rule the suites above already pin is that budget spent twice. It asserts nothing,
//! on purpose.
