Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__opensearch.resolver-non-json-content-type-put-rejected appsync__opensearch.resolver-non-json-content-type-rejected appsync__opensearch.resolver-non-object-body-put-rejected
Issue-Key: appsync__opensearch.resolver-non-json-content-type-put-rejected|run#43|AssertionError|assert got == want, f"the text/plain write was refused with {got!r}"
Issue-Key: appsync__opensearch.resolver-non-json-content-type-rejected|run#18|AssertionError|assert got == (
Issue-Key: appsync__opensearch.resolver-non-object-body-put-rejected|run#43|AssertionError|assert got == want, f"the string-body write was refused with {got!r}"
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 3ff2329b3b5c776af7141a500191c2de17b24ef6

# appsync__opensearch: 2 net-new causes — an OpenSearch resolver's non-JSON Content-Type is refused by AppSync's own params validation instead of being forwarded and answered OpenSearch:UserIllegalArgumentException "Not Acceptable", and the non-object-body refusal message is emulator-authored

> _Note: this issue was identified against the code base at commit `3ff2329b3b5c776af7141a500191c2de17b24ef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GraphQL

## Description
TWO net-new root causes on service `appsync__opensearch`, each grounded in failing behavioral checks the suite report marked neither ALREADY FILED nor OWNED. This bundle must close TWO causes before submitting; each cause below names its own failing check ids, and `trace_ids` lists all three checks a fixer must re-replay.

Both causes are about what the AppSync GraphQL endpoint answers as a FIELD ERROR (errorType + message in the GraphQL `errors` array) when an APPSYNC_JS unit resolver on an AMAZON_OPENSEARCH_SERVICE data source returns a request object whose `params` member deviates from the happy path. No open issue covers either: the open appsync/opensearch issues concern domain endpoints and publication (20261211T174125Z-opensearch-route53-..., 20261212T110111Z-ec2-elbv2-opensearch-...) and no filed issue names the resolver request-object validation. Neither check fails on a refusal of an operation a *fixed* issue claimed to fix, so nothing is being reopened.

=== Cause 1 of 2: a resolver that sets params.headers['Content-Type'] to a non-JSON media type is refused by the emulator's own params validation, so the domain's Not Acceptable refusal is never surfaced ===
Failing checks: appsync__opensearch.resolver-non-json-content-type-put-rejected, appsync__opensearch.resolver-non-json-content-type-rejected.
AWS: recorded behavior only — the AppSync JS resolver reference for OpenSearch data sources (https://docs.aws.amazon.com/appsync/latest/devguide/resolver-reference-elasticsearch-js.html) models the request object as {operation, path, params:{headers, queryString, body}} and AppSync does NOT reject a Content-Type it does not like. It forwards the signed request to the domain, the domain refuses the non-JSON media type with HTTP 406 Not Acceptable, and AppSync maps that into exactly one field error whose errorType is the fixed text "OpenSearch:UserIllegalArgumentException" and whose message is the fixed text "OpenSearch responded with an error: Not Acceptable" (both are fixed text for this error class — there is no variable part taken from the request); `data` for that field is null and the document is NOT written (a subsequent read of the id answers 404 / found:false, and a search for it returns no hit).
Emulator: the write is refused locally, before anything reaches the domain, with errorType "Code" and the message "Value for field '$[params][headers][Content-Type]' must be application/json." — i.e. an AppSync-authored params-validation refusal in place of the domain's 406 mapped as an OpenSearch error. Replay: `AssertionError: the text/plain write was refused with ('Code', "Value for field '$[params][headers][Content-Type]' must be application/json.")` and `AssertionError: the text/plain write was answered with ('Code', ...)` for the same pair of values.
Why: a client that branches on errorType cannot tell a domain-side rejection from a resolver-template error — it sees the generic "Code" bucket (AppSync's own template/transform family) where AWS reports the OpenSearch error family "OpenSearch:UserIllegalArgumentException", and the human-facing message no longer names the domain's answer at all. Error-handling, retry and alarm logic keyed on either member diverges, and the two cases are indistinguishable even though AWS classifies them differently.
Fix: the AppSync resolver request-object handling for AMAZON_OPENSEARCH_SERVICE data sources — the Content-Type check in the params validation must be dropped and the header passed through to the domain request, and the data-source dispatch must map a non-2xx answer from the domain into a field error of the OpenSearch family (errorType "OpenSearch:UserIllegalArgumentException", message "OpenSearch responded with an error: <reason phrase>") rather than raising its own "Code" error. The refused write must still leave no document behind, as it already does.
Traces: appsync__opensearch.resolver-non-json-content-type-put-rejected, appsync__opensearch.resolver-non-json-content-type-rejected.

=== Cause 2 of 2: the non-object params.body refusal carries an emulator-authored message instead of AWS's transform wording ===
Failing check: appsync__opensearch.resolver-non-object-body-put-rejected.
AWS: recorded behavior only — when the resolver's request object sets params.body to a value that is not a JSON object (a bare string), AppSync DOES refuse the field itself, with exactly one field error whose errorType is "Code" and whose message is "Unable to transform for the body: $[params][body]." Its fixed text is "Unable to transform for the body: " followed by the JSON path of the offending member of the request object (here `$[params][body]`) and a full stop; the path is the variable part, derived from the request object, not from the request's values. `data` for the field is null and nothing is written; the identical mutation sent with an object body afterwards succeeds and the document is searchable.
Emulator: the errorType "Code" is right, but the message is "Value for field '$[params][body]' must be a JSON object." — emulator-authored wording for the same error class. Replay: `AssertionError: the string-body write was refused with ('Code', "Value for field '$[params][body]' must be a JSON object.")`.
Why: the message is a requirement of the error class; clients, test suites and operators that match on AWS's transform wording (or log it for triage) see text AWS never emits, and the path rendering differs too (AWS names the path bare after a colon, the emulator quotes it inside a sentence of its own).
Fix: the message text of the non-object-body refusal in the AppSync resolver request-object validation — render "Unable to transform for the body: <json path of the offending member>." with the path taken from the request object.
Traces: appsync__opensearch.resolver-non-object-body-put-rejected.

## Evidence
Shared flow of all three checks: CreateGraphqlApi(authenticationType=API_KEY) → StartSchemaCreation → CreateDataSource(type=AMAZON_OPENSEARCH_SERVICE, openSearchServiceConfig={endpoint: https://<domain endpoint>, awsRegion}) with a role allowed es:ESHttpGet/Put/Post on the domain → CreateResolver (runtime APPSYNC_JS 1.0.0) for a control field and a variant field that differs from the control in ONE member of the resolver's request `params` → CreateApiKey → POST the mutation to the GraphQL endpoint. The control (application/json headers, object body) write is accepted and the document is read back / found by search in every check, so only the variant's refusal diverges.

Failing check 1 — appsync__opensearch.resolver-non-json-content-type-put-rejected (mismatch), variant member params.headers = { 'Content-Type': 'text/plain' }:
  Expected (AWS, recorded): data == {"storeVariant": null} with exactly one error, (errorType, message) == ("OpenSearch:UserIllegalArgumentException", "OpenSearch responded with an error: Not Acceptable"); the refused id is absent from a follow-up search, and the identical mutation on the JSON field afterwards answers "created".
  Actual (emulator): one error, (errorType, message) == ("Code", "Value for field '$[params][headers][Content-Type]' must be application/json.") —
    AssertionError: the text/plain write was refused with ('Code', "Value for field '$[params][headers][Content-Type]' must be application/json.")

Failing check 2 — appsync__opensearch.resolver-non-json-content-type-rejected (mismatch), same variant member, reached over a SigV4-signed data-plane flow that also reads the document straight from the domain:
  Expected (AWS, recorded): data == {"putPlain": null}, one error with (errorType, message) == ("OpenSearch:UserIllegalArgumentException", "OpenSearch responded with an error: Not Acceptable"), and a signed GET of the id on the domain answers HTTP 404 with found:false.
  Actual (emulator): the same locally-authored refusal —
    AssertionError: the text/plain write was answered with ('Code', "Value for field '$[params][headers][Content-Type]' must be application/json.")

Failing check 3 — appsync__opensearch.resolver-non-object-body-put-rejected (mismatch), variant member params.body = a bare string:
  Expected (AWS, recorded): one error with (errorType, message) == ("Code", "Unable to transform for the body: $[params][body].").
  Actual (emulator): ("Code", "Value for field '$[params][body]' must be a JSON object.") —
    AssertionError: the string-body write was refused with ('Code', "Value for field '$[params][body]' must be a JSON object.")
  The errorType matches; only the message text diverges. The path `$[params][body]` is the variable part of AWS's message (the offending member of the request object); the rest is fixed text.

In all three checks the generated api id, api key, domain endpoint, document ids and titles are values of this run and are not part of any requirement; the requirement is the (errorType, message) pair per error class, that the field resolves to null, and that nothing is written.

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. Create an OpenSearch domain (EngineVersion OpenSearch_2.19, t3.small.search x1, EBS gp3/10, AccessPolicies allowing the caller es:ESHttp*) and wait for its endpoint; create an IAM role AppSync can assume with es:ESHttpGet/ESHttpPut/ESHttpPost on <domain arn>/*.
3. appsync.CreateGraphqlApi(authenticationType="API_KEY"), StartSchemaCreation with a schema exposing a mutation per variant, CreateDataSource(type="AMAZON_OPENSEARCH_SERVICE", serviceRoleArn=<role>, openSearchServiceConfig={endpoint:"https://<domain endpoint>", awsRegion:<region>}), CreateApiKey.
4. Cause 1: CreateResolver (runtime {name: APPSYNC_JS, runtimeVersion: 1.0.0}) whose request() returns {operation:'PUT', path:'/<index>/_doc/'+ctx.args.id, params:{headers:{'Content-Type':'text/plain'}, queryString:{refresh:'true'}, body:{title: ctx.args.title}}}. POST the mutation to the GRAPHQL uri with x-api-key. Observe one field error (errorType "Code", message "Value for field '$[params][headers][Content-Type]' must be application/json.") where AWS answers (errorType "OpenSearch:UserIllegalArgumentException", message "OpenSearch responded with an error: Not Acceptable"). Replay: appsync__opensearch.resolver-non-json-content-type-put-rejected, appsync__opensearch.resolver-non-json-content-type-rejected.
5. Cause 2: the same resolver with params.headers application/json but params.body set to a bare string. POST the mutation and observe the message "Value for field '$[params][body]' must be a JSON object." where AWS answers "Unable to transform for the body: $[params][body]." (errorType "Code" in both). Replay: appsync__opensearch.resolver-non-object-body-put-rejected.
6. In both cases confirm the field resolves to null and nothing is written, and that the identical mutation sent through the control resolver afterwards is accepted.
