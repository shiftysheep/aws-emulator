Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3files.create-access-point-reused-client-token-rejected s3files.list-access-points-paged-walk-matches-unpaged-list s3files.put-synchronization-configuration-eleven-import-rules-rejected
Issue-Shape-Id: com.amazonaws.s3files#S3Files
Issue-Key: s3files.create-access-point-reused-client-token-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the create to be refused, but it succeeded: {result!r}")
Issue-Key: s3files.list-access-points-paged-walk-matches-unpaged-list|run#14|AssertionError|assert forged == ("ValidationException", "The provided pagination token is invalid."), (
Issue-Key: s3files.put-synchronization-configuration-eleven-import-rules-rejected|run#15|AssertionError|assert message == expected, f"eleven import rules refused with {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.s3files#S3Files
Issue-Trace-Services: com.amazonaws.s3files#S3Files
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3files: 3 net-new causes — CreateAccessPoint clientToken reuse is not refused, the invalid-pagination-token message is emulator-authored, and the importDataRules length violation summarises the list as "11 items"

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint, ListAccessPoints, PutSynchronizationConfiguration

## Description
Three distinct net-new root causes in the s3files emulator, all grounded in failing behavioral checks of this run. Each must be closed before submitting.

Scope note: the three other s3files failures in this run (create-access-point-invalid-root-directory-path-rejected, create-file-system-unknown-role-not-found, put-synchronization-configuration-multiple-expiration-rules-rejected) are marked OWNED by 20261022T204614Z-s3files-six-control-plane-fidelity-defects-missing-nested.md and are deliberately NOT part of this issue. That issue's Cause 2 is about CreateFileSystem's clientToken (a different operation from Cause 1 here) and its Cause 6 is about expirationDataRules (a different member from Cause 3 here); neither carries the replay keys below, so none of the three causes here is covered by it.

--- Cause 1 of 3: CreateAccessPoint's clientToken is not a single-use dedupe guard — a replay creates a second access point instead of 409 ConflictException ---
AWS: Smithy (com.amazonaws.s3files): CreateAccessPointRequest.clientToken targets ClientToken with @idempotencyToken, @length min 1 max 64, @pattern ^(.+)$; CreateAccessPoint models ConflictException (errorKind client, httpError 409) and is marked @idempotent. Recorded behavior: once a clientToken has been consumed by a successful CreateAccessPoint, any later CreateAccessPoint carrying that same token is refused with 409 ConflictException — both when the remaining parameters are IDENTICAL and when they DIFFER (it is a single-use guard, not an idempotent replay that returns the first result). The message is built from state and names the owning access point: fixed text "Access Point '" + <accessPointId of the access point that consumed the token> + "' already exists with this clientToken." — the id is the only variable part.
Emulator: both replays return HTTP 200 and CREATE a new access point. The identical replay answered 200 with a brand-new accessPointId (fsap-<hex>), status 'available', echoing the reused clientToken; the replay with a changed posixUser (uid/gid 2002) was likewise accepted. No conflict detection on clientToken at all.
Why: a client retrying a create after a timeout silently provisions duplicate access points on the same file system, and a client that treats 409 as "already created, reuse the named one" never receives it, so it leaks access points and uses the wrong accessPointId. The later assertion that the file system lists exactly the first access point can never hold.
Fix: CreateAccessPoint's handler/state must record consumed clientTokens (per file system/account) and refuse a reuse with ConflictException naming the owning accessPointId, in services/service-com-amazonaws-s3files-s3files/src/ops/create_access_point.rs and the service's state.
Traces: s3files.create-access-point-reused-client-token-rejected

--- Cause 2 of 3: the ListAccessPoints invalid-pagination-token refusal carries an internal diagnostic sentence instead of the service's fixed message ---
AWS: Smithy: ListAccessPoints is @paginated (inputToken/outputToken nextToken, pageSize maxResults, items accessPoints) with nextToken bound as an httpQuery String, and models ValidationException (errorKind client, httpError 400). Recorded behavior: a nextToken the service never issued is refused with 400 ValidationException and the FIXED sentence "The provided pagination token is invalid." — the whole message is fixed text, it embeds no value from the request.
Emulator: the same 400/ValidationException, but the message is "nextToken is not a token this service issued" — emulator-authored phrasing that names the member rather than AWS's sentence.
Why: a client or fixture that branches on the invalid-token reason (the common "restart the walk from the first page" path) matches nothing, and the surfaced text is internal wording rather than the service's API-surface message.
Fix: the pagination-token validation of this service's list operations must emit the service's fixed invalid-token sentence, in services/service-com-amazonaws-s3files-s3files/src/ops/list_access_points.rs (and the shared token decoder it calls).
Traces: s3files.list-access-points-paged-walk-matches-unpaged-list

