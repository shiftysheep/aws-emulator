Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.unqualified-invoke-of-managed-instances-function-runs-latest-published lambda.update-function-code-publish-to-latest-published-leaves-zip-function-unpublished lambda.invoke-malformed-request-id-header-rejected-before-the-handler-runs lambda.invoke-reused-request-id-header-runs-the-handler-each-time lambda.invoke-version-qualifier-with-leading-zero-rejected lambda.log-tail-byte-cut-replaces-split-character-bytes lambda.image-settings-at-documented-16kb-quota-rejected lambda.managed-instances-version-past-30-minute-timeout-serves-sync-and-async-invoke lambda.pending-vpc-function-refuses-event-invoke-but-queues-invoke-async-rejected lambda.update-configuration-body-over-5120-bytes-rejected-before-env-limit lambda.streamed-response-200-mib-delivered-intact-one-byte-over-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|PublishVersion|NotImplemented
Issue-Key: lambda|UpdateFunctionCode|NotImplemented
Issue-Key: lambda.invoke-malformed-request-id-header-rejected-before-the-handler-runs|run#21|AssertionError|assert named == chosen, f"Invoke named request id {named!r}, not the {chosen!r} the caller sent"
Issue-Key: lambda.invoke-reused-request-id-header-runs-the-handler-each-time|run#18|AssertionError|assert named == chosen, f"the {mark} Invoke named request id {named!r}, not {chosen!r}"
Issue-Key: lambda.invoke-version-qualifier-with-leading-zero-rejected|_rejection#16|AssertionError|raise AssertionError(f"the call should have been refused; it returned {out!r}")
Issue-Key: lambda.log-tail-byte-cut-replaces-split-character-bytes|run#7|AssertionError|assert orphans == expected_orphans, (
Issue-Key: lambda.image-settings-at-documented-16kb-quota-rejected|_error#29|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {answer!r}")
Issue-Key: lambda.managed-instances-version-past-30-minute-timeout-serves-sync-and-async-invoke|run#56|AssertionError|assert 0 < body["left_ms"] <= _SYNC_CEILING_MS, (
Issue-Key: lambda.pending-vpc-function-refuses-event-invoke-but-queues-invoke-async-rejected|_refusal#31|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: lambda.update-configuration-body-over-5120-bytes-rejected-before-env-limit|run#21|AssertionError|assert got == _CEILING, f"a {_OVERSIZED_ENV}-byte environment update drew {got!r}"
Issue-Key: lambda.streamed-response-200-mib-delivered-intact-one-byte-over-rejected|_drain#11|Timeout|resp = lam.invoke_with_response_stream(FunctionName=fn, Payload=json.dumps({"bytes": total}))
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda: 9 causes in the invoke and configuration surfaces — PublishTo=LATEST_PUBLISHED is unimplemented, caller request ids are ignored, and the image-config, qualifier, log-tail, timeout-ceiling, Pending-state and request-body limits are unenforced

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Nine net-new root causes under ### lambda, in the invoke path and the function-configuration limits. Each is numbered with its own failing check ids.

