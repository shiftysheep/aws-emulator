// SPDX-License-Identifier: CC0-1.0

//! The WAFv2 WEB ACL in front of a distribution: how one viewer request is decided before
//! the edge reads its cache or reaches an origin.
//!
//! `DistributionConfig$WebACLId` is "a unique identifier that specifies the WAF web ACL, if
//! any, to associate with this distribution. To specify a web ACL created using the latest
//! version of WAF, use the ACL ARN" — and the association is the DISTRIBUTION's own, which
//! is why WAFv2's `AssociateWebACL` documents "for Amazon CloudFront, don't use this call.
//! Instead, use your CloudFront distribution configuration". So this module resolves the web
//! ACL a distribution's stored configuration names and asks WAFv2 about the request:
//! "CloudFront responds to requests either with the requested content or with an HTTP 403
//! status code (Forbidden)", and a refusal is answered at the edge, before the cache is read
//! and with no origin request made.
//!
//! The decision itself is WAFv2's own
//! ([`service_com_amazonaws_wafv2_awswaf_20190729::service::edge::decide_against`]): this
//! module holds no second reading of a rule tree. It does the two things only this service
//! can do — name WHICH web ACL the distribution put in front of itself, and read the viewer
//! request into the components a `FieldToMatch` names — and says what the edge answers.
//!
//! The same resolution is what an ASSOCIATION is admitted by ([`associable`]), and what a
//! write carrying a whole `DistributionConfig` is admitted by
//! ([`inaccessible_web_acl`]): the web ACL a CloudFront resource is put behind has to be one
//! WAF holds, however the configuration naming it arrived, so the one module that asks WAF
//! about a distribution's web ACL is where both questions are asked.

use aws_smithy_runtime_api::http::Request as RtRequest;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge as waf_edge;
use service_com_amazonaws_wafv2_awswaf_20190729::service::logs as waf_logs;

/// The status a terminating action is answered under when the action names none —
/// `EdgeAction::default_status` answers one for every terminating action, so this is only
/// the fallback, and it is the status CloudFront's own documentation names for a request a
/// web ACL does not let through (`403`).
const EDGE_REFUSAL_STATUS: u16 = 403;

/// What the edge answers for a viewer request the web ACL in front of the distribution did
/// not let through.
#[derive(Debug)]
pub struct Refusal {
    /// The status the refusal is answered under.
    pub status: u16,
    /// The media type of [`Self::body`], when the web ACL's custom response names one.
    pub content_type: Option<String>,
    /// The body the web ACL's custom response serves, empty when it configures none.
    pub body: Vec<u8>,
    /// The headers the web ACL's custom response configures, in that order.
    pub headers: Vec<(String, String)>,
    /// Whether the answer is CLOUDFRONT's to word rather than WAF's: a `Block` that
    /// configures no `CustomResponse` is answered by the protected resource's own service —
    /// "CloudFront responds to requests either with the requested content or with an HTTP 403
    /// status code (Forbidden)" — so the edge renders its own generated page for it, while
    /// every response WAF configured is served exactly as WAF composed it.
    pub generated: bool,
}

