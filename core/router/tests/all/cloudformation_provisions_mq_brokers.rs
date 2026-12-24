// SPDX-License-Identifier: CC0-1.0

//! Moved: this suite needed only CloudFormation and Amazon MQ, so it lives in the crate that
//! owns the resource provider under test —
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/cloudformation_provisions_mq_brokers.rs`,
//! where Amazon MQ is mounted beside CloudFormation by the suite's own router, exactly as that
//! crate's other suites mount the service owning their declared type.
//!
//! Nothing is left here: a target of this crate links EVERY service crate and every suite beside
//! it, so a suite that two services can serve belongs in the owning crate rather than in this one.
