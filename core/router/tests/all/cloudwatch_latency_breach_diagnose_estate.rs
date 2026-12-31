// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it drove is stated and spanned, over a table
//! rather than over the one estate this file deployed, by the test target of the crate that owns
//! it.
//!
//! It deployed a Fargate latency-breach estate as one CloudFormation stack over nine services it
//! mounted itself — IAM, the token service, Amazon EC2, CloudWatch Logs, CloudWatch, Systems
//! Manager, AWS Lambda, Amazon ECS and CloudFormation — and drove the whole diagnose trajectory
//! across it. Where each of its rules lives now:
//!
//! * the alarm reported with the configuration its declaration states, and a window's percentile
//!   deciding whether the alarmed series breaches, are driven over a SET of declarations and
//!   windows, on both wires this service serves, by
//!   `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/latency_breach_diagnose_reads.rs`;
//! * the component series holding the readings the workload really published and no others, with
//!   an undeclared component answering an empty `Datapoints` rather than data or a refusal, by
//!   `.../tests/all/latency_breach_component_decomposition.rs`;
//! * repeated `PutMetricData` over the same time stamps accumulating samples, at every period a
//!   read may ask for and either `StorageResolution`, by `.../tests/all/counts_are_occurrence_counts.rs`
//!   and `.../tests/all/metric_data.rs`;
//! * a deployed alarm's `StateValue` being the verdict of its own declaration over the datapoints
//!   its series holds, in either direction and at either sub-minute cadence, by
//!   `.../tests/all/alarm_m_of_n_directions.rs`, `.../tests/all/just_published_period_grading.rs`
//!   and `.../tests/all/breach_held_while_the_metric_breaches.rs`;
//! * every read of the trajectory answering from the deployed estate and changing nothing a later
//!   caller sees, by `.../tests/all/due_datapoints_on_a_read.rs`;
//! * a running container delivering its output to the stream its `awslogs` configuration names, by
//!   `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/service_container_log_delivery.rs`
//!   and `.../tests/all/service_steady_state_awslogs_markers.rs`;
//! * a deleted stack being answered for by name no longer, by the CloudFormation crate's own
//!   stack-deletion suites.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at the link ceiling the merge gate
//! measures: a binary that does not link blocks every release, and a second driving — over one
//! estate — of rules the owning crates already span over tables is where that budget is bought
//! back most cheaply. Nothing in this directory can remove a file, which is why the husk remains;
//! the next change able to delete one should delete it.
