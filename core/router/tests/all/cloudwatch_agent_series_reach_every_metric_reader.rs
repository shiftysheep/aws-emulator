// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of two rules its siblings already pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: the series a guest's CloudWatch agent published, read back through each of the
//! account's three metric readers, over the assembled emulator.
//!
//! Who holds the two rules it composed now:
//!
//! * [`crate::cloudwatch_agent_publishes_its_configured_guest_series`] — the suite whose
//!   front-door helpers this one borrowed — drives the same estate over the same four services
//!   and pins that the Run Command invocation reaches a terminal status and that each series the
//!   agent's configuration declares (and no measurement it does not) becomes one of the account's
//!   own metrics;
//! * the CloudWatch crate's own suites pin that EVERY reader of the account's metrics answers
//!   from the same observations, whoever published them — `published_data_is_queryable` reads one
//!   publish back through `GetMetricStatistics` and `GetMetricData` side by side, and
//!   `metric_read_identity`, `unit_read_identity` and `metrics_and_alarms` span the catalogue read
//!   beside them — so the agreement of the readers is pinned where those operations live, over
//!   wider tables than this file's rows.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! that is the COMPOSITION of two rules each pinned over a wider table is where that reach is
//! bought most cheaply. It asserts nothing, on purpose.
