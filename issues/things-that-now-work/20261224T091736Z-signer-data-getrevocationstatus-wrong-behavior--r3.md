Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: 67aaa5787a5ff915e13986bb1512cdd22f51ff4f

# A claimed GET /revocations that omits a required parameter is answered 501 NotImplemented when any query value contains "://", because the refusal seam reads the path with a string reader the claim does not use

_Filed: 2026-12-24T09:17:36Z_
_Operation: GetRevocationStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `67aaa5787a5ff915e13986bb1512cdd22f51ff4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate claims a request by the PATH of the parsed URI (`claims_modeled_http_route` -> `parts.uri.path()`), but words the refusal such a request earns by re-deriving the path from the runtime-API request's URI *string* (`addresses_modeled_http_route` -> `uri_path(req.uri())`). `uri_path` locates the authority by the FIRST `"://"` anywhere in the string. For an origin-form URI — the form the wire carries and the form the server hands on — a query VALUE containing `"://"` is mistaken for a scheme delimiter, so the reader returns a path that is not the request's path at all.

Concretely, for `GET /revocations?platformId=...&profileVersionArn=https://example.com/signing-profiles/p/v1&jobArn=...&certificateHashes=...` (origin form, `signatureTimestamp` omitted):

- `can_handle` reads `parts.uri.path()` = `/revocations` and CLAIMS the request.
- The framework's route lookup withholds the only route this model binds, because a `@required` `@httpQuery` member is absent.
- `Service::override_routing_error` asks `missing_required_query_parameters(req)`, whose first act is `addresses_modeled_http_route(req, GET_REVOCATION_STATUS_INPUT_SCHEMA)`. `uri_path("/revocations?...profileVersionArn=https://example.com/signing-profiles/p/v1...")` finds `"://"` inside the VALUE, takes `example.com/signing-profiles/p/v1` as the authority, and returns `/signing-profiles/p/v1` — not `/revocations`. The route check fails, the function returns `None`, and the seam returns `None`.
- With no refusal worded, the protocol default answers — which this file itself says is `501 NotImplemented`, "claiming nobody implemented the operation when what actually happened is that the request left a required parameter out".

So for this input the endpoint answers 501 instead of the 400 `ValidationException` naming the absent member, which is precisely the outcome three comments in this crate say cannot happen for a claimed request on this route. The value that triggers it is input the model admits: `Arn` carries `@length(20, 2048)` and no `@pattern`, and a `CertificateHash` entry carries `@length(1, 2048)` and no pattern, so `https://...` is a value the boundary walk would have admitted and the handler would have refused for its own reason. `:` and `/` are legal unencoded in a query string, so a client need not percent-encode them.

The crate's own unit table cannot see this: every row builds an ABSOLUTE-form URI (`https://{ENDPOINT_PREFIX}...{path_and_query}`), where the scheme's own `"://"` is found first and the path is read correctly. Production and the real listener hand the service the origin-form URI.

## Evidence

The rule this crate states, in the seam that is supposed to prevent the 501 — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:239-252`:
```
        // The router calls this when a request reached this service but named no
        // modeled operation. This service models exactly ONE operation, and every one
        // of its five input members is `@required` + `@httpQuery`, so the REST
        // router's required-binding check rejects the only route it has whenever one
        // of those query parameters is absent — and the protocol default would then
        // answer 501 `NotImplemented`, claiming nobody implemented the operation when
        // what actually happened is that the request left a required parameter out.
        ...
        let missing = missing_required_query_parameters(req)?;
```

The claim that the two readers cannot disagree — `src/service.rs:468-478`:
```
    // WHICH route `req` targets is asked of the MODEL, through the same shared reader of
    // this operation's `@http` binding that the claim is stated with
    // ([`Service::can_handle`]) — so the request this service CLAIMED on its one route is
    // exactly the request this function words a refusal for, and no method and no path
    // literal is written out in this crate.
    if !service_common::addresses_modeled_http_route(
        req,
        crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA,
    ) {
        return None;
    }
```
and the suite's own statement of the same rule — `src/service.rs:706-710`:
```
    /// And the refusal this service words for a request that reached it but routed nowhere
    /// is offered for exactly the request lines the claim above covers: the one route's
    /// method and path, whatever its query string, and no other request line — so a
    /// claimed request is never answered "nobody implemented this" and an unclaimed one is
    /// never worded here.
