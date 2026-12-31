// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of the rule it drove are owned, each over a
//! table of its own, by the test target of the crate that owns the publisher.
//!
//! It read WHICH metric identities `ListMetrics` answers — the ones something has actually
//! published a datapoint for and no others — over Amazon ECS, CloudWatch and CloudWatch Logs,
//! which it mounted itself rather than through `aws_emulator_router::build_router`. Its two
//! halves live where the services that own them are tested:
//!
//! * the PUBLISHER half (a cluster's Container Insights series exist only once its collection has
//!   something to report on, under the documented dimension sets, with the performance log group
//!   beside them, and nothing at all for a cluster the setting is off for or that holds no task)
//!   is driven on the same three services, mounted the same way, by
//!   `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/container_insights_nothing_to_sample.rs`
//!   — whose rows span WHAT the cluster holds when the collection reads it — and by
//!   `.../tests/all/container_insights_metric_set.rs`, whose rows span the `containerInsights`
//!   values and the placements of the cluster's tasks;
//! * the CLIENT half (an identity appears with its FIRST datapoint, carrying the dimension set
//!   that datapoint carried, and a name nobody published is listed by nothing however full its
//!   namespace is) is CloudWatch's own, and is driven over its own tables by
//!   `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/metric_batch_presence.rs`,
//!   `.../tests/all/metric_datum_dimension_names.rs`, `.../tests/all/put_metric_data_validation.rs`
//!   and `.../tests/all/recently_active_publication.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at the link ceiling the merge gate
//! measures: a binary that does not link blocks every release, and a second driving of rules those
//! crates' own suites already span costs that budget for nothing. Nothing in this directory can
//! remove a file, which is why the husk remains; the next change to touch it should delete it.
