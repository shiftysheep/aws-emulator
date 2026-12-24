// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays beside the other
//! suites only because an empty module compiles to nothing and this fixer's tool set can write
//! a file but not remove one. The next change to touch this directory should delete it.
//!
//! The rule it used to carry — a bucket whose notification configuration names a Lambda function
//! for an event class invokes that function for every object event whose key every rule of the
//! configuration's key-name `Filter` admits and for no other, WHATEVER CREATED THE BUCKET, the
//! objects it already held when the configuration was recorded being published to nobody and a
//! configuration naming no destination publishing nothing at all — is carried dimension for
//! dimension by the suites beside and below it:
//!
//! * the bucket's PROVENANCE, and the whole chain behind a stack that declares the estate, by
//!   `cfn_deployed_s3_notification_to_lambda_pipeline.rs` in this directory, whose rows already
//!   span where the declared bucket's name came from (a stack parameter, an `Fn::Sub` over the
//!   stack's own name), the template's spelling, the scoping of the grant and of the role, the
//!   key-name filter the declared configuration carries and the Region the stack is deployed
//!   into;
//! * the handler's output location coming from the function's own `Environment` — the value this
//!   file passed from a stack parameter — by the Amazon S3 crate's
//!   `notification_handler_environment_decides_its_output.rs`, over both ways a run is started,
//!   and by `cfn_deployed_pipeline_on_a_started_emulator.rs` here for a value a STACK declared;
//!   the produced package, read back and opened as the archive it claims to be, by that crate's
//!   `notification_handler_environment_decides_its_output.rs` and by
//!   `s3_notification_converts_csv_into_a_workbook.rs` beside it;
//! * which keys the filter admits, the literal and case-sensitive reading of its rules included,
//!   by that crate's `notification_lambda_handler_run.rs` table and
//!   `notification_suffix_rule_case_symmetry.rs`, and the order the estate is wired in by its
//!   `notification_estate_wiring_order.rs`;
//! * the configuration's own edges in time — the objects written before it was recorded reaching
//!   nobody, and a cleared configuration publishing nothing — by that crate's
//!   `notification_covers_writes_after_it_is_recorded.rs` and
//!   `notification_pipeline_dismantling.rs`.
//!
//! What this file added beside all of that was a third copy of the deployed-pipeline trajectory,
//! with its own copies of the signing, dispatch, listing, polling and package-reading helpers.
//! Keeping it cost this test target — the one binary that links every service crate, and the one
//! the release's link-size budget is spent on — more than the coverage it added.
