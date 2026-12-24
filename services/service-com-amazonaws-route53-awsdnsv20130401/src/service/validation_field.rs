// SPDX-License-Identifier: CC0-1.0

//! The field a refusal of an IDENTIFIER is stated at.
//!
//! The framework's constraint walk states a clause at the path it walked to the offending
//! value, which for a top-level member is that member's name in lowerCamel
//! (`aws_smithy_schema_server::constraints::path::member`) — `id` for `DeleteHostedZone`'s
//! label, `collectionId` for `ListCidrLocations`'. Route 53 states a clause about a member
//! that ADDRESSES one of the resources its own request validator publishes an id field for —
//! a hosted zone, a reusable delegation set, a traffic policy, a traffic policy instance, a
//! query logging config or a CIDR collection — at that field instead: `resourceId`,
//! `queryLoggingConfigId` or `id` by the IDENTIFIER TYPE the member targets
//! (`smithy_query(query="shape",shape="ResourceId,TrafficPolicyId,\
//! TrafficPolicyInstanceId,QueryLoggingConfigId,UUID")`). For those members the token is
//! NOT the lowerCamel of the member, of the shape, or of anything else the message carries:
//! a client that maps the token back to an input field has to read the one the service
//! publishes, and one published field covers several member names — in any operation, and
//! whether the value arrived in a path label or in the query string.
//!
//! Every OTHER member is stated at its own name, the path the framework walked to it, which
//! already is the field the API spells. Two classes of member this API carries are such
//! members even though the model spells them in one of the identifier types above:
//!
//! * a member naming a CHANGE — the change batch a history read addresses
//!   (`GetHostedZoneChangeBatch$ChangeId`) and the change a status read resolves
//!   (`GetChange$Id`) — which is spelled in `ResourceId` like a hosted zone id but is no id
//!   of a resource this validator publishes a field for, so its clause names the member the
//!   value arrived in and nothing else tells a caller WHICH of two path labels was wrong;
//! * a listing's CONTINUATION POSITION, which says where the next page resumes rather than
//!   which resource the request acts on.
//!
//! Which identifier type each member targets is the MODEL's
//! ([`IDENTIFIER_MEMBERS`], read off
//! `smithy_query(query="operation",operation="<operation>")`); which field token a type is
//! stated at is the service's ([`IDENTIFIER_FIELDS`]). Keeping the two apart is what makes
//! the second a five-row list rather than one row per member.
//!
//! Only a TOP-LEVEL member of an operation's input is restated: the token is the field of
//! the request's own parameter, so a value reached BELOW one (a hosted zone id inside a
//! change batch's alias target) keeps the whole path the walk built, which is the only
//! thing that says where in the submitted document it sat.
//!
//! The framework hands [`smithy_server_runtime::Service::override_refusal`] no request, so
//! that seam cannot see which operation the refusal is about. The operation the request
//! resolved to is therefore put in scope around that request's whole run ([`serving`],
//! called from [`crate::service::envelope::ErrorEnvelope`]) and read back from there
//! ([`stated`]) — the same way the sibling rendering of this service's refusals carries the
//! one request fact it needs ([`crate::service::tag_resource_id`]).
//!
//! Nothing else about the refusal is this module's: which violations a request earns, their
//! order, how many there are, the value each clause echoes and the requirement each one
//! states are the framework's own.

use std::future::Future;

use aws_smithy_schema_server::Violation;

/// The identifier types of this model whose validation field token is not the member's own
/// name, each named as the model names the shape.
const RESOURCE_ID: &str = "ResourceId";
const TRAFFIC_POLICY_ID: &str = "TrafficPolicyId";
const TRAFFIC_POLICY_INSTANCE_ID: &str = "TrafficPolicyInstanceId";
const QUERY_LOGGING_CONFIG_ID: &str = "QueryLoggingConfigId";
const CIDR_COLLECTION_UUID: &str = "UUID";