/// What the web ACL `web_acl_id` names decides about the viewer request `req`, whose path
/// within the distribution's endpoint is `viewer_path`, whose query string (without its
/// leading `?`) is `query` and whose `Host` the viewer addressed the distribution by is
/// `viewer_host`, beside the record that web ACL's own `LoggingConfiguration` logs about the
/// request.
///
/// A `None` refusal lets the request through: the distribution names no web ACL, names one
/// by an identifier that is no WAFv2 ARN (a WAF Classic ACL id, whose rules this emulator
/// holds none of), names one this emulator does not hold, or the web ACL allowed it.
///
/// The record is WAFv2's ([`waf_logs`]); this service only DELIVERS it, with
/// `waf_logs::deliver`, because the write is a call made from the operation serving the
/// request. `None` when the web ACL logs nothing about this request.
///
/// The two stores are locked one after the other and never at the same time, and the wafv2
/// side locks nothing of this service's, so the two cannot deadlock: the caller releases
/// this service's store before asking, and the decision reads its own records under a
/// shared lock, evaluates with the lock released, writes its data plane's own bookkeeping
/// under an exclusive one, and publishes the `AWS/WAFV2` counters once that lock is gone.
#[allow(clippy::too_many_arguments)]
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    web_acl_id: &str,
    distribution_id: &str,
    req: &RtRequest,
    viewer_path: &str,
    query: &str,
    viewer_host: &str,
    request_id: &str,
) -> (Option<Refusal>, Option<waf_logs::LoggedRecord>) {
    if !names_a_web_acl_arn(web_acl_id) {
        return (None, None);
    }
    // The body as it arrived, which is what a rule inspecting `FieldToMatch$Body` reads. A
    // viewer request this plane serves is one the front door handed over whole, so its body
    // is in memory; a body that cannot be read as bytes runs against no body rather than
    // being quietly inspected as an empty one.
    let body = req.body().bytes().map(<[u8]>::to_vec).unwrap_or_default();
    // The connection the edge accepted this request on. A viewer request this plane serves
    // is dispatched in process, so it came from this machine
    // (`waf_edge::IN_PROCESS_CLIENT_IP`) and never from an address the viewer states in a
    // forwarded-for header of its own: that header is a claim, and WAF reads it only where
    // a statement's forwarded-IP configuration asks it to.
    let inspected = waf_edge::InspectedRequest::of_parts(
        req.method(),
        viewer_path,
        query,
        viewer_headers(req, viewer_host),
        body,
        waf_edge::IN_PROCESS_CLIENT_IP,
    );
    let Some(decided) = waf_edge::decide_against_connection(
        engine,
        web_acl_id,
        &inspected,
        &viewer_context(req, distribution_id, request_id),
    ) else {
        return (None, None);
    };
    let logged = decided.log_record.clone();
    if decided.action.is_allow() {
        return (None, logged);
    }
    ::tracing::debug!(
        web_acl = %web_acl_id,
        rule = decided.rule_name.as_deref().unwrap_or("<default action>"),
        "the web acl in front of this distribution does not let the request through"
    );
    // A terminating action that configures its own `CustomResponse` is served BY WAF: the
    // status, the headers and the body are the web ACL's own, and the edge produced none of
    // them. Either way the answer carries the headers WAF stamps on a response it generates
    // itself — `EdgeDecision::response_headers`, which names the action of a `Captcha` or
    // `Challenge` interception.
    let stamped = decided.response_headers;
    let refusal = match decided.custom_response {
        Some(custom) => Refusal {
            status: custom.status,
            content_type: custom.content_type,
            body: custom.body,
            headers: custom.headers.into_iter().chain(stamped).collect(),
            generated: false,
        },
        None => Refusal {
            status: decided
                .action
                .default_status()
                .unwrap_or(EDGE_REFUSAL_STATUS),
            content_type: None,
            body: Vec::new(),
            headers: stamped,
            // A `Block` carrying no response of its own is the one refusal WAF leaves to the
            // protected resource's own service to word; a `Captcha` or `Challenge`
            // interception is answered out of WAF's own envelope, and a client that asked
            // for no HTML is served that envelope alone.
            generated: decided.action == waf_edge::EdgeAction::Block,
        },
    };
    (Some(refusal), logged)
}

/// The headers of the viewer request `req` AS THE VIEWER SENT THEM, which is what WAF
/// inspects and what a record of the request reproduces.
///
/// A viewer request that arrived at a distribution's own edge address is handed to this
/// plane re-addressed to this service's endpoint — the plane resolves the distribution out
/// of a reserved path — with the viewer's `Origin` carried under a reserved name of this
/// emulator's own (`crate::state::edge_endpoint`). That re-addressing is how the request got
/// here and is no part of the request, so it is undone: the `Host` reads the name the viewer
/// addressed the distribution by (`super::edge::viewer_host`, the name it dialled or the one
/// the distribution publishes), the viewer's `Origin` travels under its own name again, and
/// the reserved name travels no further.
///
/// The reserved names the viewer's TLS fingerprints arrived under travel no further either:
/// a fingerprint is a property of the HANDSHAKE, which WAF inspects through
/// `FieldToMatch$JA3Fingerprint` ([`viewer_connection`]) rather than as a header the client
/// sent — and a record of the request reproduces exactly the headers the client sent.
fn viewer_headers(req: &RtRequest, viewer_host: &str) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in req.headers().iter() {
        if name == VIEWER_JA3_FINGERPRINT || name == VIEWER_JA4_FINGERPRINT {
            continue;
        }
        let (name, value) = match name {
            HOST_HEADER => (name, viewer_host),
            _ if name == VIEWER_ORIGIN_HEADER => (ORIGIN_HEADER, value),
            _ => (name, value),
        };
        headers.push((name.to_string(), value.to_string()));
    }
    headers
}

