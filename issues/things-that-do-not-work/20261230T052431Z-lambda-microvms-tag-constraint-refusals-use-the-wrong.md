Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-microvms.tag-value-outside-its-character-set-rejected lambda-microvms.untag-key-over-128-characters-rejected lambda-microvms.update-image-replay-with-same-client-token-rejected
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms.tag-value-outside-its-character-set-rejected|run#26|AssertionError|assert got == ("InvalidParameterValueException", (
Issue-Key: lambda-microvms.untag-key-over-128-characters-rejected|run#27|AssertionError|assert got == ("InvalidParameterValueException", (
Issue-Key: lambda-microvms.update-image-replay-with-same-client-token-rejected|_refusal#31|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 63352c8605b635babed176bb94b6862ba2440138

# lambda-microvms: tag-constraint refusals use the wrong error code and message shape, and UpdateMicrovmImage does not enforce clientToken replay

> _Note: this issue was identified against the code base at commit `63352c8605b635babed176bb94b6862ba2440138`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Three net-new root causes in the lambdamicrovms service, all grounded in failing behavioral checks. None is carried by an existing open issue: 20261229T135547Z-lambda-microvms-modeled-input-constraints-are-not-enforced covers TagResource answering 404 for an invalid tag KEY (validation ordering) and CreateMicrovmImage's unchecked codeArtifact.uri length, and 20261229T135547Z-lambda-microvms-400-404-error-bodies-and-the covers 400/404 body/errortype wording for other operations; here the emulator DOES refuse the call but with the wrong modeled error shape, and the third cause is an idempotency defect with no wording component at all.

Cause 1 of 3: TagResource refuses a tag value outside the tag character set with ValidationException and a per-member message instead of InvalidParameterValueException with the Lambda tagging map-constraint message.
AWS: Smithy com.amazonaws.lambdamicrovms#TagResource, POST /2017-03-31/tags/{Resource}, success code 204; modeled errors include InvalidParameterValueException (errorKind=client, @httpError 400) and ValidationException (@httpError 400). Input member Tags targets the map Tags whose value targets TagValue with @length min 0 max 256 and @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$. A value containing a character outside that class (e.g. '!') violates the map-value constraint, and AWS refuses the request with HTTP 400, error code InvalidParameterValueException, message "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]", and stores nothing. Fixed text: the error-count prefix "1 validation error detected: Value ", " at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [", the three constraint clauses restating the model's TagValue length bounds and pattern, and the closing "]". Variable text: only the rendered tag map '{<key>=<value>}', taken verbatim from the request's Tags entry; the particular key/value in any one run is a filler, not part of the requirement.
Emulator: answers error code 'ValidationException' with message "1 validation error detected: Value 'sim2real!value' at 'tags.sim2real-grammar' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)" — i.e. the wrong modeled error shape, the bare value instead of the rendered '{key=value}' map, the member path 'tags.<key>' instead of 'tags', and a single pattern clause instead of the bracketed 'Map value must satisfy constraint: [...]' clause list.
Why: a client catching lambda-microvms' InvalidParameterValueException for a malformed tag never sees it; botocore raises the generic ValidationException, so handlers keyed on the modeled tagging error (retry-with-sanitized-tags, user-facing "tag rejected" paths) never fire, and any code that parses the message to learn which parameter and which constraint failed reads a member path AWS never emits.
Emulator check: lambda-microvms.tag-value-outside-its-character-set-rejected.
Fix: TagResource's input validation / error mapping in the lambdamicrovms service crate — tag map violations must be rendered as InvalidParameterValueException (400) with the map-constraint message template above, not as the generic per-member ValidationException.

Cause 2 of 3: UntagResource refuses an over-length tag key with ValidationException and a per-member message instead of InvalidParameterValueException with the tagKeys list-constraint message.
AWS: Smithy com.amazonaws.lambdamicrovms#UntagResource, DELETE /2017-03-31/tags/{Resource}, success code 204; modeled errors include InvalidParameterValueException (@httpError 400). Input member TagKeys (httpQuery 'tagKeys') targets TagKeyList whose member targets TagKey with @length min 1 max 128 and @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$. A 129-character key exceeds the maximum, and AWS refuses with HTTP 400, code InvalidParameterValueException, message "1 validation error detected: Value '[<key>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]", removing nothing. Fixed text: the count prefix, " at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [", the three clauses restating TagKey's bounds and pattern, and "]". Variable text: only the rendered key list '[<key>]', taken from the request's tagKeys.
Emulator: answers 'ValidationException' with message "1 validation error detected: Value '<the 129-character key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" — wrong error code, the bare key instead of the rendered list, the member path 'tagKeys.1.member' instead of 'tagKeys', and only the length clause instead of the bracketed clause list.
Why: same as cause 1 for the untag direction — the modeled tagging error is unreachable, and a client cannot tell from the emulator's error that the whole tagKeys parameter was rejected.
Emulator check: lambda-microvms.untag-key-over-128-characters-rejected.
Fix: UntagResource's input validation / error mapping in the lambdamicrovms service crate, sharing the tag-constraint renderer with TagResource (cause 1).

