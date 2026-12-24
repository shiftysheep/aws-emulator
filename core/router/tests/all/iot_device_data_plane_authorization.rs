// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove WHO the IoT data plane's REST routes are served to and what a DEVICE call to them
//! is answered, and every call it made was answered by the AWS IoT control plane or the AWS
//! IoT data plane — the pair the owning crate's own integration target already mounts on one
//! engine, exactly as `core/router/src/lib.rs` mounts them. The suite now lives there, as
//! `services/service-com-amazonaws-iot-awsiotservice/tests/all/device_data_plane_authorization.rs`,
//! with every route, row and assertion unchanged.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