/// The validation field token Route 53 states a clause about each identifier TYPE at, for a
/// member that addresses a resource of that type ([`IDENTIFIER_MEMBERS`]).
///
/// Reference data about the type, not something derivable from the model: `ResourceId` and
/// the two traffic-policy ids are all reported as one resource id, where the query-logging
/// config's id and the CIDR collection's UUID are reported under their own tokens. A type
/// with no row here — a health check's id, a health check source's id — keeps the path the
/// framework walked to it, which already is the field the API spells.
const IDENTIFIER_FIELDS: &[(&str, &str)] = &[
    (RESOURCE_ID, "resourceId"),
    (TRAFFIC_POLICY_ID, "resourceId"),
    (TRAFFIC_POLICY_INSTANCE_ID, "resourceId"),
    (QUERY_LOGGING_CONFIG_ID, "queryLoggingConfigId"),
    (CIDR_COLLECTION_UUID, "id"),
];

/// Every TOP-LEVEL input member of this service that ADDRESSES a resource of one of the
/// identifier types above, by the operation that declares it: `(operation, &[(member path,
/// identifier type)])`.
///
/// The member path is the member's name as a clause spells it (lowerCamel), and the type is
/// the shape that member targets, both read off the model
/// (`smithy_query(query="operation",operation="<operation>")`). The list is the model's
/// answer to "which members address a resource this validator publishes an id field for", so
/// an operation whose input declares none — every operation addressed by a health check's id,
/// a health check source's id, a CHANGE id (`GetChange$Id`,
/// `GetHostedZoneChangeBatch$ChangeId`), a name or a page marker of another type — is absent,
/// and so is a member that is a
/// listing's CONTINUATION POSITION (`ListTrafficPolicies$TrafficPolicyIdMarker`,
/// `ListTrafficPolicyInstances$HostedZoneIdMarker`,
/// `ListTrafficPolicyInstancesByPolicy$HostedZoneIdMarker`,
/// `ListHostedZoneChangeBatches$StartAfterChangeId`, `ListHostedZonesByName$HostedZoneId`),
/// for the reason the module header gives.
const IDENTIFIER_MEMBERS: &[(&str, &[(&str, &str)])] = &[
    ("ActivateKeySigningKey", &[("hostedZoneId", RESOURCE_ID)]),
    ("AssociateVPCWithHostedZone", &[("hostedZoneId", RESOURCE_ID)]),
    ("ChangeCidrCollection", &[("id", CIDR_COLLECTION_UUID)]),
    ("ChangeResourceRecordSets", &[("hostedZoneId", RESOURCE_ID)]),
    ("CreateHostedZone", &[("delegationSetId", RESOURCE_ID)]),
    ("CreateKeySigningKey", &[("hostedZoneId", RESOURCE_ID)]),
    ("CreateQueryLoggingConfig", &[("hostedZoneId", RESOURCE_ID)]),
    (
        "CreateResourceRecordSetProtections",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("CreateReusableDelegationSet", &[("hostedZoneId", RESOURCE_ID)]),
    (
        "CreateTrafficPolicyInstance",
        &[
            ("hostedZoneId", RESOURCE_ID),
            ("trafficPolicyId", TRAFFIC_POLICY_ID),
        ],
    ),
    ("CreateTrafficPolicyVersion", &[("id", TRAFFIC_POLICY_ID)]),
    (
        "CreateVPCAssociationAuthorization",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("DeactivateKeySigningKey", &[("hostedZoneId", RESOURCE_ID)]),
    ("DeleteCidrCollection", &[("id", CIDR_COLLECTION_UUID)]),
    ("DeleteHostedZone", &[("id", RESOURCE_ID)]),
    ("DeleteKeySigningKey", &[("hostedZoneId", RESOURCE_ID)]),
    ("DeleteQueryLoggingConfig", &[("id", QUERY_LOGGING_CONFIG_ID)]),
    (
        "DeleteResourceRecordSetProtections",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("DeleteReusableDelegationSet", &[("id", RESOURCE_ID)]),
    ("DeleteTrafficPolicy", &[("id", TRAFFIC_POLICY_ID)]),
    (
        "DeleteTrafficPolicyInstance",
        &[("id", TRAFFIC_POLICY_INSTANCE_ID)],
    ),
    (
        "DeleteVPCAssociationAuthorization",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("DisableHostedZoneDNSSEC", &[("hostedZoneId", RESOURCE_ID)]),
    ("DisassociateVPCFromHostedZone", &[("hostedZoneId", RESOURCE_ID)]),
    ("EnableHostedZoneDNSSEC", &[("hostedZoneId", RESOURCE_ID)]),
    ("GetDNSSEC", &[("hostedZoneId", RESOURCE_ID)]),
    ("GetHostedZone", &[("id", RESOURCE_ID)]),
    ("GetHostedZoneChangeBatch", &[("hostedZoneId", RESOURCE_ID)]),
    ("GetHostedZoneLimit", &[("hostedZoneId", RESOURCE_ID)]),
    ("GetQueryLoggingConfig", &[("id", QUERY_LOGGING_CONFIG_ID)]),
    ("GetReusableDelegationSet", &[("id", RESOURCE_ID)]),
    (
        "GetReusableDelegationSetLimit",
        &[("delegationSetId", RESOURCE_ID)],
    ),
    ("GetTrafficPolicy", &[("id", TRAFFIC_POLICY_ID)]),
    (
        "GetTrafficPolicyInstance",
        &[("id", TRAFFIC_POLICY_INSTANCE_ID)],
    ),
    ("ListCidrBlocks", &[("collectionId", CIDR_COLLECTION_UUID)]),
    ("ListCidrLocations", &[("collectionId", CIDR_COLLECTION_UUID)]),
    (
        "ListHostedZoneChangeBatches",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("ListHostedZones", &[("delegationSetId", RESOURCE_ID)]),
    ("ListQueryLoggingConfigs", &[("hostedZoneId", RESOURCE_ID)]),
    ("ListResourceRecordSetChanges", &[("hostedZoneId", RESOURCE_ID)]),
    (
        "ListResourceRecordSetProtections",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("ListResourceRecordSets", &[("hostedZoneId", RESOURCE_ID)]),
    (
        "ListTrafficPolicyInstancesByHostedZone",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    (
        "ListTrafficPolicyInstancesByPolicy",
        &[("trafficPolicyId", TRAFFIC_POLICY_ID)],
    ),
    ("ListTrafficPolicyVersions", &[("id", TRAFFIC_POLICY_ID)]),
    (
        "ListVPCAssociationAuthorizations",
        &[("hostedZoneId", RESOURCE_ID)],
    ),
    ("TestDNSAnswer", &[("hostedZoneId", RESOURCE_ID)]),
    ("UpdateHostedZoneComment", &[("id", RESOURCE_ID)]),
    ("UpdateHostedZoneFeatures", &[("hostedZoneId", RESOURCE_ID)]),
    ("UpdateHostedZoneTier", &[("hostedZoneId", RESOURCE_ID)]),
    ("UpdateTrafficPolicyComment", &[("id", TRAFFIC_POLICY_ID)]),
    (
        "UpdateTrafficPolicyInstance",
        &[
            ("id", TRAFFIC_POLICY_INSTANCE_ID),
            ("trafficPolicyId", TRAFFIC_POLICY_ID),
        ],
    ),
];

tokio::task_local! {
    /// The operation the request this task is serving resolved to, put in scope by
    /// [`serving`] around that request's whole run and read back by [`stated`].
    ///
    /// Absent means no operation is in scope — a refusal made outside an operation's run —
    /// and then every violation keeps the path the framework walked to it.
    static SERVED_OPERATION: String;
}

/// Serve `served` with `operation` — the operation the request resolved to, as the model's
/// routing table names it — in scope.
///
/// It adds nothing to the request walk: the future handed in is the modelled operation's own
/// run, awaited unchanged, so the response — including every refusal this module does not
/// restate — is the framework's.
pub async fn serving<T>(operation: Option<&str>, served: impl Future<Output = T>) -> T {
    match operation {
        Some(named) => SERVED_OPERATION.scope(named.to_string(), served).await,
        None => served.await,
    }
}

/// The identifier type `path` targets in `operation`, or `None` when that operation declares
/// no identifier at that member.
fn identifier_type(operation: &str, path: &str) -> Option<&'static str> {
    let members = IDENTIFIER_MEMBERS
        .iter()
        .find_map(|(named, members)| (*named == operation).then_some(*members))?;
    members
        .iter()
        .find_map(|(member, identifier)| (*member == path).then_some(*identifier))
}

/// The field a clause at `path` is stated at, or `None` when the framework's own path stands.
fn stated_field(path: &str) -> Option<&'static str> {
    let operation = SERVED_OPERATION.try_with(String::clone).ok()?;
    let identifier = identifier_type(&operation, path)?;
    IDENTIFIER_FIELDS
        .iter()
        .find_map(|(named, field)| (*named == identifier).then_some(*field))
}

/// `violations` as this service states them: one about an identifier restated at the
/// validation field of the type that identifier is, and every other violation — and every
/// violation of a request with no operation in scope — handed back as the framework walked
/// it.
pub fn stated(violations: &[Violation]) -> Vec<Violation> {
    violations
        .iter()
        .map(|violation| match stated_field(&violation.path) {
            Some(field) => Violation {
                path: field.to_string(),
                ..violation.clone()
            },
            None => violation.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! The mapping itself and its two tables' agreement, with the whole refusal covered end
    //! to end by the crate's integration suite.

    use super::*;
    use aws_smithy_schema_server::ViolationKind;

    /// One violation at `path`, over a `@length` maximum.
    fn violation(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(32),
            value: Some("z".repeat(33)),
            sensitive: false,
        }
    }

    /// Every identifier type the member table names has a field token, every operation is
    /// listed once, and every member path is a single top-level segment — the three ways the
    /// two tables could disagree with each other or with the walk's spelling.
    #[test]
    fn the_two_tables_agree() {
        for (operation, members) in IDENTIFIER_MEMBERS {
            assert_eq!(
                IDENTIFIER_MEMBERS
                    .iter()
                    .filter(|(named, _)| named == operation)
                    .count(),
                1,
                "case {operation:?}: an operation must be listed exactly once"
            );
            for (member, identifier) in *members {
                let case = format!("{operation}${member}");
                assert!(
                    IDENTIFIER_FIELDS
                        .iter()
                        .any(|(named, _)| named == identifier),
                    "case {case:?}: the identifier type {identifier:?} must have a field token"
                );
                assert!(
                    !member.contains('.'),
                    "case {case:?}: only a top-level member is restated, got the path \
                     {member:?}"
                );
                assert_eq!(
                    members
                        .iter()
                        .filter(|(named, _)| named == member)
                        .count(),
                    1,
                    "case {case:?}: a member must be listed exactly once"
                );
            }
        }
    }

    /// A member that ADDRESSES one of the resources this validator publishes an id field for
    /// is stated at that field: two such members of two operations are stated at one field,
    /// and two types reached through the SAME member name are stated at their own.
    ///
    /// The rows differ along what the rule generalises over: the type, the member name, the
    /// binding the value arrived in, and whether the token happens to equal the member's own
    /// name.
    #[tokio::test]
    async fn one_identifier_type_is_one_field() {
        // (case, operation, the member path the walk states, the field it is stated at)
        let rows: &[(&str, &str, &str, &str)] = &[
            ("a hosted zone id as a label", "GetDNSSEC", "hostedZoneId", "resourceId"),
            (
                "the zone a history read addresses, beside the change it names",
                "GetHostedZoneChangeBatch",
                "hostedZoneId",
                "resourceId",
            ),
            ("a hosted zone id as the id label", "DeleteHostedZone", "id", "resourceId"),
            (
                "a hosted zone id in the query string",
                "ListQueryLoggingConfigs",
                "hostedZoneId",
                "resourceId",
            ),
            (
                "a delegation set id",
                "ListHostedZones",
                "delegationSetId",
                "resourceId",
            ),
            (
                "a traffic policy id",
                "ListTrafficPolicyVersions",
                "id",
                "resourceId",
            ),
            (
                "a traffic policy id a listing filters by, beside a marker",
                "ListTrafficPolicyInstancesByPolicy",
                "trafficPolicyId",
                "resourceId",
            ),
            (
                "a traffic policy instance id",
                "DeleteTrafficPolicyInstance",
                "id",
                "resourceId",
            ),
            (
                "a query logging config id",
                "DeleteQueryLoggingConfig",
                "id",
                "queryLoggingConfigId",
            ),
            (
                "a cidr collection uuid as a label",
                "ListCidrLocations",
                "collectionId",
                "id",
            ),
            (
                "a cidr collection uuid already stated at its field",
                "DeleteCidrCollection",
                "id",
                "id",
            ),
        ];

        for (case, operation, path, expected) in rows {
            let restated = SERVED_OPERATION
                .scope((*operation).to_string(), async {
                    stated(&[violation(path)])
                })
                .await;
            assert_eq!(
                restated[0].path, *expected,
                "case {case:?}: expected the clause at {expected:?}, got {:?}",
                restated[0].path
            );
            assert_eq!(
                (restated[0].kind.clone(), restated[0].value.clone()),
                (violation(path).kind, violation(path).value),
                "case {case:?}: only the path may change"
            );
        }
    }

    /// A member that addresses no resource this validator publishes an id field for — a
    /// health check's own id, a CHANGE, a listing's continuation position — an operation that
    /// declares none, and a refusal with no operation in scope all keep the framework's own
    /// path.
    ///
    /// The rows differ along what the rule generalises over: the identifier type the member
    /// is spelled in (a change id and a marker are `ResourceId`, like a hosted zone id),
    /// whether its name ends in `Marker`, whether it is a path label or a query parameter,
    /// and the operation it belongs to.
    #[tokio::test]
    async fn everything_else_keeps_the_frameworks_path() {
        // (case, the operation in scope, the member path the walk states)
        let rows: &[(&str, Option<&str>, &str)] = &[
            ("a health check's own id", Some("DeleteHealthCheck"), "healthCheckId"),
            ("a page marker", Some("ListHostedZones"), "marker"),
            (
                "a traffic policy id marker",
                Some("ListTrafficPolicies"),
                "trafficPolicyIdMarker",
            ),
            (
                "a hosted zone id marker",
                Some("ListTrafficPolicyInstances"),
                "hostedZoneIdMarker",
            ),
            (
                "a hosted zone id marker beside an addressing member",
                Some("ListTrafficPolicyInstancesByPolicy"),
                "hostedZoneIdMarker",
            ),
            (
                "a change id a listing resumes after",
                Some("ListHostedZoneChangeBatches"),
                "startAfterChangeId",
            ),
            (
                "the change a history read addresses, beside the zone it is read from",
                Some("GetHostedZoneChangeBatch"),
                "changeId",
            ),
            ("the change a status read addresses", Some("GetChange"), "id"),
            (
                "a hosted zone id a listing resumes at",
                Some("ListHostedZonesByName"),
                "hostedZoneId",
            ),
            ("a record type", Some("ListResourceRecordSets"), "startRecordType"),
            (
                "an identifier reached below a member",
                Some("ChangeResourceRecordSets"),
                "changeBatch.changes.1.member.resourceRecordSet.aliasTarget.hostedZoneId",
            ),
            ("a tag operation's resource id", Some("ListTagsForResource"), "resourceId"),
            ("no operation in scope", None, "hostedZoneId"),
        ];

        for (case, operation, path) in rows {
            let restated = serving(*operation, async { stated(&[violation(path)]) }).await;
            assert_eq!(
                restated[0].path, *path,
                "case {case:?}: expected the framework's own path {path:?}, got {:?}",
                restated[0].path
            );
        }
    }
}
