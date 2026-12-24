Issue-Severity: MEDIUM
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2

# apigateway GetApis serializes items createdDate with microsecond precision

> _Note: the report body for this issue was no longer present in the checkout when it was
> worked (the pointer resolved to no file in any issue directory), so no trace, step, corpus
> or replay key is recorded here — only fields that could be read from the pointer itself are
> kept. This record states what was verified in the code base instead of restating a body that
> could not be read._

## Operation
GetApis

## Description
Cause 1 of 1: `GetApis` was reported to render `$.items[*].createdDate` with sub-millisecond
(microsecond) fractional seconds instead of AWS's three digits.

AWS: `GetApisResponse$Items` (jsonName `items`) targets `__listOfApi`, and
`com.amazonaws.apigatewayv2#Api$CreatedDate` (jsonName `createdDate`) targets
`com.amazonaws.apigatewayv2#__timestampIso8601`, which carries `@timestampFormat("date-time")`
(`smithy_query(query="shape", shape="DomainNameConfiguration,__timestampIso8601")` reports
`"timestampFormat": "date-time"` on the target and repeats it on the member). On this service's
restJson1 wire that member is an RFC 3339 / ISO-8601 UTC instant stated to the millisecond —
the template `YYYY-MM-DDTHH:MM:SS.mmmZ`, exactly three fractional-second digits and a literal
`Z`. The instant itself is a per-run value; the width is the requirement.

## Resolution
Already served correctly by the code base; nothing in the emulator had to change.

The width is applied where a `date-time` member is written, not in the `GetApis` handler:
`Api` (the element of `items`) takes its schema and codec from `apigwv2_schema_and_codec!`
with `CreatedDate` declared as the `date_time` member kind
(`services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/ops/types/get_apis_types.rs`),
and that kind's write arm in
`services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/ops/types/date_time_wire.rs`
renders the instant through `service_common::date_time_json` at
`FractionalSeconds::Milliseconds` — the tree's one millisecond-wide rendering, which truncates
to the millisecond and zero-pads to three digits — and attaches
`@timestampFormat("date-time")` to the member schema the JSON codec reads, so the member can
never fall back to the protocol-default epoch number either.

Two sibling reports of the same cause are resolved under `issues/things-that-now-work/`:
`20261212T212600Z-apigateway-getapis-items-createddate-rendered-with-microsecond-fractional.md`
and
`20261213T014840Z-apigateway-getapis-items-createddate-carries-microsecond-precision-instead.md`.

## Evidence
The rule is pinned by tests that already ship in the owning crate, which pass on this branch:

* `tests/all/listed_api_created_date_wire_form.rs` drives the signed HTTP path and asserts the
  `YYYY-MM-DDTHH:MM:SS.mmmZ` template on every `GetApis` item, against the per-api `GetApi`
  read and against the answer the mint itself gave, across apis minted by `CreateApi` and by
  `ImportApi`, both protocol types, requests with and without the optional members, and the
  unpaged listing as well as the chains at `maxResults` 1 and 2 — plus that a patched and a
  re-imported api still list the creation instant. `cargo test -p
  service-com-amazonaws-apigatewayv2-apigatewayv2 --test all listed_api_created_date_wire_form`
  reports 2 passed, 0 failed.
* `tests/all/iso8601_timestamp_members.rs` renders chosen instants through the codec a response
  is serialized by and pins the width digit for digit on the `GetApis` page element among
  others: an instant on the second closes `.000Z`, a sub-millisecond remainder is dropped, and
  the largest and smallest fractions, the epoch and an instant before it all state three
  digits.
* `tests/all/date_time_schema_coverage.rs` derives the set of shapes the rule reaches from the
  shipped model, by walking every operation's output closure, and fails if one of them is not
  among the shapes a case asserts the format on — so no response-carried `date-time` member of
  this service is left to the protocol default.
