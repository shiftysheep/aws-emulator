// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target mounts, and its whole rule is read there.
//!
//! It read that a Resilience Hub resource mapping names a physical resource that REALLY
//! EXISTS — `CreateAppVersionResource` resolves the `physicalResourceId` it is handed
//! against the service owning a resource of the stated `resourceType`, refuses the mapping
//! with the modelled 400 `ValidationException` where that service answers that it holds no
//! such resource, accepts one no owning service answered for, and leaves a draft whose only
//! mapping was refused unpublishable.
//!
//! Two crates have to agree for that to hold (Resilience Hub asks, the owning service
//! answers), and the OWNING crate's integration-test target mounts both sides: the object
//! store, the queue service, the notification service and the database are its
//! dev-dependencies, while this crate's one integration-test target links every service
//! crate and its compiled code has to stay inside the link budget.
//!
//! The same rule, over the same services on one shared engine, now runs at
//! `services/service-com-amazonaws-resiliencehub-awsresiliencehub/tests/all/app_version_resources.rs`,
//! in its `resource_mapping_existence` module.
