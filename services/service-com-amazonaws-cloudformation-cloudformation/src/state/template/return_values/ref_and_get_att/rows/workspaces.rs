// SPDX-License-Identifier: CC0-1.0

//! The two Amazon WorkSpaces rows — the connection alias an `AWS::WorkSpaces::ConnectionAlias`
//! declares and the IP access control group an `AWS::WorkSpaces::WorkspaceIpGroup` declares —
//! carried in a file of their own so [`super`] stays inside the line bound this project holds a
//! file to.

use super::*;
/// The two Amazon WorkSpaces type names and the forms their identities are built on, under the
/// module they live in beside the arms that provision each resource.
use crate::state::provisioning::workspaces_resources;

/// What `Ref` returns for one of the two Amazon WorkSpaces resources, and what `Fn::GetAtt` reads
/// off it.
///
/// Each resource's identifier is one that service MINTS: `CreateConnectionAlias` takes no
/// identifier at all and answers the `AliasId` it drew, `CreateIpGroup` takes the name the group
/// is CALLED by and answers the `GroupId` it drew, and every later call of that API on either
/// resource takes what it answered. So the value here is a STAND-IN of the form each identifier's
/// own pattern fixes (`^wsca-[0-9a-z]{8,63}$` and `^wsipg-[0-9a-z]{8,63}$`,
/// `smithy_query(query="operation",operation="CreateConnectionAlias")` and its sibling), which
/// `super::provisioning` re-points at what the create really answered
/// ([`crate::state::provisioning::workspaces_resources`]).
///
/// What each type PUBLISHES around that identifier differs:
///
/// * an ALIAS publishes the identifier itself — "Ref returns" the `AliasId`, which is also the
///   resource's physical id — beside the `ConnectionAliasState` that service reports the alias
///   in, which for one it has created is the state a read issued after the create answers
///   ([`workspaces_resources::CONNECTION_ALIAS_CREATED_STATE`]);
/// * a GROUP publishes its ARN: "Ref returns" the
///   `arn:<partition>:workspaces:<region>:<account>:workspaceipgroup/<group id>` that service
///   addresses the group as a tagged resource by ([`workspaces_resources::ip_group_arn`]), which
///   is the resource's physical id, and `Fn::GetAtt` reads that ARN beside the `GroupId` inside
///   it.
pub(super) fn row(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    if resource_type == workspaces_resources::WORKSPACES_IP_GROUP {
        let group_id = generated_service_id(
            workspaces_resources::IP_GROUP_ID_PREFIX,
            name,
            workspaces_resources::WORKSPACES_ID_DIGITS,
        );
        let arn = workspaces_resources::ip_group_arn(region, &group_id);
        attributes.insert(
            workspaces_resources::IP_GROUP_ARN_ATTRIBUTE.to_string(),
            arn.clone(),
        );
        attributes.insert(
            workspaces_resources::IP_GROUP_ID_ATTRIBUTE.to_string(),
            group_id,
        );
        return (arn, attributes);
    }
    let alias_id = generated_service_id(
        workspaces_resources::CONNECTION_ALIAS_ID_PREFIX,
        name,
        workspaces_resources::WORKSPACES_ID_DIGITS,
    );
    attributes.insert(
        workspaces_resources::ALIAS_ID_ATTRIBUTE.to_string(),
        alias_id.clone(),
    );
    attributes.insert(
        workspaces_resources::CONNECTION_ALIAS_STATE_ATTRIBUTE.to_string(),
        workspaces_resources::CONNECTION_ALIAS_CREATED_STATE.to_string(),
    );
    (alias_id, attributes)
}
