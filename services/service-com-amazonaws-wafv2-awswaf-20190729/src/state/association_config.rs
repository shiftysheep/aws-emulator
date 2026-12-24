// SPDX-License-Identifier: CC0-1.0

//! The `AssociationConfig` a saved web ACL carries: WHICH kinds of protected resource it
//! may key a setting by, and how much of a request body each of them forwards.
//!
//! `AssociationConfig$RequestBody` "customizes the maximum size of the request body that
//! your protected … resources forward to WAF for inspection", keyed by
//! `AssociatedResourceType`, and `AssociationConfig$ChallengeJavascriptSdkInjection`
//! names the distributions that insert the challenge SDK, keyed the same way. Both
//! settings therefore name RESOURCE TYPES, while the web ACL itself lives in ONE
//! namespace: `Scope` `CLOUDFRONT` is "for a global resource type, such as a Amazon
//! CloudFront distribution" and `REGIONAL` for the regional ones. A web ACL can only ever
//! be put in front of the resource types its own namespace covers, so a setting keyed for
//! a type outside that namespace configures a limit that can never apply — which is why a
//! save naming one is refused rather than stored ([`association_config_refusal`]), and why
//! the limit the data plane applies is read under the type of the resource the request
//! arrived at ([`associated_resource_type`]).

use super::*;
use crate::ops::types::AssociationConfig;

/// The `AssociatedResourceType` of an Amazon CloudFront distribution
/// (`smithy_query(query="shape",shape="AssociatedResourceType")` declares `CLOUDFRONT`),
/// which is the ONE resource type the global namespace covers.
pub const RESOURCE_TYPE_CLOUDFRONT: &str = "CLOUDFRONT";

/// The `AssociatedResourceType` of an Application Load Balancer, whose forwarded body has
/// a default of its own ([`default_body_inspection_limit`]) and is the one type
/// `SizeInspectionLimit` `KB_8` may be written for.
pub const RESOURCE_TYPE_APPLICATION_LOAD_BALANCER: &str = "APPLICATION_LOAD_BALANCER";

/// Every `AssociatedResourceType` the model declares, read from the generated vocabulary
/// this crate carries (`crate::ops::types::ASSOCIATED_RESOURCE_TYPE_VALUES`) rather than
/// copied here, so the coverage rule below and the request boundary cannot differ on what
/// the enum holds.
///
/// The vocabulary a key of either `AssociationConfig` map is read against; every value
/// but [`RESOURCE_TYPE_CLOUDFRONT`] names a REGIONAL resource type.
pub const ASSOCIATED_RESOURCE_TYPES: &[&str] =
    crate::ops::types::ASSOCIATED_RESOURCE_TYPE_VALUES;

/// Whether a web ACL of `scope` can be put in front of a resource of
/// `resource_type` at all.
///
/// The global namespace covers the ONE global resource type — `Scope` `CLOUDFRONT` is
/// "for a global resource type, such as a Amazon CloudFront distribution" — and the
/// regional namespace covers every other `AssociatedResourceType`. A type the vocabulary
/// does not declare at all is covered by neither: the request boundary refuses such a key
/// before a save reaches this reading, so it is stated here only to keep the two
/// namespaces' coverage exhaustive.
pub fn scope_covers_resource_type(scope: &str, resource_type: &str) -> bool {
    if !ASSOCIATED_RESOURCE_TYPES.contains(&resource_type) {
        return false;
    }
    match scope {
        SCOPE_CLOUDFRONT => resource_type == RESOURCE_TYPE_CLOUDFRONT,
        SCOPE_REGIONAL => resource_type != RESOURCE_TYPE_CLOUDFRONT,
        _ => false,
    }
}

/// The `ErrorReason` WAF carries for an `AssociationConfig` entry keyed for a resource
/// type the saved web ACL's own namespace does not cover.
///
/// One sentence for the whole class — either map, any key — because the refusal carries
/// `Field` [`FIELD_SCOPE_VALUE`] and `Parameter` the scope the request named, so what a
/// caller corrects is already in the response.
pub const RESOURCE_TYPE_OUTSIDE_SCOPE_REASON: &str =
    "The resource type isn't valid for the scope of the web ACL.";

