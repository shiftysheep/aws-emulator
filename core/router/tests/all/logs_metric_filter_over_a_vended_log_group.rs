// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It varied ONE metric filter over a log group another service vends its own logs into — the
//! workflow type filling the group, the form of the filter pattern, the form of the metric value,
//! the unit and the dimension — over the same three-crate topology its sibling
//! `logs_metric_filter_fan_out_over_a_vended_group` drives. That sibling states the same rule (a
//! record delivered into a log group is an ingestion into it, so it is run against the metric
//! filters the group holds, and CloudWatch answers for what they publish) over the WIDER table:
//! several filters at once over the same delivered records, their namespaces and metric names,
//! which record of a run each pattern selects including a nested member of a record's own detail, a
//! literal, a weighted and a non-integer metric value, a filter nothing matches, and all three
//! metric readers.
//!
//! The two dimensions that sibling does not carry are pinned outside this directory:
//!
//! * the `unit` a published datapoint carries, including the modelled default for a transformation
//!   that states none (`MetricTransformation$unit` — "If you omit this, the unit is set as None"),
//!   is tabled by the CloudWatch Logs crate's own `metric_filter_extraction` suite, which reads the
//!   unit of every datapoint a filter publishes over a table of stated and omitted units;
//! * which WORKFLOW TYPE's runs fill the group is Step Functions' own vending, tabled by the
//!   `sfn_*` suites of this directory; what this rule needs of the group is a delivered record,
//!   whichever workflow type produced it.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
