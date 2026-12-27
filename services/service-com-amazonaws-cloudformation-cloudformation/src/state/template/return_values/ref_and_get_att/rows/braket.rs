// SPDX-License-Identifier: CC0-1.0

//! The Amazon Braket row — the spending limit an `AWS::Braket::SpendingLimit` declares —
//! carried in a file of its own so [`super`] stays inside the line bound this project holds a
//! file to.

use super::*;

/// What `Ref` returns for the spending limit an `AWS::Braket::SpendingLimit` declares, and what
/// `Fn::GetAtt` reads off it.
///
/// "Ref returns the spending limit ARN" (the type's primary identifier); `Fn::GetAtt` reads
/// `SpendingLimitArn` and `CreatedAt`. Amazon Braket MINTS that ARN — `CreateSpendingLimit`
/// takes no identifier for the limit and answers the `spendingLimitArn` it assigned, whose
/// resource path carries a uuid of that service's own (`SpendingLimitArn`:
/// `^arn:aws[a-z\-]*:braket:[a-z0-9\-]+:[0-9]{12}:spending-limit/.*$`) — so the value here is a
/// STAND-IN of that form, which `super::provisioning` re-points at the ARN the create really
/// answered ([`crate::state::provisioner::Provisioner::BraketSpendingLimit`]). `CreatedAt` is
/// that service's clock and is not computed here: it reaches the resource off that service's
/// own report of the limit it created.
pub(super) fn spending_limit_return_values(
    resource_type: &str,
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        BRAKET_ARN_NAMESPACE,
        region,
        &format!(
            "{BRAKET_SPENDING_LIMIT_PATH}/{}",
            generated_uuid(resource_type, name)
        ),
    );
    attributes.insert("SpendingLimitArn".to_string(), arn.clone());
    (arn, attributes)
}
