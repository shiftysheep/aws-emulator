// SPDX-License-Identifier: CC0-1.0

//! The account's CAPTCHA application integration: the URL every operation that reports one
//! publishes, and the integration this emulator SERVES at that URL.
//!
//! `ListAPIKeysResponse$ApplicationIntegrationURL` is "the CAPTCHA application integration
//! URL, for use in your JavaScript implementation" and `GetWebACLResponse$ApplicationIntegrationURL`
//! "the URL to use in SDK integrations" — an address a client LOADS the integration FROM: a
//! script element in a page, a build step that fetches the integration, a host allow-list
//! entry something then loads from.
//!
//! That is two halves, and both are this module's:
//!
//! * WHAT the URL is. The member names WAF's own client application integration, which WAF
//!   hosts per account under one published name: the account's integration id as a path
//!   segment, ending in the `/` a client appends an entry point to
//!   ([`application_integration_url`], [`integration_path`]). AWS publishes two integrations
//!   in two forms — the CAPTCHA integration with one copy of the id in its path and the
//!   intelligent-threat SDK with two — and both forms are kept, because a client reads the
//!   form to tell the CAPTCHA API from the SDK one ([`sdk_integration_url`]). The AUTHORITY is
//!   an address of THIS EMULATOR ([`crate::service::requests::announced_base`]), because the
//!   member exists to be FETCHED: a name in AWS's own zone resolves to the real service, or to
//!   nothing at all, for every client of this emulator, so a URL composed on it could never
//!   load the integration it names.
//! * WHERE it is answered. The route that serves the integration claims the PATH this
//!   module composes ([`addressed_integration`], [`crate::service::captcha_integration`])
//!   at whatever authority a request reached this process at, so the documents the
//!   published URL names are served here. Nothing in this module dials, resolves or connects
//!   to anything: the URL is text a caller reads, written into a response member and nowhere
//!   else.
//! * WHAT is served there. An address that answers nothing publishes no integration, so the
//!   documents the plane answers with are here ([`integration_asset`], served by
//!   [`crate::service::captcha_integration`]): the integration URL itself, which IS the
//!   address a page loads the integration from, the two entry points WAF's client application
//!   integration documents a page loading it by — `jsapi.js` for the CAPTCHA API and
//!   `challenge.js` for the challenge API — and an index naming them for a reader that opens
//!   the address in a browser.
//!
//! What the served script carries is what this emulator can BACK: the WAF token the document
//! already holds — the `aws-waf-token` cookie WAF's own scripts keep it in, which is the
//! cookie this service's data plane inspects ([`crate::service::edge`]) — the fetch that
//! carries that cookie, and the reading of the action header that plane stamps on a request it
//! intercepted. It acquires no token of its own: nothing in this emulator solves a CAPTCHA
//! puzzle or runs a challenge, which is the limit the data plane's own token inspection
//! already states, so the script reports a document that holds no token as holding none
//! rather than handing a client a value WAF never issued.

use super::*;

/// The label WAF serves the CAPTCHA JavaScript integration under in the zone it publishes its
/// own integration hosts in (`https://<id>.<region>.captcha-sdk.awswaf.com/<id>/`).
///
/// The NAME of the integration, and so part of the name the account's own integration id is
/// derived from ([`captcha_integration_id`]), which is what keeps that id a property of the
/// account rather than of any one request. The published URL itself is composed on an address
/// of THIS EMULATOR ([`application_integration_url`]), because a client reads the member in
/// order to FETCH the integration and nothing of AWS's own zone answers for this deployment.
pub const CAPTCHA_SDK_LABEL: &str = "captcha-sdk";

/// The DNS zone WAF publishes those names IN: the rightmost labels of every integration
/// host, and the one part of the published authority that names neither the integration nor
/// the Region nor the service's own label.
pub const CAPTCHA_SDK_ZONE: &str = "awswaf.com";

/// The domain AWS serves the CAPTCHA and challenge JavaScript integration under
/// (`captcha-sdk.awswaf.com`), composed from the two parts above so the label the published
/// authority carries and the name the integration is known BY cannot drift apart.
///
/// The NAME of the integration, and so the name the account's own integration id is derived
/// from ([`captcha_integration_id`]), which is what keeps that id a property of the account
/// rather than of any one request.
fn captcha_sdk_domain() -> String {
    format!("{CAPTCHA_SDK_LABEL}.{CAPTCHA_SDK_ZONE}")
}

