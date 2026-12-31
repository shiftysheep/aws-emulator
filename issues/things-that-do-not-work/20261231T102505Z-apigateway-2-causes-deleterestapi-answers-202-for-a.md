Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-stage-method-settings-duplicate-spelling
Issue-Step: teardown#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-stage-method-settings-duplicate-spelling apigateway-deploy-and-export-api-definition
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|DeleteRestApi|4xx->2xx|status
Issue-Key: apigateway|GetExport|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# apigateway: 2 causes - DeleteRestApi answers 202 for a rest api id that does not exist, and GetExport publishes a loopback servers url

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRestApi

## Description
Two net-new causes on the apigateway (REST, backplane control service) surface, both filed together because they are the same class of fault: a control-plane response that reports the emulator's own local view instead of what AWS computes for the request. BOTH causes must be closed before this issue is submitted.

Cause 1 of 2 - DeleteRestApi reports success (202) for a restApiId that is not in state (fixture apigateway-stage-method-settings-duplicate-spelling, step teardown#12).
AWS: Smithy apigateway DeleteRestApi - DELETE /restapis/{restApiId}, restApiId is a required @httpLabel, success code 202, modeled errors BadRequestException(400), ConflictException(409), NotFoundException(404), TooManyRequestsException(429), UnauthorizedException(401). The 202 is reserved for a delete that actually removed an existing REST API; a DELETE naming an api id that does not exist (never created, or already deleted by an earlier DELETE) is refused with NotFoundException and HTTP 404 - the operation is NOT idempotent-success. The recorded step asserts that 404 status for exactly this situation. The error message for this error class, as this same corpus records it for a REST api id the account does not own (GetRestApi in apigateway-http-origin-header-on-signed-requests#task#1), is "Invalid API identifier specified <accountId>:<restApiId>": the fixed text is "Invalid API identifier specified " and the variable parts are the caller's account id and the restApiId taken from the request path - never one run's literal id. The response is the standard apigateway error envelope ({"message": ...} with x-amzn-ErrorType naming NotFoundException). Hypothesis: the recorded step asserts only the status, so the body wording above is carried over from the sibling recording of the same error class in this corpus rather than from this step.
Emulator: answers HTTP 202 with an empty body for the same DELETE, i.e. it reports a successful deletion of a REST API that is not there (replay: status: expected 404, got 202; verdict mismatch, divergence_key service=apigateway|DeleteRestApi|status=404->202|keys=status). No NotFoundException is produced on the missing-resource path at all.
Why: a client cannot distinguish "deleted" from "was never there". Teardown and reconciliation code that deletes an api and then checks the second delete 404s to confirm the resource is gone sees 202 forever; infrastructure tools that treat 404 as "already converged" and 2xx as "I just removed something" report a resource deleted on every run, and a caller that mistypes or stale-caches an api id gets silent success instead of the refusal AWS gives, so the mistake is never surfaced.
Fix: the DeleteRestApi handler's state lookup/validation - it must resolve restApiId in the account's REST-api state and raise the service's NotFoundException (404) when no api with that id exists, before performing (and reporting) the cascade delete, instead of unconditionally returning the modeled 202.
Traces: apigateway-stage-method-settings-duplicate-spelling#teardown#12 (DeleteRestApi, expected 404, actual 202).

Cause 2 of 2 - GetExport writes a path-style loopback URL into the exported OpenAPI document's servers[0].url (fixture apigateway-deploy-and-export-api-definition, step task#6).
AWS: Smithy apigateway GetExport - GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType}, output ExportResponse with the document as the `body` blob httpPayload, success 200. The exported OpenAPI 3 document describes the stage's invoke endpoint in `servers[0].url` as the API's default execute-api URL: an absolute https URL whose HOSTNAME's leading dot-separated labels are, in order, the restApiId from the request path, the literal label `execute-api`, and the region, with the stage supplied through the `basePath` server variable (`https://{rest-api-id}.execute-api.{region}.amazonaws.com/{basePath}` with `variables.basePath.default` = the stage name). The fixed text is the `https://` scheme, the `.execute-api.` label and the `/{basePath}` variable segment; the api id, region and stage name are values taken from the request and state, and there is no port and no `/_aws/...` path prefix. The recorded step is a 200 whose document carries exactly that form (one run: `https://34uht5n183.execute-api.us-west-2.amazonaws.com/{basePath}` with basePath default `prod`); the status matched and only this field diverged.
Emulator: answers 200 with an otherwise identical document but renders `servers[0].url` as the emulator's own data-listener authority with the api id demoted to a path segment - `https://<host>:<port>/_aws/execute-api/<rest-api-id>/{basePath}` (replayed actual `https://127.0.0.1:42703/_aws/execute-api/34uht5n183/{basePath}`; the host, port and generated api id are per-run values, the URL FORM is the defect). Split on '.', that hostname's leading labels are the loopback octets rather than (<rest-api-id>, 'execute-api', <region>), so neither the api id nor the region nor the `execute-api` label appears in the host.
Why: the export is the artifact clients hand to codegen, spec validators and re-import tooling. A consumer that generates a client from the document, re-imports it into another account, or asserts the `servers` entry against the `{rest-api-id}.execute-api.{region}` host pattern gets a document that does not describe an execute-api endpoint at all: generated clients target a host with no api id in it, region/SigV4 derivation from the host fails, and every exported API appears to share one hostname.
Fix: the GetExport handler's OpenAPI document builder - the code that synthesizes the `servers` list must render the stage's canonical invoke URL from the restApiId and region (the same derivation the REST apiEndpoint/invoke-URL helper should use), keeping the stage in the `basePath` variable, instead of echoing the local listener authority plus an `/_aws/execute-api/<id>` prefix.
Traces: apigateway-deploy-and-export-api-definition#task#6 (GetExport, 200 vs 200, key $ - the document's servers[0].url).

Related but NOT covering: open issue 20261124T190644Z-apigateway-export-and-portal-product-page-responses-report.md owns the same URL-form fault for the apigatewayv2 ExportApi path, and 20261125T063702Z-apigateway-createapi-and-reimportapi-publish-apiendpoint-as-a.md owns it for CreateApi/ReimportApi's apiEndpoint; neither carries a replay key for the REST GetExport step here (the replay reports this cluster with empty owned_by and empty stub_path), so the v1 export builder is still unfixed and unexercised by them. No open issue mentions DeleteRestApi at all.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 278 fixtures replayed, 2654 steps (2638 passed, 16 mismatched, 0 errored, 0 blocked), score_pct 99.4, 11 divergence clusters, bootstrap_signal false. Both clusters below report empty stub_path and empty owned_by.

Cause 1 of 2 - fixture apigateway-stage-method-settings-duplicate-spelling, step teardown#12, service apigateway, operation DeleteRestApi, verdict mismatch:
  divergence_key: service=apigateway|DeleteRestApi|status=404->202|keys=status
  detail: status: expected 404, got 202
  Expected: HTTP 404 NotFoundException for a DELETE naming a restApiId that is not in state; apigateway error envelope {"message": "Invalid API identifier specified <accountId>:<restApiId>"} (fixed text "Invalid API identifier specified "; accountId and restApiId are request/state values) with x-amzn-ErrorType: NotFoundException. Smithy: DeleteRestApi errors include NotFoundException httpError 404; success code 202.
  Actual:   HTTP 202 with no error body - the delete of a non-existent REST API is reported as performed.

Cause 2 of 2 - fixture apigateway-deploy-and-export-api-definition, step task#6, service apigateway, operation GetExport, verdict mismatch:
  divergence_key: service=apigateway|GetExport|status=200->200|keys=$
  status: expected 200, got 200 (status agrees); the whole payload key $ diverges on one line of the YAML document.
  Expected servers entry (form is the requirement; the id, region and stage are this run's request/state values):
    servers:
    - url: "https://34uht5n183.execute-api.us-west-2.amazonaws.com/{basePath}"
      variables: {basePath: {default: "prod"}}
  Actual servers entry:
    servers:
    - url: "https://127.0.0.1:42703/_aws/execute-api/34uht5n183/{basePath}"
      variables: {basePath: {default: "prod"}}
  Every other line of the exported document (openapi version, info.title/version, paths./pets.get.responses.200, components, x-amazon-apigateway-security-policy) matched. Smithy: GetExport GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType} -> ExportResponse.body (httpPayload blob), 200.

No status or error code is involved in cause 2; host, port and the generated api id are per-run values and are not the assertion - the hostname's leading-label structure is.

## Steps to Reproduce
Cause 1 of 2 (DeleteRestApi):
1. Boot the emulator from this checkout and replay fixture `apigateway-stage-method-settings-duplicate-spelling` through its teardown, stopping at step `teardown#12`. By hand: CreateRestApi, then DELETE /restapis/{restApiId} once (expect 202), then issue the SAME DELETE /restapis/{restApiId} again - or DELETE /restapis/<any id that was never created>.
2. Read the second DELETE's status and body.
   Expected: HTTP 404 with the apigateway error envelope {"message": "Invalid API identifier specified <accountId>:<restApiId>"} and x-amzn-ErrorType: NotFoundException.
   Actual: HTTP 202 with an empty body, as if an existing api had just been deleted.

Cause 2 of 2 (GetExport):
1. Replay fixture `apigateway-deploy-and-export-api-definition` and stop at step `task#6`. By hand: create a REST API with a resource/method, CreateDeployment to a stage (e.g. `prod`), then GET /restapis/{restApiId}/stages/prod/exports/oas30 (Accept: application/yaml).
2. Parse the returned document and read `servers[0].url`; take its hostname and split on '.'.
   Expected: the leading labels are (<restApiId>, 'execute-api', <region>) with no port and no `/_aws/execute-api/<id>` path prefix, and the stage carried in `variables.basePath.default`.
   Actual: the url is the emulator listener authority `https://<host>:<port>/_aws/execute-api/<restApiId>/{basePath}` - leading host labels are the loopback octets and the api id sits in the path.
