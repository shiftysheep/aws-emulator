// SPDX-License-Identifier: CC0-1.0

//! The members of a submitted configuration the SERVICE supplies, materialised once when the
//! configuration is STORED.
//!
//! A member a request leaves out is not unset on the resource: it takes the value CloudFront
//! applies to it, and every later read, list and read-modify-write round trip answers from the
//! resolved record. The resolvers are grouped here, moved out of [`super`] (whose remaining
//! half judges a submitted configuration rather than completing it), so the one place a member
//! is supplied is the one place to read when a default is in question.

use super::*;

/// Resolve every member of a submitted `DistributionConfig` that the SERVICE supplies.
///
/// A `DistributionConfig` member a request leaves out is not unset on the distribution: it
/// takes the value the service applies, and the distribution then runs under — and reports
/// — the fully resolved configuration. So the resolution happens once, when the
/// configuration is STORED (by `CreateDistribution` and by
/// [`ComAmazonawsCloudfrontCloudfront20200531State::apply_config`]), and every later read,
/// list and read-modify-write round trip answers from the resolved record rather than from
/// the request that created it.
///
/// Three kinds of member are resolved, and nothing else:
///
/// * a LIST WRAPPER (`Aliases`, `CustomHeaders`, `OriginGroups`, `CacheBehaviors`,
///   `CustomErrorResponses`, `TrustedSigners`, `TrustedKeyGroups`,
///   `LambdaFunctionAssociations`, `FunctionAssociations`) — an absent wrapper means the
///   list is empty, which is the wrapper stating `Quantity` 0;
/// * a member with a DOCUMENTED default (the origin timeouts and attempts, the TTLs,
///   `PriceClass`, `HttpVersion`, `Logging`'s four `@default` members, the geo restriction
///   type, the allowed methods, the origin SSL protocols) — the documented value;
/// * a member whose absence has exactly one meaning (`DefaultRootObject`, `OriginPath`,
///   `OriginAccessControlId`, `WebACLId`, `FieldLevelEncryptionId` and
///   `ContinuousDeploymentPolicyId` name nothing — the empty string; `OriginShield`,
///   `GrpcConfig`, `SmoothStreaming`, `Compress` and `Staging` are off; `ViewerCertificate`
///   is CloudFront's own certificate; an origin group's `SelectionCriteria` is plain
///   failover selection — [`resolve_origin_groups`]).
///
/// A member that is a CHOICE the configuration has not made (a cache policy id, a
/// real-time log configuration, an anycast ip list, a tenant or connection-mode setting)
/// is left absent: the service applies nothing to it.
///
/// Which KIND of distribution the configuration describes decides which of them are its
/// members at all: a member documented as supported only on a standard distribution
/// (`Aliases`, `PriceClass`, `IsIPV6Enabled`, `ContinuousDeploymentPolicyId`, `Staging`, and
/// a cache behaviour's `TrustedSigners`, `SmoothStreaming` and legacy TTLs) is no member of a
/// multi-tenant one, so a multi-tenant configuration has none of them supplied — a member
/// the service refuses on the way in ([`multi_tenant_direct_only_member`]) is not one it
/// supplies a default for, which is what makes the configuration a read reports one a later
/// update admits back unchanged.
pub fn resolve_distribution_config(mut config: DistributionConfig) -> DistributionConfig {
    // `TenantConfig$ParameterDefinitions` is "the parameters that you specify for a
    // distribution tenant", and a list carrying no entry specifies none: it is retained as
    // ABSENT rather than as an empty element, the same way a listing that selects nothing
    // reports no `Items`. The `TenantConfig` element itself is the one the request stated,
    // so the configuration a read reports is the one the request described
    // ([`retained_tenant_config`]).
    config.tenant_config = config.tenant_config.map(retained_tenant_config);
    // Which KIND of distribution the configuration describes decides which members the
    // service supplies at all: a member documented as supported only on a standard
    // distribution is no member of a multi-tenant one, which states none of them
    // ([`multi_tenant_direct_only_member`] refuses one that does), so none of them is
    // materialised for it either.
    let multi_tenant = is_multi_tenant(&config);
    if !multi_tenant {
        config.aliases = Some(config.aliases.unwrap_or_default());
    }
    config.default_root_object = Some(config.default_root_object.unwrap_or_default());

    let origins = std::mem::take(&mut config.origins.items);
    config.origins.items = origins.into_iter().map(resolve_origin).collect();
    config.origin_groups = Some(resolve_origin_groups(
        config.origin_groups.unwrap_or_default(),
    ));

    config.default_cache_behavior = resolve_default_cache_behavior(
        std::mem::take(&mut config.default_cache_behavior),
        multi_tenant,
    );
    let mut behaviors = config.cache_behaviors.take().unwrap_or_default();
    if let Some(items) = behaviors.items.take() {
        behaviors.items = Some(
            items
                .into_iter()
                .map(|behavior| resolve_cache_behavior(behavior, multi_tenant))
                .collect(),
        );
    }
    config.cache_behaviors = Some(behaviors);

    let mut responses = config.custom_error_responses.take().unwrap_or_default();
    if let Some(items) = responses.items.take() {
        responses.items = Some(
            items
                .into_iter()
                .map(resolve_custom_error_response)
                .collect(),
        );
    }
    config.custom_error_responses = Some(responses);

    config.logging = Some(resolve_logging(config.logging.take()));
    if !multi_tenant {
        config.price_class = Some(
            config
                .price_class
                .unwrap_or_else(|| DEFAULT_PRICE_CLASS.to_string()),
        );
    }
    config.viewer_certificate = Some(resolve_viewer_certificate(
        config.viewer_certificate.take(),
        !multi_tenant,
    ));
    config.restrictions = Some(config.restrictions.unwrap_or_else(|| Restrictions {
        geo_restriction: GeoRestriction {
            restriction_type: GEO_RESTRICTION_NONE.to_string(),
            quantity: 0,
            items: None,
        },
    }));
    config.web_acl_id = Some(config.web_acl_id.unwrap_or_default());
    config.http_version = Some(
        config
            .http_version
            .unwrap_or_else(|| DEFAULT_HTTP_VERSION.to_string()),
    );
    if !multi_tenant {
        config.is_ipv6_enabled = Some(config.is_ipv6_enabled.unwrap_or(DEFAULT_IS_IPV6_ENABLED));
        config.continuous_deployment_policy_id =
            Some(config.continuous_deployment_policy_id.unwrap_or_default());
        config.staging = Some(config.staging.unwrap_or(DEFAULT_STAGING));
    }
    config
}

