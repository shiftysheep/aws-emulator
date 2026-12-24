// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the ONE write a device's report makes to a job execution, through both
//! operations of the IoT Jobs data plane that perform it, and every call it made was
//! answered by that data plane or by the AWS IoT control plane — the pair the owning crate
//! already depends on and now mounts on one engine in its own integration target, exactly
//! as `core/router/src/lib.rs` mounts them. The suite now lives there, as
//! `services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/tests/all/device_update_write_sequence.rs`,
//! with every row and assertion unchanged.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
