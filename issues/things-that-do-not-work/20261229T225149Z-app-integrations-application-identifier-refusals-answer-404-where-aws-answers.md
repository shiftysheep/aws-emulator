Issue-Source: trace-sweep-divergence
Issue-Trace: appintegrations-application-identifier-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appintegrations-application-identifier-bounds
Issue-Shape-Id: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Key: app-integrations|ListApplicationAssociations|4xx->4xx|$.message
Issue-Key: app-integrations|ListApplicationAssociations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: app-integrations|ListApplicationAssociations|4xx->4xx|status
Issue-Key: app-integrations|ListApplicationAssociations|2xx->4xx|$.ApplicationAssociations
Issue-Key: app-integrations|ListApplicationAssociations|2xx->4xx|status
Issue-Key: app-integrations|DeleteApplication|4xx->4xx|$.message
Issue-Key: app-integrations|DeleteApplication|4xx->4xx|$.Message
Issue-Key: app-integrations|DeleteApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: app-integrations|DeleteApplication|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Trace-Services: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# Application identifier refusals answer 404 where AWS answers 414, 400 or an empty 200

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationAssociations

## Description
Replay of the wire fixture `appintegrations-application-identifier-bounds` shows that every refusal this crate makes on the `ArnOrUUID` path label of an application operation collapses into the same answer — HTTP 404 `ResourceNotFoundException` "Could not find Application with identifier: <value>." — while AWS answers four different ways depending on WHERE the identifier fails (HTTP front end, ARN parse, modelled pattern, or no refusal at all). FOUR causes, all on the application identifier path.