/// How many lowercase hex characters the integration id in
/// [`application_integration_url`] carries.
///
/// The id WAF publishes the CAPTCHA integration under is a SIX-byte id rendered as
/// hex, so the path segment is twelve characters wide. A client that splits the id
/// out of the URL — to build a script tag, a host allow-list entry or a CSP entry —
/// or that recovers the integration id from it, reads an id of that width, so that is
/// the width the URL is composed from.
pub const CAPTCHA_INTEGRATION_ID_LENGTH: usize = 12;

/// How many bytes of the account digest the id is rendered from: two lowercase hex
/// characters per byte.
const CAPTCHA_INTEGRATION_ID_BYTES: usize = CAPTCHA_INTEGRATION_ID_LENGTH / 2;

/// How many bytes the digest the id is drawn from carries, read off the digest type
/// itself rather than written out, so the bound below stays true of whichever digest
/// [`captcha_integration_id`] renders.
const CAPTCHA_DIGEST_BYTES: usize =
    <<::sha2::Sha256 as ::sha2::digest::OutputSizeUser>::OutputSize as ::sha2::digest::typenum::Unsigned>::USIZE;

/// The id is a whole number of bytes of a digest that HAS that many bytes, so the
/// slice [`captcha_integration_id`] renders is always there and always renders the
/// full width above.
const _: () = assert!(
    CAPTCHA_INTEGRATION_ID_BYTES <= CAPTCHA_DIGEST_BYTES
        && CAPTCHA_INTEGRATION_ID_LENGTH.is_multiple_of(2)
);

/// The id of this account's CAPTCHA integration: the path segment of
/// [`application_integration_url`], and the segment the plane that serves the integration
/// recognises a request for it by ([`addressed_integration`]).
///
/// An account's integration is not a resource a caller creates — nothing in this
/// model mints or names one — so the id is a PROPERTY of the account: the same
/// value on every call, derived from the account the emulator serves (the `sha2`
/// digest this crate renders every other derived value with), never from the
/// request that happens to ask for the URL.
pub fn captcha_integration_id() -> String {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(captcha_sdk_domain().as_bytes());
    hasher.update(::engine::emulator_account_id().as_bytes());
    let digest = hasher.finalize();
    ::hex::encode(&digest[..CAPTCHA_INTEGRATION_ID_BYTES])
}

/// The `ApplicationIntegrationURL` this account's clients load the CAPTCHA JavaScript
/// integration from, under `base` — the base URL this emulator announces its own addresses at
/// for the call reporting it ([`crate::service::requests::announced_base`]).
///
/// WAF hosts the integration per ACCOUNT and answers its URL whatever keys the account holds
/// — a client reads the URL from a listing BEFORE it mints its first key — so the integration
/// the URL names is the account's own on every call.
///
/// The form is the CAPTCHA one: the account's integration id as the single path segment
/// ([`integration_path`]), ending in the `/` a client appends an entry point to. A client that
/// reads that segment recovers the account's integration id, and the documents the URL names
/// are served by this emulator at that same path ([`addressed_integration`],
/// [`integration_asset`], [`crate::service::captcha_integration`]) — which is why the
/// AUTHORITY is this emulator's own rather than a name in AWS's zone, which resolves to the
/// real service or to nothing at all for every client of this emulator.
///
/// The value is COMPOSED and never dialled. This module opens no socket, builds no client
/// and resolves no name: the string it returns is reference data a caller reads — it flows
/// into a response body and nowhere else.
pub fn application_integration_url(base: &str) -> String {
    published_integration_url(base, &integration_path())
}

/// The `ApplicationIntegrationURL` a web ACL running a qualifying managed rule group
/// publishes: the SDK form of the same integration, under the same `base`.
///
/// `GetWebACLResponse$ApplicationIntegrationURL` is "the URL to use in SDK integrations with
/// Amazon Web Services managed rule groups", which is the integration a page loads
/// `challenge.js` from, and AWS publishes it carrying the integration id TWICE — the id that
/// names the account's integration and the id of the integration's own path — where the
/// CAPTCHA form carries it once. The two forms are what tells a client which integration it
/// was handed, so both are composed here and both are served ([`addressed_integration`]).
pub fn sdk_integration_url(base: &str) -> String {
    published_integration_url(base, &sdk_integration_path())
}

/// The one composition behind both published forms: `path` under `base`.
fn published_integration_url(base: &str, path: &str) -> String {
    format!("{base}{path}", base = base.trim_end_matches('/'))
}

/// The request path this account's CAPTCHA integration is served at: the account's
/// integration id as the path segment and the trailing `/` a client appends an entry point
/// to.
///
/// Shared by the URL every operation publishes ([`application_integration_url`]) and by the
/// route that answers there ([`addressed_integration`]), so the address this service
/// publishes is the address it serves.
pub fn integration_path() -> String {
    format!("/{}/", captcha_integration_id())
}

