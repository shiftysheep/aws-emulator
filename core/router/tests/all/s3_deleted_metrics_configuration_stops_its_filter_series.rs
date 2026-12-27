// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! publisher it reads.
//!
//! Every row and every assertion of it now lives in
//! `services/service-com-amazonaws-s3-amazons3/tests/all/metrics_configuration_series_lifecycle.rs`,
//! which mounts Amazon S3 and CloudWatch over one engine exactly as this suite did — that
//! crate already carries CloudWatch as a dependency, so its own test target links the two
//! services the rule needs and nothing else.
//!
//! The move is the one this test target asks for: it links every service crate of the
//! workspace and every suite of this directory at once and stands at its link ceiling, so a
//! rule two crates can agree on inside one of them is read there rather than here.
