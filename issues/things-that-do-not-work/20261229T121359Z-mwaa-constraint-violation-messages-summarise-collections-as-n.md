Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa.create-environment-teams-over-twenty-rejected mwaa.update-environment-teams-remove-empty-list-rejected mwaa.update-environment-teams-remove-over-twenty-names-rejected mwaa.invoke-rest-api-method-refused-before-environment-lookup mwaa.create-environment-without-plugins-version-pins-latest-object-version
Issue-Shape-Id: com.amazonaws.mwaa#AmazonMWAA
Issue-Key: mwaa.create-environment-teams-over-twenty-rejected|run#16|AssertionError|assert message.startswith(prefix) and message.endswith(suffix), f"message {message!r}"
Issue-Key: mwaa.update-environment-teams-remove-empty-list-rejected|run#6|AssertionError|assert empty == (
Issue-Key: mwaa.update-environment-teams-remove-over-twenty-names-rejected|run#8|AssertionError|assert past_cap == (
Issue-Key: mwaa.invoke-rest-api-method-refused-before-environment-lookup|run#4|AssertionError|assert refused == (400, "ValidationException", "This is not a valid HTTP method."), (
Issue-Key: mwaa|CreateEnvironment|ValidationException
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.mwaa#AmazonMWAA
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# mwaa: constraint-violation messages summarise collections as "<n> items"/"<n> entries", InvokeRestApi's bad-Method message is the generic enum text, and CreateEnvironment wrongly requires PluginsS3ObjectVersion

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Three independent root causes in the mwaa emulator, each to be closed separately.

--- Cause 1 of 3: collection constraint messages do not render the offending value ---
AWS: Smithy: CreateEnvironment.Teams -> TeamMap with @length min 1 max 20; UpdateEnvironment.Teams -> UpdateTeamsInput whose Remove list carries @length min 1 max 20. A violation is answered with ValidationException / HTTP 400 using AWS's standard constraint sentence: "<n> validation error detected: Value '<rendered value>' at '<member path>' failed to satisfy constraint: Member must have length <less than or equal to|greater than or equal to> <bound>". The decisive part is that AWS renders the OFFENDING VALUE itself in the Value '...' slot — a list as '[<element>, <element>, ...]' (an empty list as '[]'), a map as '{<key>=<value>, ...}' with each value rendered in its shape's toString form (for TeamMap: '<team>=TeamConfig(sourceBucketArn=<arn>, dagS3Path=<path>)'). Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to " / "...greater than or equal to "; variable parts: the rendered collection from the request, the lowerCamel member path ("teams", "teams.remove"), and the bound from the model (20, 1).
Emulator: substitutes a count summary for the value — "Value '21 entries' at 'teams'", "Value '0 items' at 'teams.remove'", "Value '21 items' at 'teams.remove'" — so the offending collection is never shown. The error code, status, member path and bound are all correct; only the value rendering diverges.
Why: a client (or an operator reading the error) cannot see which entries were sent, and anything that parses the Value '...' slot to echo the rejected input back to the caller gets a count instead of the data. It is also inconsistent: a scalar violation renders the value, a collection violation does not.
Fix: the shared constraint-violation message renderer used by the mwaa handlers' input validation — render list and map values structurally instead of emitting "<n> items"/"<n> entries".
Traces: mwaa.create-environment-teams-over-twenty-rejected, mwaa.update-environment-teams-remove-empty-list-rejected, mwaa.update-environment-teams-remove-over-twenty-names-rejected.

--- Cause 2 of 3: InvokeRestApi refuses an out-of-enum Method with the generic enum message ---
AWS: Smithy: InvokeRestApi.Method -> RestApiMethod, @required, an enum whose values are GET, PUT, POST, PATCH, DELETE; errors include ValidationException (client, httpError 400) and ResourceNotFoundException (client, httpError 404). Recorded behavior: a Method outside that set is refused BEFORE the environment is looked up, with HTTP 400, code ValidationException and the fixed message "This is not a valid HTTP method." — the whole sentence is fixed text; no value from the request is interpolated and the offending method is not named. The ordering is part of the behavior: all five allowed methods, and an over-long Path, instead reach the lookup and answer HTTP 404 ResourceNotFoundException "Environment not found".
Emulator: answers HTTP 400 ValidationException with the generic enum-constraint sentence "1 validation error detected: Value 'HEAD' at 'method' failed to satisfy constraint: Member must satisfy enum value set: [GET, PUT, POST, PATCH, DELETE]" instead of MWAA's own sentence. (Status, code and the pre-lookup ordering are correct.)
Why: InvokeRestApi is a data-plane proxy whose callers branch on the message to distinguish "your HTTP verb is wrong" from a constraint report; the generic text also leaks the enum set into a message AWS keeps terse.
Fix: the InvokeRestApi handler's Method validation — give it MWAA's own message instead of falling through to the generic enum-constraint renderer.
Traces: mwaa.invoke-rest-api-method-refused-before-environment-lookup (HEAD, OPTIONS and FETCH all diverge the same way).