/// The request path the SDK form of the integration is served at: the account's integration
/// id twice, ending in the same `/` ([`sdk_integration_url`]).
pub fn sdk_integration_path() -> String {
    let id = captcha_integration_id();
    format!("/{id}/{id}/")
}

/// The entry point a request `uri` asks this account's integration for — the path BELOW
/// [`integration_path`], empty for the integration URL itself — or `None` when the request
/// addresses no integration of this account.
///
/// The inverse of the composition above, read through the shared addressing module, so a URL
/// this service published resolves back to the integration it names. The id segment is the
/// account's own, so a path under any other first segment is not this plane's; a second
/// segment carrying that same id is the SDK form of the one integration
/// ([`sdk_integration_path`]), so both published forms resolve to the same entry points.
pub fn addressed_integration(uri: &str) -> Option<&str> {
    let path = ::service_common::request_path(uri);
    let (segment, within) = ::service_common::data_plane_addressing::first_segment(path)?;
    let id = captcha_integration_id();
    if segment != id {
        return None;
    }
    let within = match ::service_common::data_plane_addressing::first_segment(within) {
        Some((repeated, under)) if repeated == id => under,
        _ => within,
    };
    Some(within.trim_start_matches('/'))
}

/// One document the integration serves: what it is, and the bytes a client loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationAsset {
    /// The media type the document is served as, read off the document's own name through
    /// the tree's one reading of that question
    /// (`service_common::web_media_type::media_type_of_path`) — a script served as anything
    /// else is not executed by a browser that loaded it.
    pub media_type: &'static str,
    /// The document itself.
    pub content: &'static str,
}

/// The entry point WAF's client application integration documents for the CAPTCHA
/// JavaScript API: the page loads `<integration URL>jsapi.js`.
const CAPTCHA_API_ENTRY_POINT: &str = "jsapi.js";

/// The entry point it documents for the challenge JavaScript API:
/// `<integration URL>challenge.js`.
const CHALLENGE_API_ENTRY_POINT: &str = "challenge.js";

/// The name the integration's own index is served under, which is where its media type is
/// read from; the index answers the integration URL itself, which carries no document name.
const INTEGRATION_INDEX_NAME: &str = "index.html";

/// Every document this integration serves: the entry point it is asked for, the name its
/// media type is read from, and the document.
///
/// The integration URL ITSELF (`""`, the URL with nothing appended) answers the client
/// script, because that URL is the integration: "the CAPTCHA application integration URL,
/// for use in your JavaScript implementation" is what a page loads, and a page that appends
/// either of the two entry points WAF documents loads the same integration. The index names
/// those entry points for a reader that opens the address in a browser. Everything else under
/// the integration is a document it does not publish.
const INTEGRATION_ASSETS: &[(&str, &str, &str)] = &[
    ("", CAPTCHA_API_ENTRY_POINT, INTEGRATION_CLIENT_SCRIPT),
    (
        CAPTCHA_API_ENTRY_POINT,
        CAPTCHA_API_ENTRY_POINT,
        INTEGRATION_CLIENT_SCRIPT,
    ),
    (
        CHALLENGE_API_ENTRY_POINT,
        CHALLENGE_API_ENTRY_POINT,
        INTEGRATION_CLIENT_SCRIPT,
    ),
    (
        INTEGRATION_INDEX_NAME,
        INTEGRATION_INDEX_NAME,
        INTEGRATION_INDEX,
    ),
];

/// The document the integration serves for the entry point `within`
/// ([`addressed_integration`]), or `None` for one it publishes nothing at.
pub fn integration_asset(within: &str) -> Option<IntegrationAsset> {
    INTEGRATION_ASSETS
        .iter()
        .find(|(entry_point, _, _)| *entry_point == within)
        .map(|(_, name, content)| IntegrationAsset {
            media_type: ::service_common::web_media_type::media_type_of_path(name),
            content,
        })
}

/// The integration's own index: the document the integration URL itself answers, naming the
/// entry points a page loads the integration by.
const INTEGRATION_INDEX: &str = "<!DOCTYPE html>\n\
    <html lang=\"en\">\n\
    <head><meta charset=\"utf-8\"><title>WAF client application integration</title></head>\n\
    <body>\n\
    <p>This address serves this account's WAF client application integration.</p>\n\
    <ul>\n\
    <li><a href=\"jsapi.js\">jsapi.js</a>: the CAPTCHA JavaScript API.</li>\n\
    <li><a href=\"challenge.js\">challenge.js</a>: the challenge JavaScript API.</li>\n\
    </ul>\n\
    </body>\n\
    </html>\n";