--- Cause 3 of 3: the importDataRules max-length violation message summarises the rejected list as a count ("11 items") instead of rendering its elements ---
AWS: Smithy: PutSynchronizationConfigurationRequest.importDataRules targets ImportDataRuleList, required, @length min 1 max 10; a violation is the service-common ValidationException (errorKind client, httpError 400). The message is AWS's standard constraint-formatter template: fixed text "1 validation error detected: Value '" + <the rejected value, rendered element-wise> + "' at '" + <member path> + "' failed to satisfy constraint: Member must have length less than or equal to " + <the modeled max>. For a list of structures each element renders as ImportDataRule(prefix=..., trigger=..., sizeLessThan=...). The variable parts are the rendered value, the member path (importDataRules) and the limit (10); the recorded eleven-element list is one run's filler for the template, not part of it.
Emulator: same 400/ValidationException and same template, but substitutes a count summary for the value: "1 validation error detected: Value '11 items' at 'importDataRules' failed to satisfy constraint: Member must have length less than or equal to 10".
Why: the refusal no longer tells the caller WHICH values were rejected — the reason AWS embeds the value — so every list- and map-typed constraint message loses its diagnostic and clients that parse the offending value out of the message get a count.
Fix: the shared constraint-violation message formatter in this service's validation layer must render collection values element-wise (structure elements as Type(member=value, ...)), as it already does for scalars. This is the same formatter named by Cause 6 of the open issue 20261022T204614Z-s3files-six-control-plane-fidelity-defects-missing-nested.md (which covers only expirationDataRules); that issue does not carry this check's replay key, so closing it does not close this.
Traces: s3files.put-synchronization-configuration-eleven-import-rules-rejected

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 30/40 passed (75.0%); s3files 25/31 (81%), 6 failed, of which 3 are OWNED by an existing issue and skipped.

Cause 1 — [mismatch] s3files.create-access-point-reused-client-token-rejected
  Expected: ConflictException (409) with message "Access Point '<first accessPointId>' already exists with this clientToken." for BOTH the identical replay and the replay with a changed posixUser.
  Actual (check line 190, _refusal line 151): AssertionError: expected the create to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'accessPointArn': 'arn:aws:s3files:us-west-2:000000000000:file-system/fs-be58db698402f1a18/access-point/fsap-7eae1e486ec6988d8', 'accessPointId': 'fsap-7eae1e486ec6988d8', 'clientToken': 'sim2real-ap-token-2b22c2c541c0', 'status': 'available', 'posixUser': {'uid': 1001, 'gid': 1001}, 'rootDirectory': {'path': '/retry-safe'}, ...}. The ids, account and token in that dump are per-run values; the requirement is the 409 and the state-named message.

Cause 2 — [mismatch] s3files.list-access-points-paged-walk-matches-unpaged-list
  Expected (check line 200): ('ValidationException', 'The provided pagination token is invalid.')
  Actual: AssertionError: an unissued nextToken answered ('ValidationException', 'nextToken is not a token this service issued')

Cause 3 — [mismatch] s3files.put-synchronization-configuration-eleven-import-rules-rejected
  Expected (check line 232): "1 validation error detected: Value '[ImportDataRule(prefix=, trigger=ON_FILE_ACCESS, sizeLessThan=8192), ImportDataRule(prefix=lane01/, trigger=ON_DIRECTORY_FIRST_ACCESS, sizeLessThan=16384), ... , ImportDataRule(prefix=lane10/, trigger=ON_FILE_ACCESS, sizeLessThan=90112)]' at 'importDataRules' failed to satisfy constraint: Member must have length less than or equal to 10"
  Actual: "1 validation error detected: Value '11 items' at 'importDataRules' failed to satisfy constraint: Member must have length less than or equal to 10"

Model consulted: smithy_query operation CreateAccessPoint, ListAccessPoints, PutSynchronizationConfiguration in services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json (clientToken @idempotencyToken + ConflictException 409; ListAccessPoints @paginated + ValidationException 400; importDataRules @length 1..10 required).

## Steps to Reproduce
Boot the emulator and replay the three s3files checks in trace_ids, or reproduce directly (each step first creates a versioned, tagged S3 bucket plus an s3files role and a file system polled to 'available'):

Cause 1: token = <unique>; request = {fileSystemId: <fs>, clientToken: token, posixUser: {uid: 1001, gid: 1001}, rootDirectory: {path: '/retry-safe'}, tags: [...]}. create_access_point(**request) -> 200, note accessPointId and poll it to 'available'. Then (a) create_access_point(**request) again and (b) create_access_point(**request, posixUser={uid: 2002, gid: 2002}): observe HTTP 200 and a NEW accessPointId for each; expect 409 ConflictException "Access Point '<first id>' already exists with this clientToken." for both. Then list_access_points(fileSystemId=<fs>) must list only the first access point, and get_access_point on it must still read posixUser.uid 1001. Control: the same request under a fresh clientToken is accepted and yields a second access point.

Cause 2: list_access_points(fileSystemId=<fs>, nextToken='<a token the service never issued>') -> observe 400 ValidationException with message 'nextToken is not a token this service issued'; expect the message 'The provided pagination token is invalid.'

Cause 3: put_synchronization_configuration(fileSystemId=<fs>, expirationDataRules=[<one valid rule>], importDataRules=[11 rules: the required root rule with prefix '' plus lane01/..lane10/, triggers alternating ON_FILE_ACCESS / ON_DIRECTORY_FIRST_ACCESS, sizeLessThan increasing]) -> observe the ValidationException message rendering the list as '11 items'; expect the rejected list rendered element-wise as ImportDataRule(prefix=..., trigger=..., sizeLessThan=...) inside AWS's constraint template.
