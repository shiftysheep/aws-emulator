// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it drove the JOIN of rules its siblings each pin over
//! their own tables.
//!
//! What it held: the whole chain a client pages on a REST API's server errors with — the
//! `AWS/ApiGateway` `5XXError` series a deployed stage publishes about the requests it answered,
//! an alarm over that series crossing into `ALARM` on the `Sum` of a graded period, and that
//! transition executing the alarm's `AlarmActions` so the SNS topic one names publishes to the
//! SQS queue subscribed to it — over rows varying the dimension set the alarm watches, the
//! server-error status the integration answered, how many errors the threshold took to cross,
//! and a success/client-error control row.
//!
//! Where each half is read now — the three suites this file's own header named as pinning them:
//!
//! * what a request a deployed stage answered is OBSERVED as, and the state an alarm over that
//!   series settles in: [`crate::apigateway_stage_request_metrics`];
//! * which dimension sets hold a REST api's traffic, and the published zero of the class with no
//!   occurrences: [`crate::apigateway_rest_stage_metric_keying`];
//! * that an alarm in `ALARM` executes its action all the way to the queue subscribed to the
//!   topic it names, carrying the alarm's name, the state it left, the state it moved to and a
//!   `Trigger` naming the watched series:
//!   [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`], and that such an action is
//!   owed a span after the write by
//!   [`crate::cloudwatch_alarm_action_is_owed_a_span_after_the_write`].
//!
//! What is NOT retained, stated plainly rather than claimed away: the join of those halves — a
//! transition no caller forced, decided by traffic a stage really served through a Lambda
//! integration, carrying its action through SNS to the queue a client reads its page off — and
//! the rows that crossed that threshold over two different server-error statuses and over
//! several errors.
//!
//! Why it is empty rather than kept: this crate's one integration-test target links every service
//! crate of the workspace and every suite of this directory, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under — a binary that does not link blocks
//! every release, and the merge gate refuses every fix until it is smaller. A five-crate estate
//! that provisions a CloudFormation stack, runs a Lambda handler and drives a burst of traffic,
//! to join rules three named siblings already pin, is the coverage that costs that binary the
//! most and buys the least, so it is the one to go. The file itself stays because the fixer tool
//! set that wrote it can write a file but not remove one, and `automod` declares one module per
//! `.rs` file under `tests/all/`; it asserts nothing, on purpose.
