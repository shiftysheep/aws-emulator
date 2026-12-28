Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-get-api-key-from-referenced-secret
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-get-api-key-from-referenced-secret credentialbroker-oauth-session-binding-unissued-handle-refused
Issue-Shape-Id: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Key: credentialbroker|GetApiKey|2xx->4xx|$.apiKey
Issue-Key: credentialbroker|GetApiKey|2xx->4xx|status
Issue-Key: credentialbroker|CompleteOAuthSessionBinding|4xx->4xx|$.message
Issue-Key: credentialbroker|CompleteOAuthSessionBinding|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: credentialbroker|CompleteOAuthSessionBinding|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Trace-Services: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# credentialbroker: the data plane cannot resolve a control-plane-created provider and its session-binding refusals carry the wrong status, code and message

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApiKey

## Description
Three net-new causes on the AWSTesseraDataPlane (sdkId 'CredentialBroker', restJson1), found replaying the wire corpus. THREE causes must be closed before this issue is submitted.

Cause 1 of 3: GetApiKey cannot see a credential provider that was created through the control plane, so it 404s instead of vending the key.
  AWS: Smithy: GetApiKey, POST /GetApiKey, success 200, output GetApiKeyResponse.apiKey (ApiKey, @length 1..65536, @sensitive, required); it "Retrieves the API key held by an API key credential provider. The broker reads the key from the AWS Secrets Manager secret the provider was configured with and returns it, so your workload does not need its own access to that secret." The input doc adds "The provider must be an API key provider and must be READY." The fixture creates an API_KEY provider on the control plane whose apiKeyConfiguration references a customer-owned secret (apiKeySecretSource EXTERNAL, apiKeySecretJsonKey naming the JSON member holding the key), waits for READY, and the recorded GetApiKey answers 200 with the key read out of that secret's JSON member.
  Emulator: the call answers 404 ResourceNotFoundException with no apiKey (replay: "status: expected 200, got 404; $.apiKey: missing"). The data-plane crate keeps its OWN provider registry, documented as arriving only through put_provider ("whatever stands an emulator up, or a test, seeds it ... no handler ever invents a provider"), pre-seeded with two fixed bootstrap providers; the control plane's CreateCredentialProvider writes into a different store. Any provider a client creates is therefore unknown to GetApiKey (and to the other data-plane operations that take a credentialProviderArn), which answers the modeled 404 with message "Credential provider <credentialProviderArn> does not exist." — fixed text with the ARN taken from the request.
  Why: the whole documented purpose of the data plane is unreachable for a provider a client made: create-then-use, the only real usage pattern, always fails with a not-found for a provider the control plane just reported READY. A client cannot work around it, since there is no data-plane API that registers a provider.
  Fix: provider resolution in the data-plane crate's state — resolve a credentialProviderArn against the providers the control plane holds (one shared registry, or the control plane publishing created providers into the data-plane registry), and resolve the API key value from the referenced Secrets Manager secret (honoring apiKeySecretSource EXTERNAL and reading apiKeySecretJsonKey out of the secret's JSON payload) instead of serving only pre-seeded keys.
  Traces: credentialbroker-get-api-key-from-referenced-secret#task#6 (GetApiKey).

Cause 2 of 3: CompleteOAuthSessionBinding reports an unissued-but-well-formed session handle as a 404 not-found instead of AWS's 400 refusal.
  AWS: Smithy: CompleteOAuthSessionBinding, POST /CompleteOAuthSessionBinding, success 200; errors include ValidationException (HTTP 400) and ResourceNotFoundException (HTTP 404). Recorded behavior only: a sessionUri that satisfies the modeled pattern (^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$) but was never issued by StartOAuthSession is refused with HTTP 400 and message "Malformed session handle" — the whole message is fixed text, with no part taken from the request, and the handle is not echoed. Hypothesis: the session handle is a bearer-grade value, so the service refuses an unrecognized one as a bad handle rather than disclosing (via a 404) whether that session exists.
  Emulator: answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and message "OAuth session urn:ietf:params:oauth:request_uri:<handle> does not exist." (replay: "status: expected 400, got 404; $.message: value_mismatch; $headers.x-amzn-errortype: ... got 'ResourceNotFoundException'"). The message is built by the data-plane state's session_not_found_message(), which formats the caller-supplied sessionUri into the body.
  Why: a client branching on the HTTP status and errortype treats an unusable handle as a retryable/absent resource rather than a client input error, and retries a 404 that will never become a 200; echoing the submitted handle back in the message also puts a session-handle value into logs and error surfaces that AWS keeps out of them.
  Fix: the CompleteOAuthSessionBinding handler's unknown-session path in the data-plane crate (and the shared refusal wording in its state module) — refuse an unrecognized handle with the modeled 400 ValidationException carrying message "Malformed session handle", instead of the 404 ResourceNotFoundException.
  Traces: credentialbroker-oauth-session-binding-unissued-handle-refused#task#1.