/// Resolve the members the service supplies on ONE origin.
pub(crate) fn resolve_origin(mut origin: Origin) -> Origin {
    origin.origin_path = Some(origin.origin_path.unwrap_or_default());
    origin.custom_headers = Some(origin.custom_headers.unwrap_or_default());
    origin.connection_attempts = Some(
        origin
            .connection_attempts
            .unwrap_or(DEFAULT_CONNECTION_ATTEMPTS),
    );
    origin.connection_timeout = Some(
        origin
            .connection_timeout
            .unwrap_or(DEFAULT_CONNECTION_TIMEOUT),
    );
    // "CloudFront Origin Shield" is off unless the configuration turns it on, and an
    // origin shield that is off names no region.
    origin.origin_shield = Some(origin.origin_shield.unwrap_or_default());
    origin.origin_access_control_id = Some(origin.origin_access_control_id.unwrap_or_default());
    origin.custom_origin_config = origin
        .custom_origin_config
        .map(resolve_custom_origin_config);
    origin.s3_origin_config = origin.s3_origin_config.map(resolve_s3_origin_config);
    origin
}

/// Resolve the members the service supplies on an S3 origin's configuration.
///
/// `S3OriginConfig$OriginReadTimeout` is "how long, in seconds, CloudFront waits for a
/// response from the origin ... the default (if you don't specify otherwise) is 30
/// seconds", the same response timeout a custom origin carries
/// ([`DEFAULT_ORIGIN_READ_TIMEOUT`]) — so an S3 origin that names none runs under that
/// value and reports it, exactly as [`resolve_custom_origin_config`] does for the member of
/// the same name. `OriginAccessIdentity` is required, so nothing is supplied for it.
pub(crate) fn resolve_s3_origin_config(mut s3: S3OriginConfig) -> S3OriginConfig {
    s3.origin_read_timeout = Some(s3.origin_read_timeout.unwrap_or(DEFAULT_ORIGIN_READ_TIMEOUT));
    s3
}

