// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it drove is now driven in the crate that owns
//! the service.
//!
//! What it read: the telemetry a container publishes while it runs, read back through the
//! services that hold it, and the PERMISSION DIFFERENTIAL the same rule decides — a task role
//! withholding one action having exactly that call refused while its other calls still land.
//!
//! Where both halves are read now, in the Amazon ECS crate
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`):
//!
//! * `container_published_telemetry.rs` for the publication itself, beside
//!   `container_machine_report.rs`, `container_procfs.rs` and `container_clock_readings.rs`;
//! * `task_role_action_differential.rs` for the differential, added with this retirement: it
//!   mounts AWS X-Ray beside Amazon ECS, IAM, AWS STS and Amazon CloudWatch on one engine exactly
//!   as `core/router/src/lib.rs` mounts them, runs a container whose program submits a trace and
//!   publishes a counter, and reads each back through the service that owns it — X-Ray's own
//!   `GetTraceSummaries` and CloudWatch's own `GetMetricStatistics` — over the rows that grant
//!   both actions and that withhold each of them in turn.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. The file stays only because this
//! tool set can write a file but not remove one; `automod` declares it as an empty module, which
//! runs no test.
