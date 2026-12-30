// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target mounts, and its whole rule is read there.
//!
//! It read that a Resilience Hub metrics export WRITES the account's metrics into an Amazon
//! S3 bucket, where a client lists and reads them — the destination the request names or the
//! service's own when it names none, the terminal `Success` of an export the object store
//! took and the terminal `Failed`, with its reason and no location, of one it would not, and
//! the exported document carrying one record per assessment this service holds.
//!
//! The export's write goes through the in-process callback into this emulator's own object
//! store, so the suite mounts Amazon S3 beside Resilience Hub on one engine — which the
//! OWNING crate's integration-test target does too, the object store being one of its
//! dev-dependencies, while this crate's one integration-test target links every service
//! crate and its compiled code has to stay inside the link budget.
//!
//! The same rule, over the same two services on one shared engine, now runs at
//! `services/service-com-amazonaws-resiliencehub-awsresiliencehub/tests/all/application_lifecycle.rs`,
//! in its `metrics_export_into_a_bucket` module.