/// The reserved names the viewer's own TLS fingerprints reach this data plane under, from the
/// address that TERMINATED the viewer's handshake (`crate::state::edge_endpoint`).
///
/// Only that address knows what the viewer's TLS stack offered — the hello is gone by the time
/// the request is read — and the leg from there into this plane is this emulator calling
/// itself, so the values travel under names of this emulator's own: a value a VIEWER sent
/// under either name on that address is not forwarded, and no origin request carries them
/// (`super::edge::HEADERS_NEVER_FORWARDED`).
///
/// They are this emulator's PLUMBING and not a credential: a client that already holds this
/// emulator's own endpoint can state them on a request it addresses to the data plane there,
/// exactly as it can state the reserved name the viewer's `Origin` travels under
/// ([`super::edge::response_headers::VIEWER_ORIGIN`]). Nothing is authorized by them — what
/// they decide is which fingerprint the web ACL inspects for, and reports about, that
/// caller's own request.
pub const VIEWER_JA3_FINGERPRINT: &str = "x-emulator-cloudfront-viewer-ja3";
/// See [`VIEWER_JA3_FINGERPRINT`].
pub const VIEWER_JA4_FINGERPRINT: &str = "x-emulator-cloudfront-viewer-ja4";

/// What THIS service knows about the viewer request beside the request itself, which WAF
/// reports or inspects: the id the edge gave it, the distribution that took it, the scheme
/// the viewer dialled and the TLS fingerprints of its handshake.
///
/// The id is the one the edge stamped on this exchange (`X-Amz-Cf-Id`, "identifies the
/// request that you're interested in"), which is what a record of the request reports as
/// its `requestId`: the service that TOOK the request is what gives it an id, and the id
/// this one gives it is the one its own logs and the viewer's own answer carry, so a WAF
/// record and an edge log of one request name the same request.
///
/// The distribution is what a record of the request reports as its `httpSourceId` ("the
/// identifier of the Amazon Web Services resource associated with the web ACL (for example,
/// CloudFront distribution ID)"): a distribution names its web ACL in its own configuration,
/// so there is no association ARN for WAF to read the resource off and this service states
/// it.
///
/// The scheme is the one the forwarded leg was addressed with — this one address serves both
/// halves, and the front door states which the viewer dialled in the target it forwards
/// (`crate::state::edge_endpoint`). The fingerprints are the ones that address computed from
/// the hello it terminated; a viewer that reached this plane any other way — the emulator's
/// own endpoint, where the core terminates the handshake — carries none, and a web ACL's
/// `FallbackBehavior` is then what decides a statement over them.
fn viewer_context(
    req: &RtRequest,
    distribution_id: &str,
    request_id: &str,
) -> waf_edge::ViewerContext {
    let header = |name: &str| {
        req.headers()
            .get(name)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    waf_edge::ViewerContext {
        request_id: Some(request_id.to_string()).filter(|id| !id.is_empty()),
        source_id: Some(distribution_id.to_string()).filter(|id| !id.is_empty()),
        // The ONE reading of the scheme a viewer dialled this plane over
        // (`super::edge::generated_headers::viewer_scheme`), which is also what the header
        // the edge generates for the origin carries: a request is one scheme's whichever
        // asks.
        scheme: Some(super::edge::generated_headers::viewer_scheme(req.uri()).to_string()),
        ja3_fingerprint: header(VIEWER_JA3_FINGERPRINT),
        ja4_fingerprint: header(VIEWER_JA4_FINGERPRINT),
    }
}

/// The header the host a request was ADDRESSED to travels in (RFC 9110 section 7.2).
const HOST_HEADER: &str = "host";

/// The reserved name this emulator's own edge leg carries the viewer's `Origin` under, and
/// the name the VIEWER sent it under ([`viewer_headers`]).
const VIEWER_ORIGIN_HEADER: &str = super::edge::response_headers::VIEWER_ORIGIN;
const ORIGIN_HEADER: &str = "origin";

/// Whether a web ACL `web_acl_arn` names may be put in front of a CloudFront resource:
/// whether WAF really holds one under that ARN, and whether it is one of the namespace
/// CloudFront is protected by ([`crate::state::associable_web_acl_arn`]).
///
/// What an ASSOCIATION resolves before it writes anything. A web ACL is a WAF resource, so
/// whether the account HAS the one a request names is a question only WAF can answer, and
/// CloudFront asks it: "specify a web ACL that was previously validated" is what it tells a
/// caller that named one it could not resolve. A value that is no WAFv2 web ACL ARN of the
/// global namespace — another resource kind, the regional namespace, a WAF Classic
/// identifier, a string that is no ARN at all — names no web ACL to resolve and so resolves
/// to nothing here too.
///
/// `false` as well when the WAFv2 store cannot be reached at all: a web ACL whose existence
/// nothing can confirm is not one the account previously validated.
///
/// Call it with NO lock of this service's store held: it locks the wafv2 store, and that
/// service holds no record of this one, so the two are never held at the same time.
pub fn associable<Eng: Send + Sync + 'static>(engine: &Eng, web_acl_arn: &str) -> bool {
    if !crate::state::associable_web_acl_arn(web_acl_arn) {
        return false;
    }
    let Some(waf) = ::service_com_amazonaws_wafv2_awswaf_20190729::state::service_state(engine)
    else {
        return false;
    };
    let store = waf.lock();
    store.web_acl_by_arn(web_acl_arn).is_some()
}

