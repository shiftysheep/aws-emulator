// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove a create of a table's column-statistics task settings on the assembled emulator and
//! asserted three things, each of which the AWS Glue crate's own suites already table — over more
//! rows than this one carried, on an emulator that mounts beside Glue exactly the services each
//! rule needs:
//!
//! * that a create stating no schedule stores the settings and starts the one run they configure,
//!   that a second create while that run is in flight is the modelled in-flight refusal and
//!   persists nothing, and that a stop leaves the next create free to start a run of its own —
//!   `services/service-com-amazonaws-glue-awsglue/tests/all/column_statistics_task_settings_first_run.rs`;
//! * that such a run reads the objects behind the covered table out of the emulator's own Amazon
//!   S3, settles `SUCCEEDED` with no `ErrorMessage`, and makes the figures it computed readable
//!   through `GetColumnStatisticsForTable` — `tests/all/column_statistics_computation.rs` of that
//!   same crate, which mounts Amazon S3 beside Glue on one engine and stages the objects through
//!   that service's own `PutObject`;
//! * that a create naming a role the account's own IAM shows AWS Glue cannot assume starts no run
//!   and stores no settings — `tests/all/execution_role_admission.rs` of that same crate, which
//!   mounts IAM beside Glue on one engine and seeds the role through IAM's own API.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