Cause 1 of 4: a request URI longer than the front end's limit must be refused with HTTP 414 before routing (fixture appintegrations-application-identifier-bounds, steps task#3 on ListApplicationAssociations and task#8 on DeleteApplication).
  AWS: recorded behavior only — the Smithy model says nothing about URI length (it bounds the member: `ListApplicationAssociations.ApplicationId` / `DeleteApplication.Arn` target `ArnOrUUID`, @length 1..2048, pattern `^(arn:aws:...|[a-f0-9]{8}-...)(:[\w\$]+)?$`, both `@httpLabel`, so a maximal label is legal to the model yet produces a URI past the HTTP front end's line limit). The recording shows AWS answering HTTP 414 with body `{"message": "Request URI too long"}` and NO `x-amzn-errortype` header: this is the HTTP layer's answer, emitted before any operation is selected, so it is identical for both operations and carries no modelled error shape. Fixed text: the whole string `Request URI too long`, on the lowercase `message` key — it embeds no value from the request.
  Emulator: routes the over-long URI to the handler and answers HTTP 404 with `x-amzn-errortype: ResourceNotFoundException` and `Message` = "Could not find Application with identifier: <the whole over-long identifier>." — i.e. it echoes a multi-kilobyte request value back in a modelled not-found error.
  Why: a client that sent an identifier too long for the wire sees "this application does not exist" and will happily retry or branch on absence, instead of the non-retryable protocol-level refusal AWS gives; SDK error dispatch also binds a modelled exception type where AWS binds none.
  Fix: the shared HTTP front end / request-line length guard in the server layer (the layer in front of operation routing), not the application handlers — it must cap the request URI and answer 414 `{"message":"Request URI too long"}` with no errortype header before deserialization.
  Traces: appintegrations-application-identifier-bounds#task#3 (expected 414, got 404), appintegrations-application-identifier-bounds#task#8 (expected 414, got 404).

Cause 2 of 4: `DeleteApplication` must refuse a pattern-valid but non-ARN identifier with HTTP 400 `InvalidRequestException`, not 404 (step task#7).
  AWS: recorded behavior only for the discriminator; the model supplies the error shape — `DeleteApplication` declares `InvalidRequestException` (errorKind client, httpError 400, single member `Message`, doc "The request is not valid."). The recording shows that an identifier which satisfies the `ArnOrUUID` pattern but is not a usable ARN for this service (a bare UUID carrying the trailing `:<qualifier>` the pattern permits) is refused with HTTP 400 and body `{"Message": "An invalid ARN was used: <identifier>."}`. Fixed text: `An invalid ARN was used: ` and the terminating `.`; the only variable part is the identifier exactly as the request's path label carried it. AWS makes this call BEFORE looking the resource up, so it does not depend on whether any application exists.
  Emulator: answers HTTP 404 `ResourceNotFoundException` "Could not find Application with identifier: <identifier>." The crate's shared resolver deliberately accepts the qualified form — `ComAmazonawsAppintegrationsAmazonappintegrationserviceState::application_id` splits the trailing `:<qualifier>` off and retries the base (src/state.rs:1382-1388, whose doc states "either of them optionally carrying the trailing `:<qualifier>` the pattern allows" resolves). The recording contradicts that rule: AWS treats a qualified UUID as an invalid ARN rather than as an alias of the unqualified one, so the crate's resolver would silently address a DIFFERENT resource than AWS does whenever the base id does exist.
  Why: a client gets a retry-able/absence verdict for a malformed identifier, and — worse, when the base id does exist — this emulator DELETES an application for an identifier AWS refuses outright.
  Fix: the application-identifier validation shared by the application operations (the qualifier-stripping branch of `application_id` in src/state.rs and the `Arn` label check in the `DeleteApplication` handler) — reject a non-ARN/qualified identifier with `InvalidRequestException` before resolution instead of folding it into the not-found path.
  Traces: appintegrations-application-identifier-bounds#task#7 (expected 400 `An invalid ARN was used: ...`, got 404 `Could not find Application with identifier: ...`).

Cause 3 of 4: `ListApplicationAssociations` must answer an empty 200 page for an identifier that names no application, not 404 (step task#4).
  AWS: recorded behavior only — the model declares `ResourceNotFoundException` (404) on this operation, but the recording shows AWS does NOT resolve the parent for this listing: a well-formed identifier this account holds no application under answers HTTP 200 with `{"ApplicationAssociations": []}` (output member `ApplicationAssociations` -> `ApplicationAssociationsList`, and the operation is `@paginated` on it). "This parent does not exist" and "this parent has no associations" are therefore the same answer on the wire.
  Emulator: answers HTTP 404 `ResourceNotFoundException` and emits no `ApplicationAssociations` member at all; the handler resolves the parent up front via `state.application_id(...)` and maps `None` to the modelled not-found (src/ops/list_application_associations.rs:160-171).
  Why: a client enumerating associations for an application it has not yet created (or has deleted) gets an exception where AWS gives an empty page, so straightforward "list then act" loops fail against this emulator and pass against AWS.
  Fix: the `ListApplicationAssociations` handler's parent-resolution step — report the (empty) page for an unresolved identifier instead of refusing. NOTE: open issue `20261228T024924Z-appintegrations-listeventintegrationassociations-error-response` covers the same invariant from the OPPOSITE direction (it proposes making `ListEventIntegrationAssociations` refuse like this handler does); it does not cover this divergence, and the recording shows the empty-200 sibling is the behavior to converge on.
  Traces: appintegrations-application-identifier-bounds#task#4 (expected 200 with `ApplicationAssociations: []`, got 404).

Cause 4 of 4: the constraint-validation message quotes an ARN pattern missing AWS's partition alternative (step task#5).
  AWS: the recording shows the standard validation envelope for a `DeleteApplication` whose `Arn` label fails the member pattern (here an upper-case UUID, which the lower-case hex alternative rejects): HTTP 400 with lowercase `message` = "1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text is that whole frame; the variable parts are the value from the request, the member name (`arn`) and the pattern the live service enforces — recorded as `^(arn:(aws|aws-us-gov):[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9][A-Za-z0-9:_/+=,@.-]{0,1023}|[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12})(:[\\w\\$]+)?$`, i.e. the ARN alternative admits both the `aws` and `aws-us-gov` partitions.
  Emulator: produces the same envelope, status and member name, but quotes `^(arn:aws:[A-Za-z0-9]...` — no partition alternative. That is faithful to the checked-in model (`ArnOrUUID` pattern in smithy-model/com-amazonaws-appintegrations-amazonappintegrationservice.json, confirmed by smithy_query shape=ArnOrUUID), so the on-disk pattern is stale relative to the live service.
  Why: the quoted pattern is the only machine-readable part of this message, and clients (and humans) copy it to pre-validate identifiers; a GovCloud ARN is accepted by AWS and reported as unacceptable here, so the refusal message describes a narrower contract than the service enforces.
  Fix: the `ArnOrUUID` constraint used by the shared request validator (and therefore the pattern interpolated into the validation message) must carry the `(aws|aws-us-gov)` partition alternative.
  Traces: appintegrations-application-identifier-bounds#task#5 (status 400 on both sides; `$.message` pattern text differs).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (10 fixtures, 76 steps, 69 passed, 7 mismatched):

1) fixture `appintegrations-application-identifier-bounds` step `task#3` (ListApplicationAssociations) — verdict mismatch.
   expected: status 414, `$.message` = 'Request URI too long', no `x-amzn-errortype`.
   actual:   status 404, `x-amzn-errortype: ResourceNotFoundException`, message = 'Could not find Application with identifier: 3e9b7d21-6a4c-4f0e-8d5b-2c7a9e1f4b60:qqqq…' (the whole over-long label echoed back).
   divergence_key: service=app-integrations|ListApplicationAssociations|status=414->404|keys=$.message,$headers.x-amzn-errortype,status

2) fixture `appintegrations-application-identifier-bounds` step `task#8` (DeleteApplication) — same shape.
   expected: status 414, `$.message` = 'Request URI too long'. actual: status 404 + not-found wording.
   divergence_key: service=app-integrations|DeleteApplication|status=414->404|keys=$.message,$headers.x-amzn-errortype,status

3) fixture `appintegrations-application-identifier-bounds` step `task#7` (DeleteApplication).
   expected: status 400, `$.Message` = 'An invalid ARN was used: <identifier>.'
   actual:   status 404, `$.Message` = 'Could not find Application with identifier: <identifier>'
   divergence_key: service=app-integrations|DeleteApplication|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status

