// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays beside the other
//! suites only because an empty module compiles to nothing and this fixer's tool set can write
//! a file but not remove one. The next change to touch this directory should delete it.
//!
//! The rule it used to carry — a bucket whose notification configuration names a Lambda function
//! for an event class invokes that function for every object event whose key every rule of the
//! configuration's key-name `Filter` admits and for no other, and every resource of such a
//! pipeline can then be removed in the order a client removes them, each read-back reporting the
//! removal — is carried leg for leg by the suites beside and below it:
//!
//! * the DERIVED OBJECT a converting handler writes, over the assembled router, by
//!   `s3_notification_converts_csv_into_a_workbook.rs` in this directory, which drives the same
//!   wiring and opens the produced package as the archive it claims to be; and, for a location
//!   the function's own `Environment` decides, by the Amazon S3 crate's
//!   `notification_handler_environment_decides_its_output.rs`;
//! * the TEARDOWN — the bucket emptied through its own paginated listing, the configuration
//!   cleared, and the function, the role and the bucket removed, each read-back reporting the
//!   removal, and a write made after each step published to nobody — by that crate's
//!   `notification_pipeline_dismantling.rs`;
//! * which keys the filter admits, the literal and case-sensitive reading of its rules included,
//!   by that crate's `notification_lambda_handler_run.rs` table and
//!   `notification_suffix_rule_case_symmetry.rs`, the order the estate is wired in by its
//!   `notification_estate_wiring_order.rs`, and the configuration's own edges in time by its
//!   `notification_covers_writes_after_it_is_recorded.rs`;
//! * the whole deployed shape of the same chain, template spelling, grant scoping and Region
//!   included, by `cfn_deployed_s3_notification_to_lambda_pipeline.rs`.
//!
//! What this file added beside all of that was one more copy of that trajectory with its own
//! copies of the signing, dispatch, listing, polling and package-reading helpers. Keeping it cost
//! this test target — the one binary that links every service crate, and the one the release's
//! link-size budget is spent on — more than the coverage it added.
