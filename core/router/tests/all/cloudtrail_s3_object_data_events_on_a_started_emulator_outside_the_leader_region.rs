// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a delivery the
//! owning crate already pins, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: one log file per admitted S3 object call, under the documented key layout
//! beneath the trail's own `S3KeyPrefix`, for a client configured for a Region other than the
//! partition's leader.
//!
//! Who holds that delivery now: the CloudTrail crate's own
//! `tests/all/trail_log_file_delivery_of_s3_object_data_events.rs`, which owns the reader for a
//! delivered file and pins what each record carries, and
//! [`crate::cloudtrail_api_call_events_route_by_name_and_region`], which pins — on the started
//! binary this target already pays for — that a call is logged in the Region it was signed for
//! rather than in the Region every unread value falls back to.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a
//! delivery the owning crate already pins is where that reach is bought most cheaply. It asserts
//! nothing, on purpose.