/// The refusal a save earns from the `AssociationConfig` it carries, or `None` when every
/// entry of it names a resource type `scope` covers.
///
/// Run by every operation that SAVES a web ACL, before anything is written, so a refused
/// save stores nothing: the setting keys the body-inspection limit (and the challenge SDK
/// injection) BY RESOURCE TYPE, and a web ACL is only ever put in front of the types its
/// own namespace covers ([`scope_covers_resource_type`]) — so an entry outside it names a
/// limit that could never apply, and a client reading the web ACL back would be told of a
/// limit the edge never honours.
///
/// The SDK injection map is keyed the same way: "you can configure this setting only for
/// CloudFront distributions, using the `CLOUDFRONT` map key … the setting is not available
/// for regional resources" (`AssociationConfig$ChallengeJavascriptSdkInjection`), which is
/// the same coverage read from the other side — the global namespace is the one that covers
/// that key.
///
/// The refusal is the modelled `WAFInvalidParameterException` naming `Field`
/// [`FIELD_SCOPE_VALUE`] and, as its `Parameter`, the `Scope` the request wrote: the
/// setting and the scope together are what is wrong, and the scope is the half the
/// response reports.
///
/// Both maps are judged, so one request earns one refusal whichever of them carries the
/// entry outside the scope.
pub fn association_config_refusal(
    scope: &str,
    association_config: Option<&AssociationConfig>,
) -> Option<WAFInvalidParameterException> {
    let config = association_config?;
    let outside_the_scope = config
        .request_body
        .iter()
        .flatten()
        .map(|(resource_type, _limit)| resource_type)
        .chain(
            config
                .challenge_javascript_sdk_injection
                .iter()
                .flatten()
                .map(|(resource_type, _injection)| resource_type),
        )
        .any(|resource_type| !scope_covers_resource_type(scope, resource_type));
    outside_the_scope.then(|| {
        invalid_parameter_exception(
            FIELD_SCOPE_VALUE,
            scope,
            RESOURCE_TYPE_OUTSIDE_SCOPE_REASON,
        )
    })
}

/// The `AssociatedResourceType` of the resource one decided request arrived at.
///
/// `protected_resource` is the ARN an association put the web ACL in front of, and `None`
/// for a resource that names its own web ACL — which is a CloudFront distribution, since
/// "for Amazon CloudFront, don't use this call. Instead, use your CloudFront distribution
/// configuration" (`AssociateWebACL`).
///
/// WHICH kind of resource an ARN names is decided in ONE place
/// ([`PROTECTED_RESOURCE_FORMS`], read through [`protected_resource_type`]), which matches
/// the resource SEGMENTS rather than the service namespace alone — so the Elastic Load
/// Balancing for Envoy proxy form is told from an Application Load Balancer's, as the two
/// `AssociatedResourceType` values for them require. A kind that catalogue holds no
/// `AssociatedResourceType` for (an AppSync GraphQL API, an Amplify application) names none
/// of this vocabulary: the setting cannot be keyed for it at all
/// ([`forwarded_body_inspection_limit`] answers what such a resource forwards).
pub fn associated_resource_type(protected_resource: Option<&str>) -> Option<&'static str> {
    let Some(arn) = protected_resource else {
        return Some(RESOURCE_TYPE_CLOUDFRONT);
    };
    let kind = protected_resource_type(arn)?;
    ASSOCIATED_RESOURCE_TYPES
        .contains(&kind)
        .then_some(kind)
}

/// The `ResourceType` of an AppSync GraphQL API, the one catalogued kind whose forwarded
/// body has a FIXED limit of its own: "for AppSync, the limit is fixed at 8 KB (8,192
/// bytes)" (`AssociationConfig`'s own doc), which is why no `AssociatedResourceType` names
/// it — there is nothing to customise.
const APPSYNC_RESOURCE_TYPE: &str = "APPSYNC";

/// The limit that doc fixes for it, stated on its own rather than borrowed from another
/// type's default, because it is a FIXED figure and not a default anything may raise.
const APPSYNC_FIXED_BODY_INSPECTION_LIMIT: usize = 8 * 1024;