4) fixture `appintegrations-application-identifier-bounds` step `task#4` (ListApplicationAssociations).
   expected: status 200, `$.ApplicationAssociations` = []
   actual:   status 404, `$.ApplicationAssociations` missing (None)
   divergence_key: service=app-integrations|ListApplicationAssociations|status=200->404|keys=$.ApplicationAssociations,status

5) fixture `appintegrations-application-identifier-bounds` step `task#5` (DeleteApplication) — status agrees (400), `$.message` differs only in the quoted pattern:
   expected: "1 validation error detected: Value '7C1E5A90-3B2D-4F6E-9A8B-C0D1E2F3A4B5' at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(arn:(aws|aws-us-gov):[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:…|[a-f0-9]{8}-…)(:[\\w\\$]+)?$"
   actual:   same sentence with "^(arn:aws:[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:…" — the `aws-us-gov` alternative absent.
   divergence_key: service=app-integrations|DeleteApplication|status=400->400|keys=$.message

Code the causes land in:
- src/state.rs:1382-1388 — `application_id` strips a trailing `:<qualifier>` and retries the base, the acceptance AWS refuses in cause 2.
- src/state.rs:270-272 / :256 — `application_not_found` / `not_found_message`, the single wording all four refusals collapse into.
- src/ops/delete_application.rs:164-176 — unresolved `Arn` mapped straight to `ResourceNotFoundException`.
- src/ops/list_application_associations.rs:160-171 — unresolved `ApplicationId` mapped to `ResourceNotFoundException` instead of an empty page.

Model facts used: smithy_query(query="operation", operation="ListApplicationAssociations,DeleteApplication") — both labels target `ArnOrUUID` (@length 1..2048, @httpLabel, required); errors include `InvalidRequestException` (400) and `ResourceNotFoundException` (404); `ListApplicationAssociations` is @paginated on `ApplicationAssociations`, success code 200. smithy_query(query="shape", shape="ArnOrUUID,InvalidRequestException,ResourceNotFoundException") — on-disk pattern carries only the `arn:aws:` partition; both errors carry a single `Message` member.

## Steps to Reproduce
1. Boot the emulator from this checkout and create an application (POST /applications) so the store is non-empty.
2. Cause 1: GET /applications/<uuid>:<a qualifier long enough to push the request line past the front end's limit>/associations, and DELETE /applications/<the same over-long identifier>. Observe HTTP 404 `ResourceNotFoundException` echoing the identifier; AWS answers HTTP 414 with `{"message":"Request URI too long"}` and no `x-amzn-errortype`.
3. Cause 2: DELETE /applications/3e9b7d21-6a4c-4f0e-8d5b-2c7a9e1f4b60:anything — observe HTTP 404 `{"Message":"Could not find Application with identifier: …"}`; AWS answers HTTP 400 `{"Message":"An invalid ARN was used: 3e9b7d21-6a4c-4f0e-8d5b-2c7a9e1f4b60:anything."}`.
4. Cause 3: GET /applications/<a well-formed identifier no application is stored under>/associations — observe HTTP 404; AWS answers HTTP 200 `{"ApplicationAssociations": []}`.
5. Cause 4: DELETE /applications/7C1E5A90-3B2D-4F6E-9A8B-C0D1E2F3A4B5 — observe HTTP 400 whose message quotes `^(arn:aws:…`; AWS quotes `^(arn:(aws|aws-us-gov):…` for the same refusal.
6. Re-replay fixture `appintegrations-application-identifier-bounds` steps task#3, task#4, task#5, task#7 and task#8 to confirm all four causes are closed.
