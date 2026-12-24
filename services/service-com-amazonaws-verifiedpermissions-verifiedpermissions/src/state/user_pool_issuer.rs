// SPDX-License-Identifier: CC0-1.0

//! The `issuer` this service REPORTS for an identity source that points at an Amazon Cognito
//! user pool — in both members that carry it.
//!
//! `CognitoUserPoolConfigurationDetail$issuer` is "the OpenID Connect (OIDC) `issuer` ID of
//! the Amazon Cognito user pool", and the deprecated `IdentitySourceDetails$discoveryUrl`
//! "has been replaced by configuration.cognitoUserPoolConfiguration.issuer" (this service's
//! model), so the service answers both with that one issuer identifier. Both are statements
//! about the POOL, not values of this service's own
//! making: the issuer a pool is reached by is the one that pool stamps into the `iss` claim
//! of every token it mints, so it is read from the pool itself
//! ([`::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::published_pool_issuer`])
//! rather than derived a second time here. A second derivation is what lets one emulator
//! report two different issuers for one pool, and a relying party that joins a presented
//! token to the identity source it came from — by comparing the token's `iss` with the
//! issuer the source reports — can then match neither.
//!
//! A pool publishes its issuer on an address this emulator ANSWERS on, which is what every
//! URL this emulator hands a caller to fetch later has to carry (`AGENTS.md`: an unsigned
//! address is the endpoint this emulator is reached at followed by the resource's path, never
//! a `<service>.<region>` host of AWS's own), and a pool reached through one of AWS's own
//! hostnames publishes the documented regional host. Either way the value is the pool's.
//!
//! A pool this emulator does not hold publishes nothing — the pool the source was written
//! against has been deleted, since a write that names no existing pool is refused
//! ([`super::resolve_user_pool_arn`]) — and then the source's own derivation from the stored
//! ARN is reported ([`super::CognitoUserPoolSource::issuer`]), so a read still answers the
//! member the model makes required.

use super::CognitoUserPoolSource;

/// The issuer reported for `source`: the one the pool it points at publishes, and the
/// source's own derivation from the stored ARN for a pool this emulator no longer holds.
pub fn reported_issuer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &CognitoUserPoolSource,
) -> String {
    ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::published_pool_issuer(
        engine,
        &source.user_pool_id,
    )
    .unwrap_or_else(|| source.issuer())
}

/// The value reported for `source` in the DEPRECATED `discoveryUrl` member: the very issuer
/// reported for it ([`reported_issuer`]), byte for byte.
///
/// That member was replaced BY `configuration.cognitoUserPoolConfiguration.issuer` (this
/// service's model states exactly that on it), and the service answers the two with one
/// value: the pool's issuer identifier, with no discovery path appended. A reader that still
/// takes the deprecated member therefore holds the same `iss` a token minted by that pool
/// carries, and a reader that joins the two members finds them equal.
pub fn reported_discovery_url<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &CognitoUserPoolSource,
) -> String {
    reported_issuer(engine, source)
}