/// How much of a request body the resource `protected_resource` names forwards to the web
/// ACL `web_acl` for inspection.
///
/// The ONE reading of that question, for every protected resource kind: a kind the setting
/// can be keyed for takes the entry keyed for it, or that type's own default
/// ([`body_inspection_limit`]); an AppSync GraphQL API forwards the fixed 8 KB its doc
/// states, whatever the web ACL configures; and a resource this catalogue cannot name takes
/// the default every type but an Application Load Balancer has.
pub fn forwarded_body_inspection_limit(
    web_acl: &WebACL,
    protected_resource: Option<&str>,
) -> usize {
    if let Some(resource_type) = associated_resource_type(protected_resource) {
        return body_inspection_limit(web_acl, resource_type);
    }
    if protected_resource.and_then(protected_resource_type) == Some(APPSYNC_RESOURCE_TYPE) {
        return APPSYNC_FIXED_BODY_INSPECTION_LIMIT;
    }
    default_body_inspection_limit(RESOURCE_TYPE_CLOUDFRONT)
}

/// How much of a request body a resource of `resource_type` forwards to WAF when the web
/// ACL raises the limit for no resource type.
///
/// `AssociationConfig`'s own doc states both figures: "the default setting is 8 KB (8,192
/// bytes) for Application Load Balancer and 16 KB (16,384 bytes) for the other resource
/// types". Documented limits, so they keep their documented values.
pub fn default_body_inspection_limit(resource_type: &str) -> usize {
    match resource_type {
        RESOURCE_TYPE_APPLICATION_LOAD_BALANCER => 8 * 1024,
        _ => 16 * 1024,
    }
}

/// The byte count a `SizeInspectionLimit` names
/// (`smithy_query(query="shape",shape="SizeInspectionLimit")` → `KB_8`, `KB_16`, `KB_32`,
/// `KB_48`, `KB_64`), or `None` for a value the enum does not declare.
pub fn size_inspection_limit(value: &str) -> Option<usize> {
    match value {
        "KB_8" => Some(8 * 1024),
        "KB_16" => Some(16 * 1024),
        "KB_32" => Some(32 * 1024),
        "KB_48" => Some(48 * 1024),
        "KB_64" => Some(64 * 1024),
        _ => None,
    }
}