Cause 3 of 3: UpdateMicrovmImage accepts a replay of a request that reuses an already-used clientToken, building another image version instead of refusing it.
AWS: Smithy com.amazonaws.lambdamicrovms#UpdateMicrovmImage, PUT /2025-09-09/microvm-images/{imageIdentifier}, success code 200, modeled error ValidationException (errorKind=client, @httpError 400); input member clientToken targets String with @length min 1 max 128 and carries @idempotencyToken. Recorded behavior (AWS, per the check and the published UpdateMicrovmImage reference): a second UpdateMicrovmImage that reuses a clientToken already consumed by a completed update is refused with HTTP 400, code ValidationException, message "The provided clientToken was used with different request parameters." — a fixed string with no variable parts — even when every other parameter is byte-identical to the original call, and no new image version is created; only a request carrying a fresh token builds a further version.
Emulator: answers HTTP 200 with a full UpdateMicrovmImage body (state 'UPDATING', a populated imageVersion) for the replayed request, i.e. the client token is not recorded or not consulted, so the replay is treated as a brand-new update.
Why: a client that retries an update after a timeout or a dropped connection — the exact case an idempotency token exists for — silently triggers a second build on the emulator. The image accumulates versions AWS would not have, ListMicrovmImageVersions disagrees with AWS about how many versions exist, and the client's ValidationException-on-replay path (and any convergence logic built on it) is never exercised.
Emulator check: lambda-microvms.update-image-replay-with-same-client-token-rejected.
Fix: UpdateMicrovmImage's handler and its idempotency state in the lambdamicrovms service crate — persist each consumed clientToken with the request it was used for, and refuse a reuse with ValidationException/400 and the fixed message above before any new version is created.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replay against this checkout: lambda-microvms 40/43 (3 failed); all three failures below are the lambda-microvms service.

Cause 1 — check lambda-microvms.tag-value-outside-its-character-set-rejected [mismatch]:
  AssertionError: TagResource with value 'sim2real!value' answered ('ValidationException', "1 validation error detected: Value 'sim2real!value' at 'tags.sim2real-grammar' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)")
  Expected (AWS): ('InvalidParameterValueException', "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]")
  Actual (emulator): generic ValidationException, bare value, member path 'tags.<key>', single pattern clause.
  (The key 'sim2real-grammar' and value 'sim2real!value' are this run's fillers of the message template.)

Cause 2 — check lambda-microvms.untag-key-over-128-characters-rejected [mismatch]:
  AssertionError: UntagResource with a 129-character key answered ('ValidationException', "1 validation error detected: Value '<129-char key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128")
  Expected (AWS): ('InvalidParameterValueException', "1 validation error detected: Value '[<key>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]")
  Actual (emulator): generic ValidationException, bare key, member path 'tagKeys.1.member', length clause only.
  Note the 128-character key at the limit IS accepted and stored by the emulator, so only the over-limit refusal diverges.

Cause 3 — check lambda-microvms.update-image-replay-with-same-client-token-rejected [mismatch]:
  AssertionError: expected a refusal, the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'imageArn': 'arn:aws:lambda:<region>:<account>:microvm-image:<name>', 'state': 'UPDATING', 'description': 'second revision', 'imageVersion': '2.0', ...}
  Expected (AWS): 400 ValidationException, message "The provided clientToken was used with different request parameters.", and no additional image version.
  Actual (emulator): HTTP 200 and a further update accepted for the replayed, byte-identical request.
  (ARNs, names, versions and timestamps in the captured body are per-run values, not requirements.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a lambda-microvms client at its data listener (plus s3/iam for the prerequisites each check creates).
2. Cause 1: create a microvm image and wait for state CREATED, then call TagResource(Resource=<image arn>, Tags={'sim2real-grammar': 'sim2real!value'}). Observe error code ValidationException with message "... Value 'sim2real!value' at 'tags.sim2real-grammar' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."; AWS answers 400 InvalidParameterValueException with "1 validation error detected: Value '{sim2real-grammar=sim2real!value}' at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]". Re-run with the in-set value 'sim2real@value' to confirm the accept path is fine.
3. Cause 2: on the same image, TagResource a 128-character key (accepted), then call UntagResource(Resource=<image arn>, TagKeys=[<that key>+'x'], i.e. 129 characters). Observe ValidationException with member path 'tagKeys.1.member'; AWS answers 400 InvalidParameterValueException naming 'tagKeys' with the bracketed constraint list.
4. Cause 3: create an image, wait for CREATED, then call UpdateMicrovmImage with a clientToken and a changed codeArtifact; after it returns, call UpdateMicrovmImage again with the identical request dict (same clientToken). Observe HTTP 200 and a new version; AWS answers 400 ValidationException "The provided clientToken was used with different request parameters." and ListMicrovmImageVersions still shows only the two versions built so far. Repeat with a fresh clientToken to confirm a new token must still build a version.
5. Or re-replay the behavioral checks named in trace_ids.
