// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, and the rule it read is now pinned there.
//!
//! It drove a metric alarm over a CUSTOM-namespace series that starts breaching only after the
//! alarm was written, and read two things: that an alarm whose series holds nothing to grade
//! rests where the write left it and executes no action, and that the first evaluation after a
//! breaching datapoint of a CLOSED period is published moves it to `ALARM` and executes the SNS
//! action that transition fires, the notification arriving on the queue subscribed to the topic.
//!
//! Both halves are read, over a wider table, by
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/the_open_period_is_withheld_whatever_the_series_resolution.rs`,
//! on the CloudWatch, SNS and SQS services that crate's own harness mounts: its rows declare the
//! alarm first and read it settled with nothing published and its subscribed queue empty, publish
//! into the period the clock is in, and then assert the move to `ALARM` once that period closes
//! together with the one notification it delivers — over two storage resolutions, two periods and
//! two comparisons. The span an evaluation is owed after the WRITE is read by the sibling
//! [`crate::cloudwatch_alarm_action_is_owed_a_span_after_the_write`], and the same clock-driven
//! delivery over the whole mounted service set by
//! [`crate::cloudwatch_breaching_alarm_fires_through_the_whole_router`] and
//! [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`].
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate, the x86-64 release refuses to link a binary whose code reaches further than the
//! merge gate's limit, and nothing in this checkout can remove a file. It asserts nothing, on
//! purpose.
