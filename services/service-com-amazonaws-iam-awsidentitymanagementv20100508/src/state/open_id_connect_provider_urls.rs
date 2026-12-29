// SPDX-License-Identifier: CC0-1.0

//! The URL an OIDC provider of this account is REGISTERED under, and the one a read of it
//! REPORTS.
//!
//! A provider's URL is a value its registration CARRIED: "the URL of the identity provider.
//! The URL must begin with https:// and should correspond to the iss claim in the provider's
//! OpenID Connect ID tokens. Per the OIDC standard, path components are allowed but query
//! parameters are not" (`CreateOpenIDConnectProvider$Url`). IAM stores it with the scheme
//! removed — the host-and-path form the provider's ARN is built from
//! ([`super::open_id_connect_provider_arn`]) and the form a second create collides with — so
//! that text is the provider's IDENTITY and nothing rewrites it.
//!
//! What a READ of the provider reports is that same text: "the URL that the IAM OIDC provider
//! resource object is associated with" (`GetOpenIDConnectProvider$Url`) is the issuer the
//! registration named — the value that "should correspond to the iss claim in the provider's
//! OpenID Connect ID tokens", which a relying party compares its tokens against and which the
//! ARN, the duplicate refusal and the `oidc-provider` principal name are all built from. So a
//! read reports the registered host-and-path character for character, for every issuer: the
//! member carries the provider's identity, and no part of it is composed from the address this
//! process happens to be served at. A read that answered an address of this emulator instead
//! would report a different issuer per run and per port, and one that no trust policy, token
//! or ARN of the account names.
//!
//! Split out of [`super`] so the readings of a provider's URL live beside the record it is
//! stored in.

#[allow(unused_imports)]
use super::*;

/// The host-and-path form of the registered URL `url` — what the account STORES for a
/// provider and what its ARN is derived from — or `None` for a value outside the published
/// form of `CreateOpenIDConnectProvider$Url`.
///
/// Three readings, each the doc sentence's own: the value has to begin with the scheme the
/// URL "must begin with" ([`OPEN_ID_CONNECT_URL_SCHEME`]), it may not carry the query the
/// standard does not allow, and it has to name a host, since a URL "typically consists of
/// only a hostname" and one whose first path segment is empty identifies no provider.
///
/// Everything after the scheme is kept character for character — the host, any port it
/// carries and the whole path — because that text is the provider's identity.
///
/// The ONE place a registered URL is read into its stored form, so the text the ARN is
/// derived from, the text a second create collides with and the text a read is built from
/// cannot diverge.
#[must_use]
pub fn registered_open_id_connect_url(url: &str) -> Option<&str> {
    let host_and_path = url.strip_prefix(OPEN_ID_CONNECT_URL_SCHEME)?;
    if host_and_path.contains('?') {
        return None;
    }
    let host = host_and_path.split('/').next().unwrap_or_default();
    (!host.is_empty()).then_some(host_and_path)
}

/// The message IAM refuses a SECOND registration of a URL the account already holds a
/// provider for with — the `EntityAlreadyExistsException` message, whose fixed text is
/// `Provider with url ` and ` already exists.` around the `Url` the request carried, and
/// nothing else.
///
/// The URL in the middle is the REQUESTED one, character for character, not the stored
/// host-and-path: the sentence names back the value the caller submitted, which is what a
/// client matching the refusal compares against its own input.
///
/// The same `<Entity> with <attribute> <value> already exists.` sentence every other entity
/// of this account is refused with ([`super::workload_identity_providers`]), and the
/// sibling of the one a duplicate SAML provider is refused with (`Provider with name `…`
/// already exists.`, `crate::ops::create_saml_provider`): the entity is a provider and the
/// attribute its identity collided on is its `url`, because an OIDC provider is keyed on its
/// URL rather than on a name. Nothing is appended to it — the code `EntityAlreadyExists` is
/// shared by every IAM entity, so the message is what tells a client WHICH duplicate it hit,
/// and a remediation clause of this emulator's own would be a sentence a client matching
/// IAM's text never sees.
#[must_use]
pub fn open_id_connect_provider_already_exists(url: &str) -> String {
    format!("Provider with url {url} already exists.")
}

