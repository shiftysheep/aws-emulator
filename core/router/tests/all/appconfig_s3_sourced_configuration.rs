// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts, so every rule it read now lives there.
//!
//! It read how a configuration profile whose `LocationUri` names an Amazon S3 object is served
//! — the deployed object VERSION's bytes and media type at both readers, the version staying
//! pinned while a later write at the key mints another, and the deployment-time resolution that
//! refuses a version the object store does not hold. The AppConfig crate mounts Amazon S3 and
//! the AppConfig data plane beside its own service on one engine, which is how the assembled
//! emulator mounts them, so all of it is read in
//! `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/s3_sourced_configuration.rs`:
//! `an_s3_backed_configuration_is_read_at_the_deployed_object_version` for this service's own
//! reader, `a_deployed_object_version_is_served_to_the_data_plane_poll` for the reader a running
//! application uses, and
//! `a_deployment_naming_an_object_version_the_store_does_not_hold_is_refused` for the gate; the
//! reads made THROUGH the profile's retrieval role are read beside them in
//! `tests/all/s3_retrieval_role.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
