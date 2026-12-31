// SPDX-License-Identifier: CC0-1.0

//! What a `CreateWorkspace` `clientToken` NAMES, and how a reuse of one is judged.
//!
//! `CreateWorkspace` is `@idempotent` and its `clientToken` is `@idempotencyToken`
//! (`smithy_query(query="operation",operation="CreateWorkspace")`), so a token is the
//! caller's name for ONE create: a client that retries after a timeout presents the token it
//! already sent and must be answered with the workspace that create made rather than with a
//! second one.
//!
//! A token therefore binds to the REQUEST, not merely to the resource. Two things follow,
//! and the record below holds what each needs:
//!
//! * the same token with the SAME parameters is a retry of that create, answered with the
//!   workspace the token already names ([`IdempotentCreate::workspace_id`]);
//! * the same token with DIFFERENT parameters is a different create wearing a used name, so
//!   it is refused with the modelled `ConflictException` (`@httpError` 409) and nothing is
//!   minted — the answer a retrying client needs in order to learn that its token is already
//!   spoken for, instead of silently acquiring a second billable workspace.
//!
//! "Same parameters" is decided by a FINGERPRINT of the request
//! ([`IdempotentCreate::fingerprint`], built by [`create_fingerprint`]) rather than by
//! keeping the request itself: the comparison is about the values the create carried, so the
//! digest is a function of those values and of nothing else. A `TagMap` is a
//! [`std::collections::HashMap`], whose iteration order is its own instance's, so the tags
//! are digested in sorted key order; a LIST's order is part of its value and is kept. The
//! mixing is the shared [`::service_common::stable_hex_id`], so nothing is hand-rolled here.

/// What one spent `clientToken` names: the workspace its create minted, and the fingerprint
/// of the request it was presented with.
///
/// Released with the workspace itself
/// ([`crate::state::ComAmazonawsGrafanaAwsgrafanacontrolplaneState::release_deleted`]), so a
/// token can never outlive the record it names.
#[derive(Debug, Clone)]
pub struct IdempotentCreate {
    /// The workspace the create this token named minted.
    pub workspace_id: String,
    /// [`create_fingerprint`] of that create's own parameters, which a later presentation of
    /// the same token is compared against.
    pub fingerprint: String,
}

/// What separates the parts of one digested member, so a value carrying it cannot be read as
/// two members.
const FIELD_SEPARATOR: char = '\u{1f}';