```

But the two readers extract the path DIFFERENTLY. The claim uses the parsed URI — `services/common/src/lib.rs:2074-2083`:
```
pub fn claims_modeled_http_route(
    parts: &http::request::Parts,
    route_keys: &[&str],
    input_schemas: &[&aws_smithy_schema::Schema],
) -> bool {
    routes_to_any(parts, route_keys)
        && input_schemas.iter().any(|input_schema| {
            addresses_http_route(parts.method.as_str(), parts.uri.path(), input_schema)
        })
}
```
while the refusal uses a hand-rolled string reader — `services/common/src/lib.rs:2045-2050`:
```
pub fn addresses_modeled_http_route(
    req: &RuntimeApiRequest,
    input_schema: &aws_smithy_schema::Schema,
) -> bool {
    addresses_http_route(req.method(), uri_path(req.uri()), input_schema)
}
```
whose authority scan matches `"://"` ANYWHERE in the string — `services/common/src/lib.rs:2001-2016`:
```
pub fn uri_path(uri: &str) -> &str {
    let after_authority = match uri.find("://") {
        None => uri,
        Some(scheme_end) => {
            let authority = &uri[scheme_end + 3..];
            match authority.find('/') {
                Some(path_start) => &authority[path_start..],
                None => "/",
            }
        }
    };
    after_authority
        .split(['?', '#'])
        .next()
        .unwrap_or(after_authority)
}
```
For `uri = "/revocations?profileVersionArn=https://example.com/signing-profiles/p/v1"` this returns `"/signing-profiles/p/v1"`.

The request really does arrive in origin form. The listener rebuilds the request with the URI as the wire carried it — `vendor/server/src/listeners.rs:581-582`:
```
        let mut builder =
            http::Request::builder().method(parts.method.clone()).uri(parts.uri.clone());
```
and the router stringifies that same URI for the runtime-API request the seams see — `vendor/smithy-server-runtime/src/multi_service_router.rs:573-576`:
```
fn runtime_api_request_from_parts(parts: &http::request::Parts, body: Vec<u8>) -> RtRequest {
    let mut req = RtRequest::new(aws_smithy_types::body::SdkBody::from(body));
    let uri_str = parts.uri.to_string();
    req.set_uri(uri_str.as_str()).expect("valid URI");
```

The model admits the triggering value — `smithy_query(query="closure", operation="GetRevocationStatus")`: `"profileVersionArn": {"target": "Arn", "httpQuery": "profileVersionArn", "required": true, "length": {"min": 20, "max": 2048}}` and `"CertificateHash": {"type": "string", "length": {"min": 1, "max": 2048}}` — neither carries a `@pattern`.

Test coverage: none for origin form. Every row of `the_absent_parameter_refusal_covers_the_same_route_as_the_claim` builds an absolute-form URI, where the scheme's own `"://"` is found first — `src/service.rs:774-776`:
```
            request
                .set_uri(format!("https://{ENDPOINT_PREFIX}.{REGION}.amazonaws.com{path_and_query}").as_str())
                .expect("a URI the runtime API accepts");
```
and the integration suite does the same — `tests/all/revocation_status.rs:448`: `let mut uri = format!("https://data-signer.{REGION}.amazonaws.com/revocations");`. No test sends an origin-form URI, and none puts `"://"` in a query value.

## Steps to Reproduce

1. Build a `GET /revocations` request in ORIGIN form (the form a client puts on the wire and the form `vendor/server/src/listeners.rs:582` hands on): path and query only, no scheme or authority, with the `Host` header `data-signer.us-east-1.amazonaws.com` (or a SigV4 scope naming `data-signer`), so `can_handle` claims it.
2. Give it four of the five required query parameters — omit `signatureTimestamp` — and set `profileVersionArn=https://example.com/signing-profiles/p/v1` (38 characters, inside the model's `@length(20, 2048)` on `Arn`, which declares no `@pattern`), leaving `:` and `/` unencoded as a query string permits.
3. Dispatch it. `can_handle` reads `parts.uri.path()` = `/revocations` (`services/common/src/lib.rs:2081`) and claims the request; the REST route lookup withholds the route because `signatureTimestamp` is absent.
4. `Service::override_routing_error` (`src/service.rs:252`) calls `missing_required_query_parameters`, whose `addresses_modeled_http_route` check (`src/service.rs:473-478`) resolves the path through `uri_path` (`services/common/src/lib.rs:2001-2016`): the first `"://"` is the one inside the `profileVersionArn` VALUE, so the path reads `/signing-profiles/p/v1`, the check fails, and the function returns `None`.
5. Observe the answer: with no refusal worded the protocol default answers `501 NotImplemented` — the very outcome `src/service.rs:243-245` says must not happen — instead of the `400 ValidationException` naming `signatureTimestamp` that `src/service.rs:706-710` promises for "the one route's method and path, whatever its query string".
6. Re-send the identical request in absolute form (`https://data-signer.us-east-1.amazonaws.com/revocations?...`), the only form the suite exercises (`src/service.rs:775`, `tests/all/revocation_status.rs:448`): the scheme's own `"://"` is found first, the path reads `/revocations`, and the same request is answered 400 naming the absent member — so the answer depends on the URI form rather than on the request.