/// The client script the integration URL itself and both documented entry points serve.
///
/// A real script, loadable and runnable by the page that reads the integration URL out of an
/// API answer: it exposes the token this document holds, the fetch that carries it, and the
/// reading of the header the data plane stamps on a request it intercepted. It acquires no
/// token, for the reason the module docs give.
///
/// It defines BOTH globals WAF's own client application integration defines, because one
/// document serves both entry points: `AwsWafCaptcha`, which is what a page that loaded
/// `jsapi.js` reads the CAPTCHA API through, and `AwsWafIntegration`, which is what a page
/// that loaded `challenge.js` reads the challenge API through. The CAPTCHA API's own puzzle
/// is not among them: nothing in this emulator renders or solves one, so asking for one is
/// reported as the error it is rather than answered with a token WAF never issued.
const INTEGRATION_CLIENT_SCRIPT: &str = r#"// The WAF client application integration served
// for this account. It carries the WAF token a document holds and reads what the web ACL in
// front of a protected resource answered; it issues no token of its own.
(function (scope) {
  "use strict";

  // The cookie WAF's own CAPTCHA and challenge scripts keep an acquired token in, and the
  // cookie a web ACL's token inspection reads a request's token out of.
  var TOKEN_COOKIE = "aws-waf-token";
  // The header WAF stamps on a response it served itself for a request a CAPTCHA or a
  // challenge action intercepted.
  var ACTION_HEADER = "x-amzn-waf-action";

  // The token this document holds, or null when it holds none.
  function storedToken() {
    var jar = (scope.document && scope.document.cookie) || "";
    var entries = jar.split(";");
    for (var index = 0; index < entries.length; index++) {
      var entry = entries[index];
      var split = entry.indexOf("=");
      if (split < 0) {
        continue;
      }
      if (entry.slice(0, split).trim() !== TOKEN_COOKIE) {
        continue;
      }
      var value = entry.slice(split + 1).trim();
      if (value.length > 0) {
        return decodeURIComponent(value);
      }
    }
    return null;
  }

  var integration = {
    // Whether this document holds a WAF token at all.
    hasToken: function () {
      return storedToken() !== null;
    },
    // The token this document holds. A document holding none is told so: this integration
    // mints no token, so it hands back no value WAF did not issue.
    getToken: function () {
      var token = storedToken();
      if (token === null) {
        return Promise.reject(new Error("this document holds no " + TOKEN_COOKIE));
      }
      return Promise.resolve(token);
    },
    // A fetch that carries this document's cookies, so the token travels with the request
    // and the web ACL in front of the resource inspects it.
    fetch: function (input, init) {
      var options = {};
      if (init) {
        for (var key in init) {
          if (Object.prototype.hasOwnProperty.call(init, key)) {
            options[key] = init[key];
          }
        }
      }
      options.credentials = "include";
      return scope.fetch(input, options);
    },
    // The action a web ACL took on a response this document already has, or null for a
    // response WAF did not serve itself.
    actionTaken: function (response) {
      var headers = response && response.headers;
      if (!headers || typeof headers.get !== "function") {
        return null;
      }
      return headers.get(ACTION_HEADER);
    }
  };

  scope.AwsWafIntegration = integration;

  // The CAPTCHA JavaScript API, which is what a page that loaded `jsapi.js` reads: the same
  // token and fetch surface, plus the puzzle entry point the API documents. This deployment
  // renders and solves no puzzle, so a page that asks for one is told so through the error
  // callback it supplied rather than handed a token WAF never issued.
  scope.AwsWafCaptcha = {
    hasToken: integration.hasToken,
    getToken: integration.getToken,
    fetch: integration.fetch,
    actionTaken: integration.actionTaken,
    renderCaptcha: function (container, options) {
      var settings = options || {};
      var reason = new Error("this WAF integration serves no CAPTCHA puzzle");
      if (typeof settings.onError === "function") {
        settings.onError(reason);
        return;
      }
      throw reason;
    }
  };
})(typeof globalThis === "object" ? globalThis : this);
"#;