/// The fingerprint of one `CreateWorkspace` request: a digest of every member it carries
/// APART from the `clientToken` itself, which is the name of the request rather than part of
/// it.
///
/// Each member is digested as `<member><separator><value>`, and an absent optional member is
/// digested as absent rather than as an empty value, so a create that names a member and one
/// that leaves it out never fingerprint alike. A list keeps its order; a map is walked in
/// sorted key order (see the module docs).
#[must_use]
pub fn create_fingerprint(input: &crate::ops::types::CreateWorkspaceInput) -> String {
    /// Append one member's value, or nothing at all when the member is absent.
    fn member(fields: &mut Vec<String>, name: &str, value: Option<&str>) {
        if let Some(value) = value {
            fields.push(format!("{name}{FIELD_SEPARATOR}{value}"));
        }
    }

    /// Append a list member's own order, leading with its length so two lists whose
    /// concatenation coincides digest differently.
    fn list(fields: &mut Vec<String>, name: &str, values: Option<&[String]>) {
        let Some(values) = values else {
            return;
        };
        fields.push(format!("{name}{FIELD_SEPARATOR}{}", values.len()));
        for value in values {
            fields.push(format!("{name}{FIELD_SEPARATOR}{value}"));
        }
    }

    let mut fields: Vec<String> = Vec::new();
    member(
        &mut fields,
        "accountAccessType",
        Some(&input.account_access_type),
    );
    member(&mut fields, "permissionType", Some(&input.permission_type));
    list(
        &mut fields,
        "authenticationProviders",
        Some(&input.authentication_providers),
    );
    member(
        &mut fields,
        "organizationRoleName",
        input.organization_role_name.as_deref(),
    );
    member(&mut fields, "stackSetName", input.stack_set_name.as_deref());
    list(
        &mut fields,
        "workspaceDataSources",
        input.workspace_data_sources.as_deref(),
    );
    member(
        &mut fields,
        "workspaceDescription",
        input.workspace_description.as_deref(),
    );
    member(&mut fields, "workspaceName", input.workspace_name.as_deref());
    list(
        &mut fields,
        "workspaceNotificationDestinations",
        input.workspace_notification_destinations.as_deref(),
    );
    list(
        &mut fields,
        "workspaceOrganizationalUnits",
        input.workspace_organizational_units.as_deref(),
    );
    member(
        &mut fields,
        "workspaceRoleArn",
        input.workspace_role_arn.as_deref(),
    );
    member(&mut fields, "configuration", input.configuration.as_deref());
    member(
        &mut fields,
        "grafanaVersion",
        input.grafana_version.as_deref(),
    );
    member(&mut fields, "ipAddressType", input.ip_address_type.as_deref());
    member(&mut fields, "kmsKeyId", input.kms_key_id.as_deref());
    // A `HashMap` iterates in its own instance's order, so the pairs are digested sorted.
    if let Some(tags) = input.tags.as_ref() {
        let sorted: ::std::collections::BTreeMap<&str, &str> = tags
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        fields.push(format!("tags{FIELD_SEPARATOR}{}", sorted.len()));
        for (key, value) in sorted {
            fields.push(format!("tags{FIELD_SEPARATOR}{key}{FIELD_SEPARATOR}{value}"));
        }
    }
    // Both structures hold ordered lists of ids and nothing else, so their own rendering is
    // a function of their value.
    if let Some(configuration) = input.vpc_configuration.as_ref() {
        list(
            &mut fields,
            "vpcConfiguration.securityGroupIds",
            Some(&configuration.security_group_ids),
        );
        list(
            &mut fields,
            "vpcConfiguration.subnetIds",
            Some(&configuration.subnet_ids),
        );
    }
    if let Some(control) = input.network_access_control.as_ref() {
        list(
            &mut fields,
            "networkAccessControl.prefixListIds",
            Some(&control.prefix_list_ids),
        );
        list(
            &mut fields,
            "networkAccessControl.vpceIds",
            Some(&control.vpce_ids),
        );
    }

    let borrowed: Vec<&str> = fields.iter().map(String::as_str).collect();
    ::service_common::stable_hex_id(&borrowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CreateWorkspaceInput, NetworkAccessConfiguration, VpcConfiguration};

    /// The create every row below varies ONE member of: the smallest request this operation
    /// admits, with the two members the model marks `@required` and nothing else.
    fn baseline() -> CreateWorkspaceInput {
        CreateWorkspaceInput {
            account_access_type: "CURRENT_ACCOUNT".to_string(),
            permission_type: "CUSTOMER_MANAGED".to_string(),
            authentication_providers: vec!["SAML".to_string()],
            ..CreateWorkspaceInput::default()
        }
    }

    /// RULE: two creates fingerprint alike exactly when they carry the same parameters —
    /// the `clientToken` apart, which names the request rather than being part of it — so a
    /// replay that changed ANY member is told apart from a byte-identical retry.
    ///
    /// The rows span what the rule generalises over: which member changed, and the kind of
    /// change (a value, an absent member given a value, a member's presence alone, a list's
    /// ORDER, a map entry's key and its value, a nested structure's ids) — plus the changes
    /// that are no change at all (another token, a map's own iteration order).
    #[test]
    fn two_creates_fingerprint_alike_exactly_when_they_carry_the_same_parameters() {
        /// One row: the case, the create to fingerprint, and whether it is the same request
        /// as the baseline.
        type Row = (&'static str, CreateWorkspaceInput, bool);

        let tagged = |pairs: &[(&str, &str)]| {
            let mut input = baseline();
            input.tags = Some(
                pairs
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            );
            input
        };

        let rows: Vec<Row> = vec![
            ("the baseline itself", baseline(), true),
            (
                "another client token for the same parameters",
                CreateWorkspaceInput {
                    client_token: Some("another-token".to_string()),
                    ..baseline()
                },
                true,
            ),
            (
                "a different account access type",
                CreateWorkspaceInput {
                    account_access_type: "ORGANIZATION".to_string(),
                    workspace_organizational_units: Some(vec!["ou-1".to_string()]),
                    ..baseline()
                },
                false,
            ),
            (
                "a different permission type",
                CreateWorkspaceInput {
                    permission_type: "SERVICE_MANAGED".to_string(),
                    ..baseline()
                },
                false,
            ),
            (
                "a workspace name the baseline does not carry",
                CreateWorkspaceInput {
                    workspace_name: Some("observability".to_string()),
                    ..baseline()
                },
                false,
            ),
            (
                "another authentication provider",
                CreateWorkspaceInput {
                    authentication_providers: vec!["AWS_SSO".to_string()],
                    ..baseline()
                },
                false,
            ),
            (
                "one more authentication provider",
                CreateWorkspaceInput {
                    authentication_providers: vec!["SAML".to_string(), "AWS_SSO".to_string()],
                    ..baseline()
                },
                false,
            ),
            (
                "an empty workspace description, which is a value",
                CreateWorkspaceInput {
                    workspace_description: Some(String::new()),
                    ..baseline()
                },
                false,
            ),
            (
                "a tag the baseline does not carry",
                tagged(&[("team", "observability")]),
                false,
            ),
            (
                "a vpc configuration the baseline does not carry",
                CreateWorkspaceInput {
                    vpc_configuration: Some(VpcConfiguration {
                        security_group_ids: vec!["sg-1".to_string()],
                        subnet_ids: vec!["subnet-1".to_string()],
                    }),
                    ..baseline()
                },
                false,
            ),
            (
                "a network access control the baseline does not carry",
                CreateWorkspaceInput {
                    network_access_control: Some(NetworkAccessConfiguration {
                        prefix_list_ids: vec!["pl-1".to_string()],
                        vpce_ids: Vec::new(),
                    }),
                    ..baseline()
                },
                false,
            ),
        ];

        let baseline_fingerprint = create_fingerprint(&baseline());
        for (case, input, same) in rows {
            let actual = create_fingerprint(&input);
            assert_eq!(
                actual == baseline_fingerprint,
                same,
                "case {case:?}: expected the same request as the baseline: {same}, got \
                 {actual:?} against {baseline_fingerprint:?}"
            );
        }

        // A list's own ORDER is part of its value, so two orders of one set differ.
        let one_way = create_fingerprint(&CreateWorkspaceInput {
            workspace_organizational_units: Some(vec!["ou-1".to_string(), "ou-2".to_string()]),
            ..baseline()
        });
        let other_way = create_fingerprint(&CreateWorkspaceInput {
            workspace_organizational_units: Some(vec!["ou-2".to_string(), "ou-1".to_string()]),
            ..baseline()
        });
        assert_ne!(
            one_way, other_way,
            "case \"a list in the other order\": a list's order is part of its value"
        );

        // A MAP's iteration order is not part of its value, so the same pairs built in
        // either order are one request.
        let forwards = create_fingerprint(&tagged(&[("team", "obs"), ("owner", "ops")]));
        let backwards = create_fingerprint(&tagged(&[("owner", "ops"), ("team", "obs")]));
        assert_eq!(
            forwards, backwards,
            "case \"the same tags in the other order\": a map's order is no part of its value"
        );

        // One pair changed on either side is a different request.
        for (case, pairs) in [
            ("another tag value", &[("team", "reporting")][..]),
            ("another tag key", &[("squad", "obs")][..]),
        ] {
            let changed = create_fingerprint(&tagged(pairs));
            let original = create_fingerprint(&tagged(&[("team", "obs")]));
            assert_ne!(
                changed, original,
                "case {case:?}: a changed tag is a different request"
            );
        }
    }
}