/// The sentence CloudFront refuses a CONFIGURATION whose `WebACLId` names a WAFv2 web ACL
/// the requester cannot reach with: the whole text is fixed — it says the web ACL named is
/// not one this requester can use, and names neither the identifier submitted nor the reason
/// it did not resolve — so nothing of the request reaches it. Recorded behaviour.
///
/// It is the OTHER sentence of this one resolution: [`crate::state::INVALID_WEB_ACL_MESSAGE`]
/// is what an ASSOCIATION call is told, whose `WebACLArn` is the whole request, and this one
/// is what a write carrying a whole `DistributionConfig` is told about one member of it.
///
/// It answers a web ACL that did not RESOLVE. A value that resolves to nothing BECAUSE it
/// names the wrong namespace is answered by the sentence for that condition instead
/// ([`regional_web_acl_message`]), because the namespace is readable from the value itself.
pub const INACCESSIBLE_WEB_ACL_MESSAGE: &str = "Web ACL is not accessible by the requester.";

/// The fixed text CloudFront refuses a `WebACLId` naming a web ACL of the REGIONAL WAFv2
/// namespace with, ahead of the ARN the request wrote.
///
/// A distribution is protected by the web ACLs of ONE namespace — `Scope` `CLOUDFRONT` is the
/// one "for a global resource type, such as a Amazon CloudFront distribution" — so an ARN of
/// the regional namespace names a web ACL WAF would never enforce in front of a distribution,
/// whether or not the account holds it. That is a property of the VALUE, so the refusal names
/// the rule and echoes the ARN it was given: fixed text, then the ARN taken from the request.
/// Recorded behaviour.
pub const REGIONAL_WEB_ACL_MESSAGE: &str = "Only global scoped ARNs are supported ";

/// [`REGIONAL_WEB_ACL_MESSAGE`] followed by the refused ARN itself, which is the whole
/// sentence: the rule, and the value of the member a caller has to correct.
pub fn regional_web_acl_message(web_acl_arn: &str) -> String {
    format!("{REGIONAL_WEB_ACL_MESSAGE}{web_acl_arn}")
}

/// `Some(message)` when the `WebACLId` of `config` names a WAFv2 web ACL this account does
/// not hold for CloudFront, and `None` when it names one it does — or names no web ACL this
/// emulator can resolve at all.
///
/// A distribution reports the web ACL in front of it through this one member, so a
/// configuration naming one that resolves to nothing would report a protection that does not
/// exist. The web ACL is therefore a resource the write RESOLVES rather than a string it
/// stores, against the service that HOLDS web ACLs ([`associable`]) — which is the same
/// question, asked of the same records, that an association call resolves before it writes
/// the very same member.
///
/// Only a value that NAMES a WAFv2 resource is resolved: `WebACLId` carries either
/// generation — "to specify a web ACL created using the latest version of WAF, use the ACL
/// ARN … To specify a web ACL created using WAF Classic, use the ACL ID" — and a WAF Classic
/// identifier names a resource of a service this emulator holds no web ACL of, so it is
/// evidence of nothing and is stored as submitted. A configuration naming no web ACL at all
/// states the empty value, which names nothing to resolve.
///
/// Call it with NO lock of this service's store held, for the reason [`associable`] gives.
pub fn inaccessible_web_acl<Eng: Send + Sync + 'static>(
    engine: &Eng,
    config: &crate::ops::types::DistributionConfig,
) -> Option<String> {
    let web_acl_id = config.web_acl_id.as_deref().unwrap_or_default().trim();
    if !names_a_wafv2_resource(web_acl_id) || associable(engine, web_acl_id) {
        return None;
    }
    // WHY the value cannot be used decides the sentence. A web ACL of the regional namespace
    // is one WAF would never enforce in front of a distribution, and the namespace is carried
    // in the ARN itself ([`names_a_regional_web_acl`]), so the refusal states that rule and
    // echoes the ARN; everything else did not resolve, and the resolution reports no reason.
    if names_a_regional_web_acl(web_acl_id) {
        return Some(regional_web_acl_message(web_acl_id));
    }
    Some(INACCESSIBLE_WEB_ACL_MESSAGE.to_string())
}

