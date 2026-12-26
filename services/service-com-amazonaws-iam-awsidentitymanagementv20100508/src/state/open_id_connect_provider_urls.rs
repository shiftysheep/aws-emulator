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
//! What a READ of the provider reports is a LOCATOR: "the URL that the IAM OIDC provider
//! resource object is associated with" (`GetOpenIDConnectProvider$Url`) is the issuer a
//! relying party DEREFERENCES — it fetches `<Url>/.well-known/openid-configuration` and then
//! the key set that document locates — so the authority it names has to be one this emulator
//! ANSWERS at. A registered issuer in a zone AWS publishes its OWN endpoints in
//! ([`::service_common::data_plane_addressing::addresses_an_aws_endpoint`]) is no such
//! authority: a client that resolves such a name leaves this emulated environment entirely,
//! carrying the credentials it holds, and reaches genuine AWS infrastructure or nothing at
//! all. A read therefore announces that issuer at the address this emulator is reached at,
//! keeping the registered PATH — the user pool, cluster or tenant the issuer names — so the
//! two well-known documents are fetched from the service of this emulator that holds that
//! resource ([`announced_open_id_connect_url`]). This is the same rule the account's own
//! outbound web identity issuer is built on ([`super::outbound_web_identity_issuer`]):
//! nothing of AWS's own hostnames is announced as an address of this process.
//!
//! Every OTHER registered issuer is reported exactly as it was registered: an identity
//! provider outside AWS's endpoint zones is a provider outside this emulated environment,
//! which nothing here hosts and nothing here can answer for, so replacing its authority would
//! announce an issuer with no documents under it. So is every issuer while this emulator is
//! served on no port at all, which has no address of its own to announce.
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
/// `An OIDC provider with the URL ` and ` already exists. Review the existing providers and
/// resolve the duplicate before trying again.` around the `Url` the request carried.
///
/// The URL in the middle is the REQUESTED one, character for character, not the stored
/// host-and-path: the sentence names back the value the caller submitted, which is what a
/// client matching the refusal compares against its own input.
///
/// A sentence of its own rather than the `… with name … already exists.` family every other
/// entity of this account is refused with ([`super::workload_identity_providers`]), because
/// a provider is keyed on its URL rather than on a name and IAM's own refusal says so, and
/// it carries the remediation clause that family does not: the code
/// `EntityAlreadyExists` is shared by every IAM entity, so the message is what tells a
/// client or a runbook WHICH duplicate it hit and what to do about it.
#[must_use]
pub fn open_id_connect_provider_already_exists(url: &str) -> String {
    format!(
        "An OIDC provider with the URL {url} already exists. Review the existing providers \
         and resolve the duplicate before trying again."
    )
}

impl OpenIdConnectProviderRecord {
    /// "The URL that the IAM OIDC provider resource object is associated with"
    /// (`GetOpenIDConnectProvider$Url`), as a read of this provider reports it: the
    /// registered host-and-path, announced at the address this emulator is reached at where
    /// the registered authority is one of AWS's OWN endpoint hosts
    /// ([`announced_open_id_connect_url`]).
    ///
    /// `announced_authority` is that address ([`announced_endpoint_authority`]), and `None`
    /// is an emulator served on no port at all, which has none to announce.
    ///
    /// A READ: the value is built from what the create stored and the address this process
    /// answers at, and nothing is written — so two reads of one provider served at one
    /// address report one URL.
    #[must_use]
    pub fn reported_url(&self, announced_authority: Option<&str>) -> String {
        announced_open_id_connect_url(&self.url, announced_authority)
    }
}

/// The address this emulator ANNOUNCES a locator of its own at, for the request `ctx` is
/// serving — and `None` for an emulator served on no port at all
/// ([`::service_common::data_plane_addressing::served_endpoint_authority`]), which has no
/// address of its own to put in a locator.
///
/// The ONE place this crate reads that address for a value it REPORTS, so a locator this
/// service announces and the endpoint a caller then dials cannot drift. Both readings are the
/// workspace's shared ones: whether this process is served anywhere at all, and WHICH address
/// a value composed for this request announces
/// ([`::service_common::data_plane_addressing::announced_emulator_authority`], which leads
/// with the endpoint of this emulator the request itself reached and falls back to the address
/// this process is served at).
#[must_use]
pub fn announced_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Option<String> {
    let served = ctx.endpoint();
    ::service_common::data_plane_addressing::served_endpoint_authority(served.as_str())?;
    Some(
        ::service_common::data_plane_addressing::announced_emulator_authority(
            ctx.parts(),
            served.as_str(),
        ),
    )
}

