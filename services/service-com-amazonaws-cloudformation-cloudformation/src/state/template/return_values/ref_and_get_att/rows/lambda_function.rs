// SPDX-License-Identifier: CC0-1.0

//! The `AWS::Lambda::Function` row — what `Ref` returns for a function a stack declares and what
//! `Fn::GetAtt` reads off it — carried in a file of its own so that type's row lives together and
//! [`super`] stays inside the line bound this project holds a file to.

use super::*;

/// What `Ref` returns for the function an `AWS::Lambda::Function` declares, and what `Fn::GetAtt`
/// reads off it.
///
/// "Ref returns the function name"; `Fn::GetAtt`: `Arn`, `SnapStartResponse.ApplyOn` and
/// `SnapStartResponse.OptimizationStatus`. `SnapStartResponse` is a COMPOSITE return value, so
/// each of its members is published under its own dotted name, and both values are AWS Lambda's
/// own account of the function (`GetFunctionConfiguration`'s `SnapStart`) — so the create
/// re-points them at that service's answer
/// ([`crate::state::provisioning::lambda_function`]), exactly as a DB instance's endpoint members
/// are re-pointed. What stands in until then is what the declaration asks for: the `ApplyOn` it
/// states, or the documented default for a function that states none (`None`: nothing is
/// snapshotted), and an `OptimizationStatus` of `Off`, since this resource is the function itself
/// and the member reports `On` only for a qualified published version.
pub(super) fn function_return_values(
    region: &str,
    name: &str,
    properties: &Value,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    attributes.insert(
        "Arn".to_string(),
        ::emulator_server::emulator_arn("lambda", region, &format!("function:{name}")),
    );
    attributes.insert(
        format!("{LAMBDA_SNAP_START_ATTRIBUTE}.{LAMBDA_SNAP_START_APPLY_ON}"),
        declared_snap_start_apply_on(properties),
    );
    attributes.insert(
        format!("{LAMBDA_SNAP_START_ATTRIBUTE}.{LAMBDA_SNAP_START_OPTIMIZATION_STATUS}"),
        SNAP_START_NOT_OPTIMIZED.to_string(),
    );
    (name.to_string(), attributes)
}
