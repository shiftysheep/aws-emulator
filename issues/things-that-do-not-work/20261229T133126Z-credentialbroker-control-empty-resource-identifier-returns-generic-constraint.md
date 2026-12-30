Issue-Source: trace-sweep-divergence
Issue-Trace: get-credential-provider-identifier-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-credential-provider-identifier-length-bounds
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 8401ce031e60b4b812f646b5143698282e148bf0

# credentialbroker-control: empty resource identifier returns generic constraint-violation message instead of the required-resource-identifier message

> _Note: this issue was identified against the code base at commit `8401ce031e60b4b812f646b5143698282e148bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialProvider

## Description
Cause 1 of 1: GetCredentialProvider with an empty-string `credentialProviderIdentifier` is rejected with the wrong ValidationException message.

AWS: `GetCredentialProvider` (Smithy: POST /GetCredentialProvider; input member `credentialProviderIdentifier` is @required with @length min 1 / max 256 and @pattern ^(arn:aws(?:-cn|-us-gov)?:credentialbroker:[a-z0-9-]+:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}|[a-z0-9]{1,64})$, and carries @resourceIdentifier binding it to the credentialprovider resource; modeled error ValidationException, errorKind client, httpError 400, members `message` (required) and `reason` (required, ValidationExceptionReason)). An identifier that is present but empty is treated as an ABSENT resource identifier: the resource-identifier presence check runs BEFORE the member length/pattern constraint checks, so the service returns a single ValidationException whose message is the required-resource-identifier text, not a list of constraint violations. Recorded behavior for this request class: HTTP 400 with `$.message` = "The required resource identifier for credentialprovider is not present in request". Fixed text: "The required resource identifier for " ... " is not present in request"; the only variable part is the lower-cased resource name the missing identifier member belongs to (here `credentialprovider`), taken from the request's bound resource — no request values, counts, member paths, limits or patterns appear in it.

Emulator: returns HTTP 400 (status matches) but with the generic AWS constraint-violation message built from the member constraints: "2 validation errors detected: Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws(?:-cn|-us-gov)?:credentialbroker:[a-z0-9-]+:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}|[a-z0-9]{1,64})". It is applying the @length and @pattern constraint validators to an empty resource identifier instead of short-circuiting on the missing-resource-identifier check, so it reports two violations where AWS reports one presence failure.

Why: a client that branches on, logs, or asserts the error text for a blank/omitted resource identifier sees a different class of failure than AWS produces. Tests and SDK-level handling that key off the required-resource-identifier wording (or that surface the message to an operator to tell "you did not pass an id" apart from "your id is malformed") read the emulator's response as a format violation of a supplied value, which it is not. The regular-expression text being echoed back also leaks the internal model pattern into a message AWS never puts it in.

Fix: the GetCredentialProvider input validation path (the request validation layer that runs before the handler): check for presence of each @resourceIdentifier-bound required member first and, when it is absent OR the empty string, emit the single ValidationException with the required-resource-identifier message for that resource, suppressing the member length/pattern constraint messages for the same member. The same ordering applies to the other identifier members the operation binds (`credentialProviderPoolIdentifier`).

Traces: get-credential-provider-identifier-length-bounds#task#6.

Note: the one other open issue on this service, "credentialbroker-control: CreateCredentialProvider's managed API-key secret name still diverges from the recorded shape" (20261226T184026Z-credentialbroker-control-createcredentialprovider-s-managed-api-key-secret.md), is unrelated — it concerns CreateCredentialProvider's generated secret ARN and does not cover this validation path.

## Evidence
Fixture get-credential-provider-identifier-length-bounds, step task#6, operation GetCredentialProvider, verdict mismatch.
Expected status 400, actual status 400 (match).
Diverging key: $.message.
Expected: "The required resource identifier for credentialprovider is not present in request"
Actual:   "2 validation errors detected: Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'credentialProviderIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws(?:-cn|-us-gov)?:credentialbroker:[a-z0-9-]+:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}|[a-z0-9]{1,64})"
No other response key diverged (HTTP status and the error code/reason matched), so the defect is confined to the message the validation layer composes.
Smithy references used: GetCredentialProvider input (credentialProviderIdentifier: required, @length 1..256, @pattern as quoted, @resourceIdentifier credentialProviderIdentifier); ValidationException (client error, httpError 400, required members message + reason).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `get-credential-provider-identifier-length-bounds`.
2. At step `task#6`, POST GetCredentialProvider with a valid `credentialProviderPoolIdentifier` and `credentialProviderIdentifier` set to the empty string "".
3. Observe HTTP 400 with a ValidationException whose `message` is the "N validation errors detected: Value at 'credentialProviderIdentifier' failed to satisfy constraint: ..." list.
4. AWS returns HTTP 400 with `message` = "The required resource identifier for credentialprovider is not present in request" instead.