/// Whether `web_acl` uses the client-application JavaScript integration, which is what
/// decides whether a read of it reports [`sdk_integration_url`].
///
/// `GetWebACLResponse$ApplicationIntegrationURL` is "the URL to use in SDK integrations
/// with Amazon Web Services managed rule groups … This is only populated if you are
/// using a rule group in your web ACL that integrates with your applications in this
/// way" — so the URL is reported for a web ACL that integrates with the application it
/// protects, and left out for one that does not. Two things make a web ACL one of those:
///
/// * it asks WAF to INJECT the JavaScript SDK into the responses of a protected resource
///   type (`AssociationConfig$ChallengeJavascriptSdkInjection`), which is the integration
///   carried out for the application rather than by it; or
/// * one of its rules runs a managed rule group in a configuration that QUALIFIES it for
///   that SDK ([`qualifies_for_challenge_sdk_injection`]) — "your web ACL must also
///   contain at least one of the following qualifying managed rule groups. WAF Bot
///   Control qualifies only at the `TARGETED` inspection level, not at `COMMON`"
///   (`…$ChallengeJavascriptSdkInjection`'s own doc). It is the one reading of which
///   configurations run the client SDK's challenge, so a web ACL whose Bot Control runs
///   at the common level publishes no integration URL: nothing in that configuration
///   asks a page to load the SDK.
///
/// The rule list is walked whole, nestings included ([`nested_statements`]), because a
/// managed rule group reference may sit inside one.
pub fn uses_application_integration(web_acl: &WebACL) -> bool {
    let injects_the_sdk = web_acl.association_config.as_ref().is_some_and(|config| {
        config
            .challenge_javascript_sdk_injection
            .as_ref()
            .is_some_and(|injection| !injection.is_empty())
    });
    if injects_the_sdk {
        return true;
    }
    // A rule group a Firewall Manager policy put in front of or behind this web ACL's
    // own rules runs here too, so a group of that kind integrates with the application
    // just as one of the account's own rules does.
    let managed_for_the_account = web_acl
        .pre_process_firewall_manager_rule_groups
        .iter()
        .chain(web_acl.post_process_firewall_manager_rule_groups.iter())
        .flatten()
        .filter_map(|group| {
            group
                .firewall_manager_statement
                .managed_rule_group_statement
                .as_ref()
        })
        .any(qualifying_managed_rule_group);
    if managed_for_the_account {
        return true;
    }
    qualifies_for_challenge_sdk_injection(web_acl.rules.as_deref().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the `ApplicationIntegrationURL` this service publishes names the account's
    /// client application integration at an address of THIS EMULATOR — the base the call
    /// reporting it was answered at, and a path of the account's integration id ending in `/`,
    /// carrying that id once for the CAPTCHA integration and twice for the SDK one. So a
    /// client that reads the path recovers the account's integration id, and both published
    /// forms are addresses this service answers at, which is what makes the member one a
    /// client can load the integration from.
    ///
    /// The rows differ along the only part a call decides, the base it was answered at: a
    /// loopback address with a port, a name an operator serves this emulator under, one with
    /// no port, and the base an emulator served on no port at all reports. The id is the
    /// ACCOUNT's, so it does not move between rows.
    #[test]
    fn the_published_integration_url_is_served_by_this_emulator() {
        let id = captcha_integration_id();
        for (case, base) in [
            ("a loopback address with a port", "https://127.0.0.1:9297"),
            ("a name an operator serves this emulator under", "https://waf.internal:8443"),
            ("such a name on no port", "https://waf.internal"),
            (
                "an emulator served on no port at all",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
            ),
        ] {
            for (form, published, path) in [
                (
                    "the CAPTCHA integration",
                    application_integration_url(base),
                    format!("/{id}/"),
                ),
                (
                    "the intelligent-threat SDK integration",
                    sdk_integration_url(base),
                    format!("/{id}/{id}/"),
                ),
            ] {
                let expected = format!("{base}{path}");
                assert_eq!(
                    published, expected,
                    "case {case:?} / {form:?}: expected the integration published at \
                     {expected:?}, got {published:?}"
                );
                // A member a client FETCHES may not name AWS's own integration zone, which
                // nothing of this emulator answers for.
                assert!(
                    !published.contains(CAPTCHA_SDK_ZONE),
                    "case {case:?} / {form:?}: the published address must be one this \
                     emulator answers on, got {published:?}"
                );
                // The path the URL carries is the one this service serves the integration
                // at, so a fetch of either entry point under it loads the integration.
                for entry_point in ["", "jsapi.js", "challenge.js"] {
                    assert_eq!(
                        addressed_integration(&format!("{path}{entry_point}")),
                        Some(entry_point),
                        "case {case:?} / {form:?}: the path the URL carries must be the one \
                         this service serves the integration at, got {published:?}"
                    );
                }
            }
        }
        // A path under any other first segment is not this plane's.
        assert_eq!(
            addressed_integration("/not-the-integration/jsapi.js"),
            None,
            "case \"a path under another segment\": only the account's own integration id \
             addresses this plane"
        );
    }
}