/// How much of a request body `web_acl` inspects at a resource of `resource_type`.
///
/// [`default_body_inspection_limit`] unless the web ACL's `AssociationConfig` raises it
/// for that resource type — "you can increase the limit for each resource type in the web
/// ACL `AssociationConfig`" (`Body$OversizeHandling`) — in which case the
/// `SizeInspectionLimit` the entry names is the limit. An entry keyed for ANOTHER resource
/// type raises nothing here: the limit is per type, which is the whole point of the map.
pub fn body_inspection_limit(web_acl: &WebACL, resource_type: &str) -> usize {
    web_acl
        .association_config
        .as_ref()
        .and_then(|config| config.request_body.as_ref())
        .and_then(|per_type| per_type.get(resource_type))
        .and_then(|config| size_inspection_limit(&config.default_size_inspection_limit))
        .unwrap_or_else(|| default_body_inspection_limit(resource_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::RequestBodyAssociatedResourceTypeConfig;
    use std::collections::HashMap;

    /// One row of the SDK-injection table: the case, the scope, the type the injection is
    /// keyed for (`None` for a configuration naming none) and whether the save is refused.
    type InjectionRow = (&'static str, &'static str, Option<&'static str>, bool);

    /// One row of the body-limit table: the case, the type the entry is keyed for, the limit
    /// it names, the type the request arrived at and the bytes inspected for it.
    type LimitRow = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        usize,
    );

    /// One row of the resource-kind table: the case, the association's ARN, the
    /// `AssociatedResourceType` it names and the bytes such a resource forwards.
    type ResourceRow = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        usize,
    );

    /// One `AssociationConfig` keying the body limit for `resource_type`.
    fn keyed_body_limit(resource_type: &str, limit: &str) -> AssociationConfig {
        AssociationConfig {
            request_body: Some(HashMap::from([(
                resource_type.to_string(),
                RequestBodyAssociatedResourceTypeConfig {
                    default_size_inspection_limit: limit.to_string(),
                },
            )])),
            challenge_javascript_sdk_injection: None,
        }
    }

    /// RULE: a web ACL may only key an `AssociationConfig` entry by a resource type its own
    /// `Scope` covers — the global namespace covers the CloudFront resource type and the
    /// regional namespace covers every other one — and a save naming any other is refused
    /// with `Field` SCOPE_VALUE and `Parameter` the scope the request named.
    ///
    /// The rows span the whole vocabulary the model declares, in both namespaces, so every
    /// resource type is judged in the scope that covers it and in the one that does not.
    #[test]
    fn an_association_config_entry_is_admitted_only_in_the_scope_that_covers_its_type() {
        for scope in [SCOPE_CLOUDFRONT, SCOPE_REGIONAL] {
            for resource_type in ASSOCIATED_RESOURCE_TYPES {
                let covered = scope_covers_resource_type(scope, resource_type);
                let expected = (scope == SCOPE_CLOUDFRONT)
                    == (*resource_type == RESOURCE_TYPE_CLOUDFRONT);
                assert_eq!(
                    covered, expected,
                    "case {scope:?}/{resource_type:?}: expected coverage {expected}, got \
                     {covered}"
                );
                let refusal = association_config_refusal(
                    scope,
                    Some(&keyed_body_limit(resource_type, "KB_64")),
                );
                assert_eq!(
                    refusal.is_none(),
                    expected,
                    "case {scope:?}/{resource_type:?}: expected a refusal {}, got {refusal:?}",
                    !expected
                );
                if let Some(refusal) = refusal {
                    assert_eq!(
                        (refusal.field.as_deref(), refusal.parameter.as_deref()),
                        (Some(FIELD_SCOPE_VALUE), Some(scope)),
                        "case {scope:?}/{resource_type:?}: expected the scope reported under \
                         SCOPE_VALUE, got {refusal:?}"
                    );
                    let message = refusal.message.unwrap_or_default();
                    let tail = format!(", field: {FIELD_SCOPE_VALUE}, parameter: {scope}");
                    assert!(
                        message.starts_with("Error reason: ") && message.ends_with(&tail),
                        "case {scope:?}/{resource_type:?}: expected a message ending {tail:?}, \
                         got {message:?}"
                    );
                }
            }
        }
    }

    /// RULE: the challenge-SDK injection setting is keyed by resource type too, so the same
    /// coverage decides it — "you can configure this setting only for CloudFront
    /// distributions, using the `CLOUDFRONT` map key" — and a configuration carrying no
    /// entry at all is refused in neither namespace.
    #[test]
    fn the_sdk_injection_setting_is_keyed_by_the_same_coverage() {
        let rows: &[InjectionRow] = &[
            ("the global namespace naming the global type", SCOPE_CLOUDFRONT, Some(RESOURCE_TYPE_CLOUDFRONT), false),
            ("the global namespace naming a regional type", SCOPE_CLOUDFRONT, Some("API_GATEWAY"), true),
            ("the regional namespace naming the global type", SCOPE_REGIONAL, Some(RESOURCE_TYPE_CLOUDFRONT), true),
            ("the global namespace naming nothing", SCOPE_CLOUDFRONT, None, false),
            ("the regional namespace naming nothing", SCOPE_REGIONAL, None, false),
        ];
        for (case, scope, injected, refused) in rows {
            let config = AssociationConfig {
                request_body: None,
                challenge_javascript_sdk_injection: injected.map(|resource_type| {
                    HashMap::from([(
                        resource_type.to_string(),
                        crate::ops::types::ChallengeJavascriptSdkInjectionConfig {},
                    )])
                }),
            };
            let refusal = association_config_refusal(scope, Some(&config));
            assert_eq!(
                refusal.is_some(),
                *refused,
                "case {case:?}: expected a refusal {refused}, got {refusal:?}"
            );
        }
    }

    /// RULE: the body-inspection limit is read UNDER THE RESOURCE TYPE the request arrived
    /// at — an entry keyed for another type raises nothing — and a type the web ACL raises
    /// no limit for forwards its documented default: 8 KB for an Application Load Balancer
    /// and 16 KB for every other resource type.
    #[test]
    fn the_body_limit_is_the_entry_for_the_type_the_request_arrived_at() {
        // The rows differ along the pair that decides the limit: the type the entry is
        // keyed for and the type the request arrived at.
        let rows: &[LimitRow] = &[
            ("the entry's own type", RESOURCE_TYPE_CLOUDFRONT, "KB_64", RESOURCE_TYPE_CLOUDFRONT, 64 * 1024),
            ("another type", "API_GATEWAY", "KB_64", RESOURCE_TYPE_CLOUDFRONT, 16 * 1024),
            ("another type at a load balancer", "API_GATEWAY", "KB_64", RESOURCE_TYPE_APPLICATION_LOAD_BALANCER, 8 * 1024),
            ("a load balancer's own entry", RESOURCE_TYPE_APPLICATION_LOAD_BALANCER, "KB_8", RESOURCE_TYPE_APPLICATION_LOAD_BALANCER, 8 * 1024),
            ("a value outside the enum", RESOURCE_TYPE_CLOUDFRONT, "KB_1024", RESOURCE_TYPE_CLOUDFRONT, 16 * 1024),
        ];
        for (case, keyed_for, limit, arrived_at, expected) in rows {
            let web_acl = WebACL {
                association_config: Some(keyed_body_limit(keyed_for, limit)),
                ..WebACL::default()
            };
            let read = body_inspection_limit(&web_acl, arrived_at);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected} bytes inspected at {arrived_at:?}, got \
                 {read}"
            );
        }
    }

    /// RULE: which resource type a decided request arrived at is read off the association
    /// that put the web ACL in front of the resource, through the one catalogue of protected
    /// resource forms this crate has — so the two Elastic Load Balancing forms are told
    /// apart — and a resource that names its own web ACL is a CloudFront distribution. A
    /// kind no `AssociatedResourceType` names forwards its own documented limit instead.
    #[test]
    fn the_resource_type_of_a_request_is_read_off_the_association() {
        let rows: &[ResourceRow] = &[
            (
                "a distribution naming its own web ACL",
                None,
                Some(RESOURCE_TYPE_CLOUDFRONT),
                16 * 1024,
            ),
            (
                "an application load balancer",
                Some("arn:aws:elasticloadbalancing:us-east-1:111122223333:loadbalancer/app/one/abc"),
                Some(RESOURCE_TYPE_APPLICATION_LOAD_BALANCER),
                8 * 1024,
            ),
            (
                "an Elastic Load Balancing for Envoy proxy, whose form is not the balancer's",
                Some("arn:aws:elasticloadbalancing:us-east-1:111122223333:proxy/one:abc"),
                Some("ELB_PROXY"),
                16 * 1024,
            ),
            (
                "an api gateway stage",
                Some("arn:aws:apigateway:us-east-1::/restapis/abcdefghij/stages/prod"),
                Some("API_GATEWAY"),
                16 * 1024,
            ),
            (
                "an agentcore gateway",
                Some("arn:aws:bedrock-agentcore:us-east-1:111122223333:gateway/one"),
                Some("AGENTCORE_GATEWAY"),
                16 * 1024,
            ),
            (
                "an AppSync GraphQL API, whose limit is fixed",
                Some("arn:aws:appsync:us-east-1:111122223333:apis/abcdefg"),
                None,
                8 * 1024,
            ),
            (
                "a value that names no protected resource at all",
                Some("not-an-arn"),
                None,
                16 * 1024,
            ),
        ];
        for (case, protected_resource, expected, forwarded) in rows {
            let read = associated_resource_type(*protected_resource);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected the type {expected:?}, got {read:?}"
            );
            // The limit such a resource forwards when the web ACL raises none for it: its
            // own type's default, the fixed limit for a kind that has one, and the general
            // default for a resource this catalogue cannot name.
            let limit =
                forwarded_body_inspection_limit(&WebACL::default(), *protected_resource);
            assert_eq!(
                limit, *forwarded,
                "case {case:?}: expected {forwarded} bytes forwarded, got {limit}"
            );
        }
    }
}