Cause 3 of 3: the pattern-constraint refusal for sessionUri echoes the submitted value and prints the anchored regex.
  AWS: Smithy: CompleteOAuthSessionBindingRequest.sessionUri -> SessionUri (@length 1..1024, @pattern ^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$). Recorded behavior only: a sessionUri failing that pattern is refused with HTTP 400 and the message "1 validation error detected: Value at 'sessionUri' failed to satisfy constraint: Member must satisfy regular expression pattern: urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+". Fixed text: "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Variable parts: the error count, the member path taken from the request ('sessionUri'), and the pattern taken from the model — printed WITHOUT the ^ and $ anchors. The offending value is NOT part of the message for this member.
  Emulator: answers "1 validation error detected: Value 'urn:example:session:<handle>' at 'sessionUri' failed to satisfy constraint: Member must satisfy regular expression pattern: ^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$" — it inserts "Value '<submitted value>' at" where AWS writes "Value at", and prints the pattern with its anchors.
  Why: a client (or a human reading a log) sees a session handle it submitted reflected back in the error body, and any test or tool matching the refusal text against AWS's wording fails on both the echoed value and the anchors.
  Fix: the constraint-validation message builder used for this operation's input (the request-validation layer the credentialbroker crate's CompleteOAuthSessionBinding input schema drives) — omit the value for this member and render the modeled pattern without its anchors.
  Traces: credentialbroker-oauth-session-binding-unissued-handle-refused#task#2 and #task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score 42.9%).

Cause 1 — fixture credentialbroker-get-api-key-from-referenced-secret, step task#6, GetApiKey, expected 200 / actual 404:
  status: expected 200, got 404
  $.apiKey: missing (expected a key value, got None)
  (the provider was created in setup#4 with providerType API_KEY and apiKeyConfiguration.apiKeySecretOutput {apiKeySecretSource: 'EXTERNAL', apiKeySecretJsonKey: 'partnerKey', apiKeySecretArn: an arn:aws:secretsmanager:... secret} and was READY)

Cause 2 — fixture credentialbroker-oauth-session-binding-unissued-handle-refused, step task#1, CompleteOAuthSessionBinding, expected 400 / actual 404:
  status: expected 400, got 404
  $.message: value_mismatch (expected 'Malformed session handle', got 'OAuth session urn:ietf:params:oauth:request_uri:<handle> does not exist.')
  $headers.x-amzn-errortype: got 'ResourceNotFoundException'

Cause 3 — same fixture, steps task#2 and task#3, CompleteOAuthSessionBinding, 400/400:
  $.message: value_mismatch
    expected: "1 validation error detected: Value at 'sessionUri' failed to satisfy constraint: Member must satisfy regular expression pattern: urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+"
    actual:   "1 validation error detected: Value '<submitted sessionUri>' at 'sessionUri' failed to satisfy constraint: Member must satisfy regular expression pattern: ^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$"

Code read: services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/state.rs:1-30 (the registry "arrives through put_provider"; a booted store holds only two seeded providers) and :738-756 (provider_not_found_message / session_not_found_message format the caller's identifier into the body); src/ops/get_api_key.rs:164-178 (lookup in the data-plane store only, else the modeled 404).

## Steps to Reproduce
1. Replay fixtures credentialbroker-get-api-key-from-referenced-secret and credentialbroker-oauth-session-binding-unissued-handle-refused from trace set simparity-wire-aws-v1.
2. Cause 1: create a pool and an API_KEY credential provider through the control plane (referencing a customer-owned Secrets Manager secret with a JSON key), wait for READY, then POST /GetApiKey with that provider's ARN — the emulator answers 404 ResourceNotFoundException instead of 200 with apiKey.
3. Cause 2: POST /CompleteOAuthSessionBinding with a sessionUri that matches the modeled pattern but was never returned by StartOAuthSession — the emulator answers 404 ResourceNotFoundException "OAuth session ... does not exist." instead of 400 with message "Malformed session handle".
4. Cause 3: POST /CompleteOAuthSessionBinding with a sessionUri that violates the pattern (e.g. a urn: value with another namespace) — compare the 400 body's message with AWS's wording.