/// The host-and-path a read of a provider registered under `stored` REPORTS, announced at
/// `announced_authority` — the address this emulator is reached at, or `None` for an emulator
/// served on no port at all.
///
/// The registered authority stands unless it is a host AWS publishes its OWN endpoints at
/// ([`::service_common::data_plane_addressing::addresses_an_aws_endpoint`], the workspace's
/// one reading of that zone list). Such a name resolves nowhere near this process — or, worse,
/// at genuine AWS infrastructure — so the issuer is announced at the address this emulator
/// answers on instead, with the registered PATH kept character for character. That is the rule
/// this whole tree publishes a fetchable address by: an address a caller is handed to fetch
/// later is the endpoint this emulator is reached at followed by the resource's own path, never
/// a host of the form `<service>.<region>.amazonaws.com`.
///
/// The PATH is what names the resource whose documents a relying party is after — a user pool's
/// id, a cluster's `/id/` segment — and the service of this emulator holding that resource
/// serves its well-known documents under exactly that path, at the address this emulator is
/// reached at. For a user pool of this emulator the composed value is therefore the very base
/// that pool publishes its discovery document and key set under, and the issuer its tokens
/// carry, so a relying party that dereferences this member lands on the provider itself.
///
/// The ONE place a reported URL is composed, so what a read announces and what the ARN,
/// the duplicate refusal and the `oidc-provider` principal name — all of them the registered
/// text ([`registered_open_id_connect_url`]) — cannot be confused for each other.
#[must_use]
pub fn announced_open_id_connect_url(stored: &str, announced_authority: Option<&str>) -> String {
    let (authority, path) = stored
        .find('/')
        .map_or((stored, ""), |slash| stored.split_at(slash));
    let announced = announced_authority
        .filter(|announced| !announced.is_empty())
        .filter(|_| ::service_common::data_plane_addressing::addresses_an_aws_endpoint(authority));
    match announced {
        Some(announced) => format!("{announced}{path}"),
        None => stored.to_string(),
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

    /// RULE, as the record reports it: a provider announces the registered host-and-path at
    /// the address this emulator is reached at when the registered host is one of AWS's own
    /// endpoints, and exactly as registered otherwise.
    #[test]
    fn a_provider_announces_its_issuer_at_an_address_this_emulator_answers() {
        let record = |url: &str| OpenIdConnectProviderRecord {
            url: url.to_string(),
            client_id_list: Vec::new(),
            thumbprint_list: Vec::new(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            tags: None,
            context_provider: None,
            identity_center_instance_arn: None,
        };
        // The address this emulator is reached at in most rows; the last rows vary it.
        const ANNOUNCED: &str = "127.0.0.1:9297";
        // The rows differ along what the rule generalises over: whether the issuer's host is
        // one AWS itself publishes endpoints at, which of the endpoint zones it sits in, how
        // many path segments it carries, whether it carries a path or a port at all, whether
        // the host merely ends in an endpoint zone's label, whether its authority is already
        // an address this emulator answers on, and whether this emulator is served anywhere.
        let rows: [(&str, &str, Option<&str>, &str); 11] = [
            (
                "a user pool's issuer, whose path is the pool id",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
                Some(ANNOUNCED),
                "127.0.0.1:9297/us-west-2_A1b2C3d4E",
            ),
            (
                "a cluster's issuer, whose path carries two segments",
                "oidc.eks.eu-west-1.amazonaws.com/id/2B6EB643B85E6AAD92C38B3A3EF35FAE",
                Some(ANNOUNCED),
                "127.0.0.1:9297/id/2B6EB643B85E6AAD92C38B3A3EF35FAE",
            ),
            (
                "an AWS endpoint host with no path at all",
                "cognito-idp.us-west-2.amazonaws.com",
                Some(ANNOUNCED),
                "127.0.0.1:9297",
            ),
            (
                "an AWS host in the dual-stack zone",
                "oidc.eks.us-east-1.api.aws/id/ABCDEF",
                Some(ANNOUNCED),
                "127.0.0.1:9297/id/ABCDEF",
            ),
            (
                "an AWS host in the China partition's zone",
                "cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_Pool",
                Some(ANNOUNCED),
                "127.0.0.1:9297/cn-north-1_Pool",
            ),
            (
                "a third-party identity provider, which nothing here hosts",
                "token.actions.githubusercontent.com",
                Some(ANNOUNCED),
                "token.actions.githubusercontent.com",
            ),
            (
                "a third-party issuer carrying a port",
                "idp.example.net:8443/auth",
                Some(ANNOUNCED),
                "idp.example.net:8443/auth",
            ),
            (
                "a host that merely ends in an endpoint zone's label",
                "amazonaws.com.example.net/oidc",
                Some(ANNOUNCED),
                "amazonaws.com.example.net/oidc",
            ),
            (
                "an issuer registered on an address this emulator answers on",
                "127.0.0.1:9297/tenant-oidc",
                Some(ANNOUNCED),
                "127.0.0.1:9297/tenant-oidc",
            ),
            (
                "an AWS endpoint host announced at another served address",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
                Some("emulator.example.internal"),
                "emulator.example.internal/us-west-2_A1b2C3d4E",
            ),
            (
                "an emulator served on no port at all, which announces no address of its own",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
                None,
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
            ),
        ];
        for (case, stored, announced, expected) in rows {
            let reported = record(stored).reported_url(announced);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
