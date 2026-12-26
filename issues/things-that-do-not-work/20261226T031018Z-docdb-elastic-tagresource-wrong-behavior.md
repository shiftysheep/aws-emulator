Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# The tagging-surface media-type test is a path PREFIX match, although its own doc says a path the router cannot resolve to a tagging operation is not that surface

_Filed: 2026-12-26T03:10:18Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`json_media_type::addresses_tagging_surface` decides whether a response is announced with the generic `application/json` (the ARN-addressed tagging surface) or with the media type negotiated from the request. Its doc states the rule it implements as route-equivalence with the framework's REST router: "a path the router does not resolve to a tagging operation is not this surface, so the two cannot disagree about one request."

The body is `request_path(req.uri()).starts_with("/tags/")` — a prefix test, which accepts any number of extra path segments. All three tagging operations are bound to `/tags/{resourceArn}`, a single non-greedy `@httpLabel` segment, so a request to `/tags/a/b` resolves to no operation at all; the response is the framework routing failure rendered through `ErrorTypeHeaderDefinition::routing_error_response`, which calls `announced(..)` with this same predicate. For such a request the predicate answers "tagging surface" and the refusal is announced `application/json`, where the identical refusal on any other unroutable path (`/clusters/a/b`) is announced with the media type the request named. That is exactly the disagreement the doc says cannot happen.

The module goes out of its way to be model-derived rather than name-based ("not a list of operation names that a renamed or added tagging operation would leave stale"), so the predicate being wider than the route it claims to mirror undercuts the one property it was written for. Every routable path — the only ones the suites exercise — is unaffected, which is why no test catches it.

## Evidence

The claim and the body that is wider than it, in one function — `src/service/json_media_type.rs:76-86`:
```
/// Whether `req` addresses the ARN-addressed tagging surface — the route all three tagging
/// operations share, read off the request rather than off the operation that serves it, so
/// a response no operation produced (a refusal raised before dispatch) is announced the
/// same way as one an operation answered.
///
/// The literal segment is compared exactly, as the framework's REST router compares the
/// literal segments of a modelled URI: a path the router does not resolve to a tagging
/// operation is not this surface, so the two cannot disagree about one request.
fn addresses_tagging_surface(req: &RtRequest) -> bool {
    ::service_common::request_path(req.uri()).starts_with(TAGGING_PATH_PREFIX)
}
```

The prefix it matches — `src/service/json_media_type.rs:70-74`:
```
/// The path the ARN-addressed tagging operations are bound under, with the `/` that
/// separates it from the `@httpLabel` carrying the ARN: all three of them are
/// `/tags/{resourceArn}` and nothing else of this service is bound under `/tags`
/// (`smithy_query(query="digest")`).
const TAGGING_PATH_PREFIX: &str = "/tags/";
```

The modelled routes are a SINGLE non-greedy label segment, so `/tags/a/b` resolves to none of them — `smithy_query(query="operation", operation="TagResource,UntagResource")`:
- `TagResource`: `"http": {"uri": "/tags/{resourceArn}", "method": "POST", ...}`
- `UntagResource`: `"http": {"uri": "/tags/{resourceArn}", "method": "DELETE", ...}`

`request_path` performs no segment counting — `services/common/src/lib.rs:2268-2277`:
```
pub fn request_path(uri: &str) -> &str {
    let path = uri.split('?').next().unwrap_or_default();
    ...
}
```

The predicate is what decides the announced media type for a response NO operation produced — `src/service/json_media_type.rs:111-114`:
```
pub fn announced_media_type(req: &RtRequest) -> String {
    if addresses_tagging_surface(req) {
        return GENERIC_JSON_MEDIA_TYPE.to_string();
    }
```
reached from `src/service/error_type_locator.rs:159-161`:
```
    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        announced(self.0.routing_error_response(req), req)
    }
```

Existing coverage drives only ROUTABLE paths, so the widened predicate is invisible to it: `tests/all/response_media_type.rs:793-812` builds every tagging row as `format!("/tags/{}", label(arn))` — one label segment — and the suite has no row for an unroutable path under `/tags`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/service/json_media_type.rs` and read lines 81-83: the doc states that a path the REST router does not resolve to a tagging operation is not this surface.
2. Read line 85 directly under it: the test is `starts_with("/tags/")`, which accepts any extra path segments.
3. Run `smithy_query(query="operation", operation="TagResource,UntagResource")`: both are bound to `/tags/{resourceArn}`, one non-greedy `@httpLabel` segment, so `/tags/a/b` resolves to no modelled operation.
4. Send `POST /tags/a/b` with `content-type: application/x-amz-json-1.1`: the routing failure is announced `application/json` (the tagging-surface branch), while the same unroutable request under any other prefix — e.g. `POST /clusters/a/b` — is announced with the media type the request named.
5. Compare `tests/all/response_media_type.rs:793-812`: every tagging row is built with a single label segment, so no test exercises the widened prefix.