Cause 1 of 9: PublishTo=LATEST_PUBLISHED is a stub on both operations that accept it.
AWS: Smithy: PublishVersion.PublishTo and UpdateFunctionCode.PublishTo target the enum FunctionVersionLatestPublished, and the response shapes admit the $LATEST.PUBLISHED qualifier (NamespacedFunctionName / NameSpacedFunctionArn patterns include '(\\$LATEST(\\.PUBLISHED)?)'). The calls are modelled and answer a FunctionConfiguration (201 / 200); for a ZIP function an UpdateFunctionCode with PublishTo=LATEST_PUBLISHED leaves the function unpublished rather than minting a numbered version.
Emulator: both answer 'An error occurred (NotImplemented) ... operation <PublishVersion|UpdateFunctionCode> with PublishTo=LATEST_PUBLISHED is scaffolded but not implemented in this emulator'. (These checks are NOT marked ALREADY FILED in the replay report, so no stub issue covers them: the operations themselves are implemented and only this member's path is a stub.)
Why: the whole $LATEST.PUBLISHED mechanism — including unqualified invokes of managed-instances functions, which must run the latest published version — is unreachable.
Fix: implement the PublishTo=LATEST_PUBLISHED path in the PublishVersion and UpdateFunctionCode handlers and in the version state they write.
Traces: lambda.unqualified-invoke-of-managed-instances-function-runs-latest-published, lambda.update-function-code-publish-to-latest-published-leaves-zip-function-unpublished.

Cause 2 of 9: the request id the caller supplies on Invoke is ignored.
AWS: recorded behavior only. A caller-supplied request id on Invoke becomes the invocation's request id: the handler's context reports exactly the id the caller sent, a reused id runs the handler again under that same id, and a MALFORMED id is refused before the handler runs.
Emulator: every Invoke mints its own id — the handler reports an emulator-generated UUID instead of the one the caller sent, on both the well-formed and the reused call, so neither the honouring nor the malformed-id refusal can be observed.
Why: a client that correlates its own request id with the invocation (tracing, idempotency bookkeeping) can never match the two, and a malformed id is silently accepted.
Fix: the Invoke front door — carry the caller's request id into the invocation context, and validate its shape before dispatching the handler.
Traces: lambda.invoke-malformed-request-id-header-rejected-before-the-handler-runs, lambda.invoke-reused-request-id-header-runs-the-handler-each-time.

Cause 3 of 9: a numeric qualifier with a leading zero is invoked instead of refused.
AWS: Smithy: Invoke.Qualifier targets NumericLatestPublishedOrAliasQualifier, and a version is Version @pattern ^(\\$LATEST|[0-9]+)$; recorded behavior shows AWS refuses the qualifier '01' as an invalid version/alias rather than normalising it to version 1 (ValidationException/ResourceNotFoundException, 400/404).
Emulator: Invoke with Qualifier='01' answers 200 with x-amz-executed-version: 1, i.e. the leading zero is stripped and version 1 runs.
Why: a client with a formatting bug silently invokes a version it did not name; qualifier identity is not canonical.
Fix: qualifier parsing/validation in the Invoke handler — refuse a numeric qualifier that is not the canonical decimal form.
Traces: lambda.invoke-version-qualifier-with-leading-zero-rejected.

Cause 4 of 9: the tail log cut mid-character does not insert replacement marks.
AWS: recorded behavior only. LogResult (base64 of the last 4 KB of the invocation log) is cut on a BYTE boundary; when the cut splits a multi-byte UTF-8 character, the orphaned bytes at the start of the tail are rendered as U+FFFD replacement characters — one mark per orphaned byte.
Emulator: the tail starts with the intact multi-byte sequence and shows 0 replacement marks, so the tail was cut on a character boundary instead of a byte boundary.
Why: a client measuring the 4 KB tail or reproducing AWS's exact tail bytes gets a different document; the log boundary is not byte-faithful.
Fix: the LogResult tail construction in the Lambda invoke logging path — cut at the byte limit and decode the remainder with replacement.
Traces: lambda.log-tail-byte-cut-replaces-split-character-bytes.

Cause 5 of 9: CreateFunction accepts an ImageConfig at the documented 16 KB quota.
AWS: an image function's combined ImageConfig (EntryPoint, Command, WorkingDirectory) is capped at the documented 16 KB; a request at/over that quota is REFUSED with InvalidParameterValueException (client, HTTP 400) and no function is created.
Emulator: the CreateFunction answers 201 with the oversized ImageConfigResponse echoed back (content-length 17275) and the function in State Pending.
Why: a client can create a function AWS would never admit, and discovers the quota only when something downstream fails.
Fix: ImageConfig size validation in the CreateFunction/UpdateFunctionConfiguration handlers.
Traces: lambda.image-settings-at-documented-16kb-quota-rejected.

Cause 6 of 9: a managed-instances function's synchronous invoke is given the full 90-minute budget instead of the 30-minute synchronous ceiling.
AWS: a function configured past the 30-minute mark (Timeout up to 5400 s per the model) still has its SYNCHRONOUS invocations capped at the 30-minute synchronous ceiling — the handler's remaining-time budget at the start of a RequestResponse invoke is at most 1 800 000 ms — while asynchronous invocations get the configured timeout.
Emulator: the handler reports 5 399 999 ms remaining on the synchronous invoke, i.e. the configured timeout is used for both modes.
Why: a handler that paces itself against context remaining-time will overrun the real synchronous ceiling and be killed in AWS while it looks fine here.
Fix: the per-mode deadline computation in the Lambda invoke path.
Traces: lambda.managed-instances-version-past-30-minute-timeout-serves-sync-and-async-invoke.

Cause 7 of 9: an Event invoke of a function still in State Pending (VPC) is queued instead of refused.
AWS: a function whose State is Pending because its VPC ENIs are still being provisioned REFUSES an Invoke with InvocationType=Event — ResourceConflictException (client, HTTP 409) naming the function and its pending state — while InvokeAsync (the legacy path) is queued.
Emulator: the Event invoke answers HTTP 202 with StatusCode 202, so the differential between the two paths is lost.
Why: a client that relies on the Event refusal to wait for the function to become Active instead enqueues work against a function that cannot yet run, and loses it.
Fix: the function-state guard in the Invoke handler for InvocationType=Event.
Traces: lambda.pending-vpc-function-refuses-event-invoke-but-queues-invoke-async-rejected.

Cause 8 of 9: UpdateFunctionConfiguration applies the environment-variable limit before the request-body ceiling.
AWS: an UpdateFunctionConfiguration whose BODY exceeds the 5120-byte request ceiling is refused for THAT reason, before the 4 KB environment-variable limit is ever evaluated; the refusal names the request-size ceiling.
Emulator: a 5200-byte environment update is refused ('InvalidParameterValueException', 'Lambda was unable to configure your environment variables because the environment variables you have provided exceeded the 4KB limit. Measured size: 5200 bytes') — the env-var message, not the request-body one.
Why: a client is told to shrink its environment when the actual rejection is the request size, and takes the wrong corrective action; the two limits are indistinguishable.
Fix: the validation order in the UpdateFunctionConfiguration handler — enforce the request-body ceiling first and word its refusal accordingly.
Traces: lambda.update-configuration-body-over-5120-bytes-rejected-before-env-limit.

Cause 9 of 9: the 200 MiB streamed-response boundary never settles.
AWS: a response-streaming invoke delivers a 200 MiB payload intact, and one byte more is refused; both legs complete well inside the check budget.
Emulator: the check is killed at its 60 s cap with no leg graded ('Check timed out after 60.0s'), so neither the intact delivery nor the over-limit refusal is produced. Nothing in this check depends on a live account or a per-run value.
Why: the documented streaming size boundary cannot be relied on at all — large streamed responses neither complete nor are refused.
Fix: the response-streaming path of InvokeWithResponseStream (payload accumulation and the size-limit refusal).
Traces: lambda.streamed-response-200-mib-delivered-intact-one-byte-over-rejected.

## Evidence
Cause 1: botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the PublishVersion operation: operation PublishVersion with PublishTo=LATEST_PUBLISHED is scaffolded but not implemented in this emulator — and the same text for UpdateFunctionCode.
Cause 2: AssertionError: Invoke named request id '<generated-uuid>', not the '<caller-uuid>' the caller sent; AssertionError: the first Invoke named request id '<generated-uuid>', not '<caller-uuid>'.
Cause 3: AssertionError: the call should have been refused; it returned HTTPStatusCode 200 with 'x-amz-executed-version': '1', 'ExecutedVersion': '1' for Qualifier='01'.
Cause 4: AssertionError: a cut leaving 1 byte(s) of a split character showed 0 replacement mark(s); the tail starts b'\xe2\x82\xac\xe2\x82\xac\xe2\x82\xac\xe2\x82\xac'.
Cause 5: AssertionError: expected a refusal, but the call succeeded: HTTPStatusCode 201, PackageType 'Image', ImageConfigResponse echoing the at-quota EntryPoint/Command, State 'Pending'.
Cause 6: AssertionError: a synchronous invocation started with 5399999 ms left; the synchronous ceiling is 1800000 ms.
Cause 7: AssertionError: expected a refusal, the call answered HTTPStatusCode 202 / StatusCode 202 for InvocationType='Event' on a Pending (VPC) function.
Cause 8: AssertionError: a 5200-byte environment update drew ('InvalidParameterValueException', 'Lambda was unable to configure your environment variables because the environment variables you have provided exceeded the 4KB limit. Measured size: 5200 bytes').
Cause 9: Error: Check timed out after 60.0s.

## Steps to Reproduce
Cause 1: call PublishVersion / UpdateFunctionCode with PublishTo=LATEST_PUBLISHED.
Cause 2: Invoke with a caller-chosen request id header and read the handler context's request id; repeat the id; then send a malformed one.
Cause 3: publish version 1 and Invoke with Qualifier='01'.
Cause 4: invoke with LogType=Tail on a handler logging multi-byte characters so the 4 KB tail cuts mid-character; decode LogResult.
Cause 5: CreateFunction with PackageType=Image and an ImageConfig at the 16 KB quota.
Cause 6: configure a function Timeout beyond 30 minutes and invoke it synchronously, reporting context remaining time.
Cause 7: create a VPC-attached function and Invoke with InvocationType=Event while State is Pending.
Cause 8: UpdateFunctionConfiguration with a ~5200-byte Environment payload.
Cause 9: InvokeWithResponseStream a handler streaming 200 MiB, then 200 MiB + 1 byte.