/// Resolve every member of a submitted `CachePolicyConfig` that the SERVICE supplies.
///
/// The same rule [`resolve_distribution_config`] states, over a cache policy: a member a
/// request leaves out is not unset on the policy — it takes the value CloudFront applies,
/// and the policy then runs under, and reports, the resolved configuration. So the
/// resolution happens once, when the configuration is STORED (by `CreateCachePolicy` and by
/// [`ComAmazonawsCloudfrontCloudfront20200531State::apply_cache_policy_config`]), and the
/// create, every later read and every read-modify-write round trip answer from the resolved
/// record.
///
/// Three members are resolved, each one the documentation states a value for:
///
/// * `DefaultTTL` — "The default value for this field is 86400 seconds (one day). If the
///   value of `MinTTL` is more than 86400 seconds, then the default value for this field is
///   the same as the value of `MinTTL`" ([`DEFAULT_DEFAULT_TTL`] is that one day);
/// * `MaxTTL` — "The default value for this field is 31536000 seconds (one year). If the
///   value of `MinTTL` or `DefaultTTL` is more than 31536000 seconds, then the default value
///   for this field is the same as the value of `DefaultTTL`" ([`DEFAULT_MAX_TTL`] is that
///   one year), compared against the `DefaultTTL` resolved above, which is never below
///   `MinTTL`;
/// * `ParametersInCacheKeyAndForwardedToOrigin$EnableAcceptEncodingBrotli` — the flag's off
///   position, which is what a cache key block naming only the gzip flag describes: "If both
///   of these fields are `false`, then CloudFront treats the `Accept-Encoding` header the
///   same as any other HTTP header in the viewer request."
///
/// Nothing else is: `Comment` is free text the policy was created with, and the cache key
/// block as a whole is a CHOICE the configuration either made or did not, so a policy that
/// states no cache key parameters is stored with none rather than with a cache key invented
/// here.
///
/// The TTL ORDERING a configuration is admitted under is checked over the members the
/// request SUPPLIES, before this resolution and for the reason
/// [`cache_policy_config_invalid`] states.
pub fn resolve_cache_policy_config(mut config: CachePolicyConfig) -> CachePolicyConfig {
    let default_ttl = config
        .default_ttl
        .unwrap_or_else(|| config.min_ttl.max(DEFAULT_DEFAULT_TTL));
    config.default_ttl = Some(default_ttl);
    config.max_ttl = Some(
        config
            .max_ttl
            .unwrap_or_else(|| default_ttl.max(DEFAULT_MAX_TTL)),
    );
    if let Some(parameters) = config
        .parameters_in_cache_key_and_forwarded_to_origin
        .as_mut()
    {
        parameters.enable_accept_encoding_brotli = Some(
            parameters
                .enable_accept_encoding_brotli
                .unwrap_or(DEFAULT_ENABLE_ACCEPT_ENCODING_BROTLI),
        );
    }
    config
}

/// `ParametersInCacheKeyAndForwardedToOrigin$EnableAcceptEncodingBrotli` for a cache key
/// block that names only the gzip flag: the flag's off position — "If both of these fields
/// are `false`, then CloudFront treats the `Accept-Encoding` header the same as any other
/// HTTP header in the viewer request. By default, it's not included in the cache key and
/// it's not included in origin requests."
pub const DEFAULT_ENABLE_ACCEPT_ENCODING_BROTLI: bool = false;

/// Resolve every member of a submitted `PublicKeyConfig` that the SERVICE supplies.
///
/// `Comment` is "A comment to describe the public key" — free text the key carries, which
/// for one uploaded without a comment is the empty text rather than no member at all, so a
/// round trip through `UpdatePublicKey` (whose "only value you can change is the comment")
/// does not turn the member's presence into its absence. `CallerReference`, `Name` and
/// `EncodedKey` are required, so nothing is supplied for them.
pub fn resolve_public_key_config(mut config: PublicKeyConfig) -> PublicKeyConfig {
    config.comment = Some(config.comment.unwrap_or_default());
    config
}

/// Resolve the members the service supplies on a custom origin's configuration.
pub(crate) fn resolve_custom_origin_config(mut custom: CustomOriginConfig) -> CustomOriginConfig {
    custom.origin_ssl_protocols = Some(custom.origin_ssl_protocols.unwrap_or_else(|| {
        OriginSslProtocols {
            quantity: i32::try_from(DEFAULT_ORIGIN_SSL_PROTOCOLS.len()).unwrap_or(i32::MAX),
            items: DEFAULT_ORIGIN_SSL_PROTOCOLS
                .iter()
                .map(|protocol| (*protocol).to_string())
                .collect(),
        }
    }));
    custom.origin_read_timeout = Some(
        custom
            .origin_read_timeout
            .unwrap_or(DEFAULT_ORIGIN_READ_TIMEOUT),
    );
    custom.origin_keepalive_timeout = Some(
        custom
            .origin_keepalive_timeout
            .unwrap_or(DEFAULT_ORIGIN_KEEPALIVE_TIMEOUT),
    );
    custom
}