/// Whether `web_acl_id` names a WAFv2 WEB ACL of the REGIONAL namespace.
///
/// The namespace and the resource kind are both carried in the ARN, and both are read by the
/// service that mints it (`…wafv2…::state::arn_scope`, `…::state::arn_resource_kind`), so this
/// service holds no second reading of a WAFv2 ARN. A value naming another WAFv2 resource kind,
/// or no WAFv2 resource at all, names no regional web ACL.
fn names_a_regional_web_acl(web_acl_id: &str) -> bool {
    use ::service_com_amazonaws_wafv2_awswaf_20190729::state as wafv2;
    wafv2::arn_scope(web_acl_id) == Some(wafv2::SCOPE_REGIONAL)
        && wafv2::arn_resource_kind(web_acl_id) == Some(wafv2::WEB_ACL_ARN_KIND)
}

/// Whether the web ACL a distribution tenant's `Customizations` names does NOT resolve, so
/// the customization is one CloudFront would not write.
///
/// `WebAclCustomization$Arn` is "the Amazon Resource Name (ARN) of the WAF web ACL" the
/// tenant is protected by, and the tenant REPORTS that ARN through the member it was written
/// to — so a customization naming a web ACL that resolves to nothing would tell a client
/// reading its posture back that the tenant is protected by something nothing holds. The web
/// ACL is therefore resolved on the way IN, against the service that HOLDS web ACLs and in
/// the one namespace CloudFront is protected by ([`associable`]): the same question, asked of
/// the same records, that `AssociateDistributionTenantWebACL` resolves before it writes the
/// very same member.
///
/// A customization that names no ARN at all resolves nothing: the member is optional, and
/// `disable` — the action that "won't have WAF web ACL protections and won't inherit from the
/// multi-tenant distribution" — names no web ACL to resolve.
///
/// Call it with NO lock of this service's store held, for the reason [`associable`] gives.
pub fn unresolvable_customization_web_acl<Eng: Send + Sync + 'static>(
    engine: &Eng,
    customizations: Option<&crate::ops::types::Customizations>,
) -> bool {
    let Some(web_acl_arn) = customizations
        .and_then(|customizations| customizations.web_acl.as_ref())
        .and_then(|web_acl| web_acl.arn.as_deref())
        .map(str::trim)
        .filter(|arn| !arn.is_empty())
    else {
        return false;
    };
    !associable(engine, web_acl_arn)
}

/// Whether `web_acl_id` names a WAFv2 resource at all, which is what makes it a value the
/// service that holds web ACLs can be asked about.
///
/// The ARN layout is read by the service that mints it
/// (`service_com_amazonaws_wafv2_awswaf_20190729::state::is_wafv2_resource_arn`), so this
/// service holds no second reading of a WAFv2 ARN.
fn names_a_wafv2_resource(web_acl_id: &str) -> bool {
    ::service_com_amazonaws_wafv2_awswaf_20190729::state::is_wafv2_resource_arn(web_acl_id)
}

/// Whether `web_acl_id` names a WAFv2 web ACL by its ARN.
///
/// `WebACLId` carries either form — "to specify a web ACL created using the latest version
/// of WAF, use the ACL ARN … to specify a web ACL created using WAF Classic, use the ACL
/// ID" — and the two are told apart by the shape the value takes: an ARN begins with the
/// `arn:` prefix every Amazon Resource Name does, and a WAF Classic id does not. A
/// configuration that names none states the empty string, which names nothing.
fn names_a_web_acl_arn(web_acl_id: &str) -> bool {
    web_acl_id.starts_with("arn:")
}
