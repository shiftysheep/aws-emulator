// SPDX-License-Identifier: CC0-1.0

//! What a METHOD's own `authorizationType` makes of one invoke: which authorizer decides the
//! call, what an admitted call publishes to the integration, and which gateway response a
//! refused one is answered through.

use super::*;

/// The claims a VERIFIED token publishes to the integration: one entry per claim, keyed by its
/// name.
///
/// A string claim is its own text. Every other JSON value is rendered as the compact JSON it is
/// — a number and a boolean as the scalar they are, a list (`cognito:groups`) as the array — so
/// what the integration sees is what the token carries rather than a lossy flattening of it.
///
/// One rendering for every authorization of this plane that verifies a token itself: the
/// user-pool authorizer ([`cognito_user_pools`]) and the native JWT one ([`jwt_authorizer`])
/// publish one token's claim set the same way, under the `$context` member path a mapping
/// template reads a claim by ([`AUTHORIZER_CLAIMS_MEMBER`]).
pub(super) fn published_claims(
    token: &::service_common::jwt::CompactJws,
) -> BTreeMap<String, String> {
    token
        .claims
        .iter()
        .map(|(name, value)| {
            let rendered = match value {
                ::serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            (name.clone(), rendered)
        })
        .collect()
}

/// The `$context` members an authorization publishes a verified token's claims under: each
/// claim of [`published_claims`] below the member path a mapping template reads it by.
fn published_context(claims: BTreeMap<String, String>) -> BTreeMap<String, String> {
    claims
        .into_iter()
        .map(|(claim, value)| (format!("{AUTHORIZER_CLAIMS_MEMBER}.{claim}"), value))
        .collect()
}

/// What the method's `authorizationType` makes of this request: the claims the authorizer
/// publishes to the integration, or the refusal the request earns.
///
/// `NONE` admits every request and publishes nothing. `AWS_IAM` needs a SigV4 credential, so
/// only its PRESENCE is read here; whether that credential AUTHENTICATES — the access key id
/// naming a credential this emulator holds and the signature matching its secret — is
/// [`sigv4_authentication`]'s decision, and WHETHER the principal it speaks for may invoke
/// the method is [`execute_api_authorization`]'s, both applied by [`serving`] once the method
/// is known.
///
/// An `Authorizer`-backed type is read in two steps. The part settled before the authorizer
/// is called at all is the identity source: a source the request does not carry is `401`
/// without the authorizer running (`Authorizer$identitySource`). Then the DECISION:
///
/// * `COGNITO_USER_POOLS` is decided in full, because it is a function of the token, of the
///   pools the authorizer's `providerARNs` name and of the method's own
///   `authorizationScopes` — all of which are records this emulator holds
///   ([`cognito_user_pools`]) — and the claims of an accepted token are what the
///   integration sees as `$context.authorizer.claims`; a token it does not accept earns the
///   refusal of the CLASS that failure belongs to ([`cognito_refusal`]);
/// * `JWT` is decided in full too, because it is a function of the token and of the authorizer's
///   own `jwtConfiguration` — the issuers it trusts, the algorithms it accepts, the audiences
///   each issuer issues tokens for and the claim rules it declares ([`jwt_authorizer`]) — and
///   the claims of an accepted token are likewise what the integration sees; a token it does
///   not accept earns the refusal of the CLASS that failure belongs to ([`jwt_refusal`]);
/// * `CUSTOM` is a Lambda function's RETURN VALUE ([`custom_authorizer`]): the result the
///   stage is already holding for this identity decides the call, and otherwise the function
///   has to be asked — which is a call this cannot make, so it answers
///   [`Authorized::Pending`] and [`serving`] asks before deciding.
///
/// The api's own RESOURCE policy is a separate decision, taken on every request whatever the
/// authorization type — [`super::resource_policy`], applied by [`serving`] straight after
/// this.
pub(super) fn authorization_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    api: &RestApiEntry,
    authorizers: &BTreeMap<String, crate::state::AuthorizerEntry>,
    method: Option<&MethodEntry>,
    authorization_type: &str,
    req: &RtRequest,
    custom: CustomAuthorization<'_>,
) -> Authorized {
    if authorization_type == AUTHORIZATION_NONE {
        return Authorized::Published(Publication::default());
    }
    if authorization_type == AUTHORIZATION_AWS_IAM {
        return if carries_sigv4_credential(req) {
            Authorized::Published(Publication::default())
        } else {
            Authorized::Refused(MISSING_AUTHENTICATION_CREDENTIAL)
        };
    }
    if !AUTHORIZATION_BY_AUTHORIZER.contains(&authorization_type) {
        // A value outside the documented set is a method this emulator cannot authorize.
        return Authorized::Refused(API_CONFIGURATION_ERROR);
    }
    // A method whose `authorizerId` names no authorizer of the collection the call is
    // authorized against cannot authorize the call at all, which is a configuration the stage
    // cannot serve. The collection is the caller's: the DEPLOYMENT's authorizers for a call
    // this plane serves, so a stage keeps authorizing by the declaration it was deployed with.
    let Some(authorizer) = method
        .and_then(|method| method.authorizer_id.as_deref())
        .and_then(|id| authorizers.get(id))
    else {
        return Authorized::Refused(API_CONFIGURATION_ERROR);
    };
    // The value the authorizer EXTRACTS from the request, which is what it then evaluates:
    // the first identity source that names a part of the request, in the order the authorizer
    // declares them, with every one of them keying the result the stage holds. The
    // declaration is read by the one reader of it ([`identity_source`]), so a request to this
    // stage and a SIMULATED request are asked about the same sources.
    let presented = match identity_source::presented(
        authorizer.identity_source.as_deref(),
        |header| {
            req.headers()
                .get(header.to_ascii_lowercase())
                .map(str::to_string)
        },
        |parameter| {
            query_of(req.uri()).split('&').find_map(|pair| {
                pair.split_once('=')
                    .filter(|(key, value)| *key == parameter && !value.is_empty())
                    .map(|(_, value)| value.to_string())
            })
        },
    ) {
        Ok(presented) => presented,
        // Each identity source the authorizer declares must be PRESENT, or the authorizer is
        // not called at all: a request carrying none of them authorized nobody.
        Err(_absent) => return Authorized::Refused(UNAUTHORIZED),
    };
    let identity_values = presented.values;
    let presented = presented.first;
    if authorization_type == AUTHORIZATION_COGNITO_USER_POOLS
        && authorizer.r#type == crate::ops::create_authorizer::AUTHORIZER_TYPE_COGNITO_USER_POOLS
    {
        // No value extracted at all is an authorizer that was not called: the identity source
        // it declares is one this emulator could not read, or it declares none.
        let Some(presented) = presented else {
            return Authorized::Refused(UNAUTHORIZED);
        };
        return match cognito_user_pools::evaluate(
            engine,
            authorizer,
            // The METHOD's own `authorizationScopes`, which "are used with a
            // `COGNITO_USER_POOLS` authorizer to authorize the method invocation"
            // (`Method$authorizationScopes`) — read off the live method, since
            // `Deployment$apiSummary`'s `MethodSnapshot` models them not at all.
            method.map_or(&[][..], |method| method.authorization_scopes.as_slice()),
            &presented,
            SystemTime::now(),
        ) {
            // The claims of an accepted token, each under the `$context` member path a
            // mapping template reads one by.
            cognito_user_pools::Decision::Authorized(authorized) => Authorized::Published(
                Publication::of_context(published_context(authorized.claims)),
            ),
            cognito_user_pools::Decision::Refused(refusal, reason) => {
                tracing::warn!(
                    authorizer = %authorizer.name,
                    %reason,
                    "refusing an invoke: the user-pool authorizer does not accept the presented \
                     token"
                );
                Authorized::Refused(cognito_refusal(refusal))
            }
        };
    }
    // A `JWT` authorizer: the decision is a function of the presented token and of the
    // declaration the authorizer carries ([`jwt_authorizer`]). A method of this authorization
    // type names such an authorizer — nothing else verifies a token against trusted issuers —
    // so one naming an authorizer of another type is a configuration the stage cannot serve,
    // as a method naming no authorizer at all is above.
    if authorization_type == AUTHORIZATION_JWT {
        let configuration = authorizer
            .jwt_configuration
            .as_ref()
            .filter(|_| authorizer.r#type == crate::ops::create_authorizer::AUTHORIZER_TYPE_JWT);
        let Some(configuration) = configuration else {
            return Authorized::Refused(API_CONFIGURATION_ERROR);
        };
        // No value extracted at all is an authorizer that was not called: the request carried
        // nothing at the single request-header mapping expression such an authorizer reads its
        // token from (`Authorizer$identitySource`).
        let Some(presented) = presented else {
            return Authorized::Refused(UNAUTHORIZED);
        };
        return match jwt_authorizer::evaluate(engine, configuration, &presented, SystemTime::now())
        {
            jwt_authorizer::Decision::Authorized(claims) => {
                Authorized::Published(Publication::of_context(published_context(claims)))
            }
            jwt_authorizer::Decision::Refused(refusal, reason) => {
                tracing::warn!(
                    authorizer = %authorizer.name,
                    %reason,
                    "refusing an invoke: the JWT authorizer does not accept the presented token"
                );
                Authorized::Refused(jwt_refusal(refusal))
            }
        };
    }
    // A `CUSTOM` authorizer of either Lambda type: the decision is its function's return
    // value. A `TOKEN` authorizer carries no request beyond its token, so a call presenting
    // none was not authorized at all; a `REQUEST` authorizer declaring no identity source is
    // called for every request, which is what makes its caching turn off
    // (`crate::ops::create_authorizer` holds that rule).
    let token = authorizer.r#type == crate::ops::create_authorizer::AUTHORIZER_TYPE_TOKEN;
    if token && presented.is_none() {
        return Authorized::Refused(UNAUTHORIZED);
    }
    // ... and the token a `TOKEN` authorizer was presented has to satisfy the authorizer's own
    // `identityValidationExpression` before the function is asked anything at all, which is
    // the one reading of that member ([`custom_authorizer::unvalidated_token`]).
    if token {
        if let Some(reason) = custom_authorizer::unvalidated_token(
            authorizer,
            presented.as_deref().unwrap_or_default(),
        ) {
            tracing::warn!(authorizer = %authorizer.name, %reason, "refusing an invoke");
            return Authorized::Refused(UNAUTHORIZED);
        }
    }
    // Where this stage holds a result for this identity, which is both where one is looked
    // for and where the one the caller obtains is stored.
    let cache_key = authorizer_cache_key(authorizer, &identity_values);
    // What the authorizer returned for THIS identity, from the stage or from the invocation
    // the caller has just made on this module's behalf.
    let held = match custom.decided {
        Some(CustomDecision::Returned(held)) => Cow::Borrowed(held),
        // The function was asked and produced no result: the request is answered through the
        // gateway response that outcome earns, never by guessing at a decision.
        Some(CustomDecision::Unobtained(refusal)) => return Authorized::Refused(refusal.clone()),
        None => match cache_key
            .as_deref()
            .and_then(|key| custom.stage.cached_authorizer_result(key))
        {
            Some(held) => Cow::Borrowed(held),
            // Nothing held for this identity: the function has to be asked, which the caller
            // does off the store lock before deciding this request.
            None => {
                let event = if token {
                    custom_authorizer::token_event(
                        presented.as_deref().unwrap_or_default(),
                        custom.method_arn,
                    )
                } else {
                    lambda_proxy::request_authorizer_event(custom.call, custom.method_arn)
                };
                return Authorized::Pending(Box::new(custom_authorizer::Pending {
                    api_id: api.id.clone(),
                    stage: custom.stage.stage_name.clone(),
                    region: api.arn_region().to_string(),
                    authorizer_name: authorizer.name.clone(),
                    authorizer_uri: authorizer.authorizer_uri.clone().unwrap_or_default(),
                    authorizer_arn: authorizer_arn(api, &authorizer.id),
                    authorizer_credentials: authorizer.authorizer_credentials.clone(),
                    event,
                    // The trace context this stage propagates onto the authorizer's own
                    // invocation: the SAME chain and decision the integration's call carries
                    // ([`trace_context`]), decided once for this request when the method
                    // request was built, under the stage's own span — an authorizer's function
                    // is called by the stage itself rather than through the integration's
                    // call out.
                    trace_header: custom.call.trace.authorizer_header.clone(),
                    cache_key,
                    ttl: authorizer_result_ttl(authorizer),
                }));
            }
        },
    };
    match custom_authorizer::decided(&held, custom.method_arn) {
        // The key the authorizer identified this caller's usage by travels with what it
        // published: whether it decides anything is the API's own `apiKeySource`, read where
        // a key-required method is admitted ([`api_key_admission`]).
        custom_authorizer::Judged::Published(published) => Authorized::Published(Publication {
            context: published,
            usage_identifier_key: held.usage_identifier_key.clone(),
        }),
        custom_authorizer::Judged::Refused(sentence) => {
            tracing::warn!(
                authorizer = %authorizer.name,
                kind = %authorizer.r#type,
                "refusing an invoke: the authorizer's policy does not allow this method"
            );
            Authorized::Refused(access_denied(sentence))
        }
    }
}

/// The gateway response a `JWT` authorizer's refusal of a presented token is answered through —
/// the class of the failure ([`jwt_authorizer::Refusal`]) decides it.
///
/// A value that authenticated nobody is answered through [`UNAUTHORIZED`], the `401` of every
/// request this plane could place no credential for, and a token whose own `exp` has elapsed
/// carries the sentence this endpoint words an expired token with at that same `401`
/// ([`EXPIRED_IDENTITY_TOKEN`]) — both the classes the user-pool authorizer's refusals of a
/// token fall into as well ([`cognito_refusal`]), because they are readings of the TOKEN.
///
/// A token that DID authenticate and fails one of the issuer's claim rules is the other half:
/// the caller is identified and this call is not one its token allows, which is the `403` of the
/// `ACCESS_DENIED` gateway response carrying that response type's own default body
/// ([`ACCESS_DENIED`]) — as is a value claiming a TRUSTED issuer that the issuer never signed,
/// the same class the user-pool authorizer places such a value in. No authorization DOCUMENT was
/// evaluated for either — a JWT authorizer returns none — so there is no evaluation outcome to
/// word, and a developer's customization of that response type reaches both.
fn jwt_refusal(refusal: jwt_authorizer::Refusal) -> GatewayRefusal {
    match refusal {
        jwt_authorizer::Refusal::Unauthorized => UNAUTHORIZED,
        jwt_authorizer::Refusal::Expired => EXPIRED_IDENTITY_TOKEN,
        jwt_authorizer::Refusal::Unverified | jwt_authorizer::Refusal::ClaimRuleUnmet => {
            ACCESS_DENIED
        }
    }
}