impl OpenIdConnectProviderRecord {
    /// "The URL that the IAM OIDC provider resource object is associated with"
    /// (`GetOpenIDConnectProvider$Url`), as a read of this provider reports it: the registered
    /// host-and-path, exactly as the create stored it.
    ///
    /// A READ: the value is what the create stored and nothing else, so every read of one
    /// provider reports one URL, whatever address answered the call.
    #[must_use]
    pub fn reported_url(&self) -> String {
        self.url.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a registered URL inside the published form is stored as its host-and-path, with
    /// the scheme removed and every other character kept; one outside that form is read as
    /// naming no provider.
    #[test]
    fn a_registered_url_is_stored_as_its_host_and_path() {
        // The rows differ along what the rule generalises over: whether the scheme is the
        // one the URL must begin with, how many path segments the issuer carries, whether it
        // carries a path at all, whether it names a host, and whether it carries a query.
        let rows: [(&str, &str, Option<&str>); 9] = [
            (
                "a host alone",
                "https://server.example.org",
                Some("server.example.org"),
            ),
            (
                "a host and one path segment",
                "https://server.example.org/oidc",
                Some("server.example.org/oidc"),
            ),
            (
                "a host and several path segments",
                "https://oidc.eks.eu-west-1.amazonaws.com/id/7A1B2C3D/extra",
                Some("oidc.eks.eu-west-1.amazonaws.com/id/7A1B2C3D/extra"),
            ),
            (
                "an issuer of a service AWS itself hosts, which is stored as registered",
                "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
                Some("cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E"),
            ),
            (
                "a host with a port, kept as written",
                "https://server.example.org:8443/oidc",
                Some("server.example.org:8443/oidc"),
            ),
            ("the other scheme", "http://server.example.org", None),
            ("no scheme at all", "server.example.org", None),
            (
                "a query, which the standard does not allow",
                "https://server.example.org/oidc?audience=a",
                None,
            ),
            ("no host at all", "https:///oidc", None),
        ];

        for (case, registered, expected) in rows {
            let stored = registered_open_id_connect_url(registered);
            assert_eq!(
                stored, expected,
                "case {case:?}: expected {expected:?}, got {stored:?}"
            );
        }
    }

    /// RULE: the duplicate-URL refusal is the family sentence `Provider with url ` … `
    /// already exists.`, carrying the requested URL and nothing else.
    #[test]
    fn a_duplicate_url_is_refused_with_the_family_sentence() {
        // The rows differ along what the rule generalises over: the issuer's path depth, its
        // case, whether its authority carries a port, and whether the host is one AWS itself
        // publishes endpoints at.
        let rows: [(&str, &str); 5] = [
            ("a bare host", "https://server.example.org"),
            ("a host and one path segment", "https://example.com/oidc"),
            (
                "a user pool's issuer, whose path is the pool id",
                "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
            ),
            (
                "a mixed-case host and path",
                "https://Accounts.Example.COM/Realms/Main",
            ),
            (
                "an authority carrying a port",
                "https://idp.example.net:8443/auth",
            ),
        ];
        for (case, requested) in rows {
            let message = open_id_connect_provider_already_exists(requested);
            let expected = format!("Provider with url {requested} already exists.");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE, as the record reports it: a provider reports the registered host-and-path, for
    /// every issuer and whatever address this emulator is served at.
    #[test]
    fn a_provider_reports_the_issuer_it_was_registered_with() {
        let record = |url: &str| OpenIdConnectProviderRecord {
            url: url.to_string(),
            client_id_list: Vec::new(),
            thumbprint_list: Vec::new(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            tags: None,
            context_provider: None,
            identity_center_instance_arn: None,
        };
        // The rows differ along what the rule generalises over: whether the issuer's host is
        // one AWS itself publishes endpoints at, which of the endpoint zones it sits in, how
        // many path segments it carries, whether it carries a path or a port at all, whether
        // the host merely ends in an endpoint zone's label, and whether its authority is an
        // address this emulator answers on.
        let rows: [(&str, &str); 9] = [
            (
                "a user pool's issuer, whose path is the pool id",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
            ),
            (
                "a cluster's issuer, whose path carries two segments",
                "oidc.eks.eu-west-1.amazonaws.com/id/2B6EB643B85E6AAD92C38B3A3EF35FAE",
            ),
            (
                "an AWS endpoint host with no path at all",
                "cognito-idp.us-west-2.amazonaws.com",
            ),
            (
                "an AWS host in the dual-stack zone",
                "oidc.eks.us-east-1.api.aws/id/ABCDEF",
            ),
            (
                "an AWS host in the China partition's zone",
                "cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_Pool",
            ),
            (
                "a third-party identity provider, which nothing here hosts",
                "token.actions.githubusercontent.com",
            ),
            (
                "a third-party issuer carrying a port",
                "idp.example.net:8443/auth",
            ),
            (
                "a host that merely ends in an endpoint zone's label",
                "amazonaws.com.example.net/oidc",
            ),
            (
                "an issuer registered on an address this emulator answers on",
                "127.0.0.1:9297/tenant-oidc",
            ),
        ];
        for (case, stored) in rows {
            let reported = record(stored).reported_url();
            assert_eq!(
                reported, stored,
                "case {case:?}: expected {stored:?}, got {reported:?}"
            );
        }
    }
}
