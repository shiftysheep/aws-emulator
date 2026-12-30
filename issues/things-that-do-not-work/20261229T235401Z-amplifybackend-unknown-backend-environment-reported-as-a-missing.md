Issue-Source: trace-sweep-divergence
Issue-Trace: amplifybackend-unknown-backend-environment-not-found
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifybackend-unknown-backend-environment-not-found
Issue-Shape-Id: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Key: amplifybackend|GetBackend|2xx->4xx|$.appId
Issue-Key: amplifybackend|GetBackend|2xx->4xx|$.backendEnvironmentList
Issue-Key: amplifybackend|GetBackend|2xx->4xx|status
Issue-Key: amplifybackend|GetBackend|4xx->4xx|$.message
Issue-Key: amplifybackend|GetBackendAuth|4xx->4xx|$.code
Issue-Key: amplifybackend|GetBackendAuth|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Trace-Services: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Commit: deddbcabfdb0924307012d8625a2d590b0d41eba

# AmplifyBackend unknown backend environment reported as a missing backend with the wrong code and message

> _Note: this issue was identified against the code base at commit `deddbcabfdb0924307012d8625a2d590b0d41eba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBackend, GetBackendAuth

## Description
Three root causes, 3 wire divergence clusters in one fixture: AmplifyBackend reports an absent BACKEND ENVIRONMENT as such, on every read that names one, and reports an app with no backend as an empty listing rather than an error. The emulator instead answers from whichever internal lookup link failed first — the app's backend record, or an auth parameters file — so both the status and the error identity are wrong. Each cause is a separate fix.

NOTE ON AN EXISTING ISSUE: 20261022T142056Z-amplifybackend-createbackend-createbackendauth-getbackendjob-error-contract-wrong-status.md describes the same class of defect for CreateBackend/CreateBackendAuth/GetBackendJob and its Cause 3 collapses GetBackendJob's branches; it does NOT cover GetBackend or GetBackendAuth, and the replay reported owned_by=[] for all three clusters below.

=== Cause 1 of 3: GetBackend with no BackendEnvironmentName refuses 404 where AWS answers 200 with an empty environment list ===
AWS: recorded behavior only — Smithy binds GetBackend to POST /backend/{AppId}/details, code 200, with AppId the only required member (BackendEnvironmentName optional) and output appId/appName/backendEnvironmentList/backendEnvironmentName/amplifyFeatureFlags/amplifyMetaConfig/error. The recording shows GetBackend for a registered app that has no backend at all answering HTTP 200 with appId echoed from the request and backendEnvironmentList [] — i.e. 'this app has no backend environments' is an EMPTY LIST, not a not-found.
Emulator: HTTP 404 — services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/get_backend.rs:172-179 turns a missing backend record into a modelled NotFoundException with the emulator's own sentence 'Backend for app <appId> does not exist.', so appId and backendEnvironmentList never appear.
Why: the canonical 'does this app have a backend yet?' probe is a hard error instead of an empty answer, so provisioning flows that call GetBackend before CreateBackend treat a perfectly normal pre-backend state as a failure and abort, and code that reads backendEnvironmentList to decide what to create sees no list at all.
Fix: GetBackend's handler — for a registered app with no backend record, answer 200 with the app's identity and an empty backendEnvironmentList instead of refusing with NotFoundException.
Traces: amplifybackend-unknown-backend-environment-not-found#task#2.

=== Cause 2 of 3: GetBackend naming an environment that does not exist reports the app's backend missing instead of the environment ===
AWS: recorded behavior only — when GetBackend names a BackendEnvironmentName the app does not have, the refusal is HTTP 404 with a message of the form 'An error occurred while processing your request: BackendEnvironment <name> does not exist.' The fixed text is 'An error occurred while processing your request: BackendEnvironment ' + ' does not exist.'; the single variable part is the BackendEnvironmentName TAKEN FROM THE REQUEST (the recorded instance's 'stagingenv' is that run's value, not part of the template). The subject of the error is the environment, never the app.
Emulator: the status is 404, but the message is the app-level sentence 'An error occurred while processing your request: Backend for app <appId> does not exist.' — the same get_backend.rs:172-179 branch — so it names the app id from the request instead of the environment name, and attributes the absence to the wrong resource. (The environment-level check at get_backend.rs:184-188 silently omits an unknown environment from the response rather than refusing.)
Why: a client that asked about one environment is told the app has no backend at all. Error text keyed on the environment name (and operators reading it) now points at the wrong resource, and logic that distinguishes 'app has no backend' (create one) from 'that environment is absent' (create the environment) takes the wrong branch.
Fix: GetBackend's handler — when BackendEnvironmentName is supplied and does not resolve, refuse with the modelled NotFoundException carrying the environment-named sentence built from the request's environment name, keeping the app-level case for Cause 1's empty-list answer.
Traces: amplifybackend-unknown-backend-environment-not-found#task#3.

=== Cause 3 of 3: GetBackendAuth for an unknown environment answers ResourceNotFoundException about an 'auth parameters file' instead of NotFoundException about the environment ===
AWS: recorded behavior only — Smithy binds GetBackendAuth to POST /backend/{AppId}/auth/{BackendEnvironmentName}/details, code 200, errors BadRequestException(400)/GatewayTimeoutException(504)/NotFoundException(404)/TooManyRequestsException(429). The recording shows a GetBackendAuth whose environment does not exist refused with HTTP 404, error code `NotFoundException` and the same environment-named message as Cause 2: 'An error occurred while processing your request: BackendEnvironment <name> does not exist.' — fixed text with the request's BackendEnvironmentName interpolated. The environment link is checked before, and reported independently of, the auth resource.
Emulator: HTTP 404 with error code 'ResourceNotFoundException' and message 'An error occurred while processing your request: Amplify auth parameters file not found.' — services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/get_backend_auth.rs:174-191 deliberately collapses app, environment and resource into ONE refusal built from AUTH_MISSING_SENTENCE, so the environment-absent case is reported as a missing auth resource under a code that is not the one AWS uses here.
Why: a client branching on the error code sees 'ResourceNotFoundException' where AWS sends 'NotFoundException', so the branch never fires, and the message blames an auth parameters file for an environment that was never created — the caller retries creating auth into a non-existent environment instead of creating the environment.
Fix: GetBackendAuth's handler and the service's error constructors (src/ops/get_backend_auth.rs, src/state.rs) — check the environment link separately and refuse it with the modelled NotFoundException and the environment-named message, reserving the auth-resource sentence for an existing environment whose named auth resource is absent.
Traces: amplifybackend-unknown-backend-environment-not-found#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (67 steps, 34 passed, 33 mismatched, score 50.7%). All three clusters reported stub_path="" and owned_by=[].

Cause 1 — fixture amplifybackend-unknown-backend-environment-not-found, step task#2, GetBackend:
  expected: HTTP 200, $.appId 'd2zowgtc12t6q8' (the request's appId), $.backendEnvironmentList []
  actual:   HTTP 404; $.appId and $.backendEnvironmentList missing

Cause 2 — same fixture, step task#3, GetBackend naming an environment the app does not have (status 404 expected and 404 actual):
  expected: $.message 'An error occurred while processing your request: BackendEnvironment stagingenv does not exist.'
  actual:   $.message 'An error occurred while processing your request: Backend for app d2zowgtc12t6q8 does not exist.'
  message anatomy: required fixed text 'An error occurred while processing your request: BackendEnvironment <X> does not exist.' with <X> = the request's BackendEnvironmentName ('stagingenv' here is this run's value); the emulator instead interpolates the request's appId into an app-level template.

Cause 3 — same fixture, step task#5, GetBackendAuth (status 404 expected and 404 actual):
  expected: $.code 'NotFoundException'; $.message 'An error occurred while processing your request: BackendEnvironment stagingenv does not exist.'
  actual:   $.code 'ResourceNotFoundException'; $.message 'An error occurred while processing your request: Amplify auth parameters file not found.'

Source: services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/get_backend.rs:172-179 (app-level NotFoundException 'Backend for app {} does not exist.') and :184-188 (unknown environment silently omitted from the output); src/ops/get_backend_auth.rs:174-191 (single collapsed refusal via crate::state::resource_not_found with AUTH_MISSING_SENTENCE).
Model citations (services/service-com-amazonaws-amplifybackend-amplifybackend/smithy-model/com-amazonaws-amplifybackend-amplifybackend.json): GetBackend POST /backend/{AppId}/details code 200, AppId required httpLabel, BackendEnvironmentName optional, output includes AppId/AppName/BackendEnvironmentList/BackendEnvironmentName; GetBackendAuth POST /backend/{AppId}/auth/{BackendEnvironmentName}/details code 200 with AppId/BackendEnvironmentName/ResourceName required; both bind BadRequestException(400)/GatewayTimeoutException(504)/NotFoundException(404)/TooManyRequestsException(429). No `code` member and no `ResourceNotFoundException` shape exist in the model, so the wire error codes are recorded behavior only.

## Steps to Reproduce
Boot the emulator and replay fixture amplifybackend-unknown-backend-environment-not-found:

1. setup — CreateApp so the app id is a registered Amplify app, and create NO backend for it.
2. Cause 1, task#2 — POST /backend/{appId}/details (GetBackend) with no backendEnvironmentName. Expect HTTP 200 with the request's appId echoed and backendEnvironmentList []. Observe HTTP 404 'Backend for app <appId> does not exist.'
3. Cause 2, task#3 — the same call naming a backendEnvironmentName the app does not have. Expect HTTP 404 with message 'An error occurred while processing your request: BackendEnvironment <that name> does not exist.' Observe the app-level 'Backend for app <appId> does not exist.' message instead.
4. Cause 3, task#5 — POST /backend/{appId}/auth/{thatEnv}/details (GetBackendAuth) with any resourceName. Expect HTTP 404 with code 'NotFoundException' and the same environment-named message. Observe code 'ResourceNotFoundException' with 'Amplify auth parameters file not found.'
5. After fixing, confirm the auth-resource sentence is still used for an EXISTING environment whose named auth resource does not exist, so the two not-found subjects stay distinguishable.
