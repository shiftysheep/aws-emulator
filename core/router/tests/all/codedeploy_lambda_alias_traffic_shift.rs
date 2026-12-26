// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns the
//! service it drove, which mounts the same services on one engine.
//!
//! It read two rules of a CodeDeploy deployment of the `Lambda` compute platform. Both are
//! read, over wider tables, by the CodeDeploy crate's own integration target — which mounts
//! AWS Lambda and CloudWatch beside CodeDeploy on ONE engine, exactly as this suite did, and
//! drives each through its own front door:
//!
//! * that a deployment reaching `Succeeded` has repointed the alias its AppSpec names at the
//!   AppSpec's `TargetVersion` with no weighted routing left behind —
//!   `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/lambda_traffic_shift.rs`,
//!   whose rows span the version targeted, the direction of the shift, an alias that was
//!   already splitting its invocations, which revision member carries the AppSpec and which of
//!   the two formats it is written in, with the alias read back through `GetAlias`; and
//!   `tests/all/lambda_traffic_shifting.rs` beside it for the INCREMENTS the shift is walked
//!   in and the window they hold open;
//! * that an alarm of the deployment's effective `alarmConfiguration` sounding MID-SHIFT stops
//!   the deployment (`Stopped`, `errorInformation.code` `ALARM_ACTIVE`) and that the rollback
//!   its `DEPLOYMENT_STOP_ON_ALARM` configuration asks for puts the alias back on the version
//!   it was shifting from — `tests/all/lambda_traffic_shifting.rs`, with
//!   `tests/all/alarm_blocked_lambda_release.rs` for an alarm already sounding before the
//!   first increment and `tests/all/alarm_stopped_deployments.rs` for the gate itself over the
//!   alarm states, the configuration's origin and the rollback it creates.
//!
//! Nothing it asserted was dropped. The file is left without items because that is how this
//! crate retires a suite: this crate's one integration-test target links every service crate
//! and every suite of this directory and stands at the link ceiling the x86-64 release can
//! link, so a suite the owning crate's own target already carries adds nothing to it.