--- Cause 3 of 3: CreateEnvironment refuses a PluginsS3Path given without PluginsS3ObjectVersion ---
AWS: Smithy: CreateEnvironment.PluginsS3Path -> RelativePath (@length 0..1024) and PluginsS3ObjectVersion -> S3ObjectVersion (@length 0..1024) — NEITHER is @required and the model states no dependency between them. Recorded behavior: a request naming PluginsS3Path with no PluginsS3ObjectVersion is ACCEPTED; MWAA resolves the archive's current latest S3 object version and pins it, so the environment reaches AVAILABLE and GetEnvironment reports PluginsS3Path = the requested key and PluginsS3ObjectVersion = the version id of the newest object under that key at create time.
Emulator: refuses the request outright with HTTP 400 ValidationException "PluginsS3ObjectVersion is required when PluginsS3Path is specified." — a requirement neither the model nor AWS imposes.
Why: every caller that ships a plugins.zip without tracking its version id — the common case, and the form shown in the MWAA plugins documentation — cannot create an environment at all. The refusal blocks the whole create path, not just a field.
Fix: the CreateEnvironment handler's plugins validation and state — drop the cross-member requirement and have the handler resolve and store the latest object version for the given PluginsS3Path when no PluginsS3ObjectVersion is supplied.
Traces: mwaa.create-environment-without-plugins-version-pins-latest-object-version.

## Evidence
Cause 1 — expected vs actual Error.Message (code ValidationException, HTTP 400, in both cases):
  CreateEnvironment with a Teams map of 21 entries:
    expected: "1 validation error detected: Value '{crew-00=TeamConfig(sourceBucketArn=<arn>, dagS3Path=teams/crew-00), ... , crew-20=TeamConfig(sourceBucketArn=<arn>, dagS3Path=teams/crew-20)}' at 'teams' failed to satisfy constraint: Member must have length less than or equal to 20"
    actual:   "1 validation error detected: Value '21 entries' at 'teams' failed to satisfy constraint: Member must have length less than or equal to 20"
  UpdateEnvironment with Teams={"Remove": []}:
    expected: "1 validation error detected: Value '[]' at 'teams.remove' failed to satisfy constraint: Member must have length greater than or equal to 1"
    actual:   "1 validation error detected: Value '0 items' at 'teams.remove' failed to satisfy constraint: Member must have length greater than or equal to 1"
  UpdateEnvironment with 21 names in Teams.Remove:
    expected: "1 validation error detected: Value '[<name>, <name>, ... 21 names comma-separated]' at 'teams.remove' failed to satisfy constraint: Member must have length less than or equal to 20"
    actual:   "1 validation error detected: Value '21 items' at 'teams.remove' failed to satisfy constraint: Member must have length less than or equal to 20"
  (The team names and bucket ARNs above are whatever the request sent; the requirement is that the slot holds the rendered collection, not a count.)

Cause 2 — InvokeRestApi(Name=<absent environment>, Path="/dags", Method="HEAD"):
  expected: (400, "ValidationException", "This is not a valid HTTP method.")
  actual:   (400, "ValidationException", "1 validation error detected: Value 'HEAD' at 'method' failed to satisfy constraint: Member must satisfy enum value set: [GET, PUT, POST, PATCH, DELETE]")
  Same divergence for Method="OPTIONS" and Method="FETCH". The allowed five and a 65-character Path correctly reach the lookup and answer (404, "ResourceNotFoundException", "Environment not found").

Cause 3 — CreateEnvironment with PluginsS3Path="plugins.zip" and no PluginsS3ObjectVersion, against a versioned bucket holding two uploads of that key:
  expected: the call succeeds; after the environment becomes AVAILABLE, GetEnvironment reports PluginsS3Path="plugins.zip" and PluginsS3ObjectVersion = the version id of the SECOND (latest) upload.
  actual:   the call raises ValidationException (HTTP 400): "An error occurred (ValidationException) when calling the CreateEnvironment operation: PluginsS3ObjectVersion is required when PluginsS3Path is specified." The check cannot proceed past the create.

## Steps to Reproduce
Cause 1:
  a. CreateEnvironment with an otherwise valid request and a Teams map of 21 entries; read Error.Message — the Value '...' slot must hold the rendered map, not "21 entries".
  b. With botocore parameter validation disabled (so the service judges it), UpdateEnvironment(Name=<any name>, Teams={"Remove": []}) — the Value slot must be '[]', not '0 items'.
  c. Same client, UpdateEnvironment(Name=<any name>, Teams={"Remove": [21 names]}) — the Value slot must hold '[<name>, <name>, ...]', not '21 items'.
  Legal neighbours that must keep working: 20 Teams entries and a 20-name Teams.Remove pass validation and reach the environment lookup.
Cause 2:
  InvokeRestApi(Name=<a name no environment uses>, Path="/dags", Method="HEAD") and the same with "OPTIONS" and "FETCH": each must answer HTTP 400 / ValidationException / "This is not a valid HTTP method." before any environment lookup. Then the same call with each of GET, PUT, POST, PATCH, DELETE, and once with a 65-character Path, must answer HTTP 404 / ResourceNotFoundException / "Environment not found".
Cause 3:
  Create a versioned S3 bucket, put a "dags/" prefix and two different bodies under key "plugins.zip" (recording both version ids), create an execution role scoped to that bucket, then CreateEnvironment with AirflowVersion 2.11.0, EnvironmentClass mw1.micro, DagS3Path "dags", PluginsS3Path "plugins.zip" and NO PluginsS3ObjectVersion. The call must be accepted; wait for AVAILABLE and assert GetEnvironment reports PluginsS3ObjectVersion equal to the SECOND upload's version id.
Or re-replay the behavioral checks listed in trace_ids.
