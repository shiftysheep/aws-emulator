Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.inactive-api-key-ingest-rejected-while-sibling-key-ingests logs.kms-log-group-api-key-ingest-ignores-user-kms-deny-but-bearer-deny-rejected logs.syslog-tcp-message-over-64-kib-not-stored-rejected logs.transformed-group-stores-event-over-512-kib-untransformed logs.grok-ip-five-captures-split-ingested-event-sixth-refused logs.grok-ipv6-five-captures-kept-sixth-rejected logs.destination-policy-naming-a-role-arn-principal-rejected logs.get-log-object-field-stream-returns-full-oversized-otlp-field logs.get-log-object-masked-read-of-large-object-not-found-rejected logs.get-log-object-pointer-after-log-group-delete-rejected logs.get-log-record-cut-short-pointer-not-found-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.inactive-api-key-ingest-rejected-while-sibling-key-ingests|run#26|AssertionError|assert refusal == {"Context": None,
Issue-Key: logs.kms-log-group-api-key-ingest-ignores-user-kms-deny-but-bearer-deny-rejected|_post_until#36|AssertionError|raise AssertionError(f"{what}: last answer was status {status!r}, body {body[:200]!r}")
Issue-Key: logs.syslog-tcp-message-over-64-kib-not-stored-rejected|run#45|AssertionError|assert time.monotonic() < deadline, f"stored so far: {[len(v) for v in controls.values()]!r}"
Issue-Key: logs.transformed-group-stores-event-over-512-kib-untransformed|run#31|AssertionError|assert seen == expected, (
Issue-Key: logs.grok-ip-five-captures-split-ingested-event-sixth-refused|_refused_with#13|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: logs.grok-ipv6-five-captures-kept-sixth-rejected|_refused#18|AssertionError|raise AssertionError(f"expected a refusal, the call returned {accepted!r}")
Issue-Key: logs.destination-policy-naming-a-role-arn-principal-rejected|_refusal#28|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {answer!r}")
Issue-Key: logs.get-log-object-field-stream-returns-full-oversized-otlp-field|run#12|AssertionError|assert status == 200, f"OTLP POST answered HTTP {status}: {answer[:300]!r}"
Issue-Key: logs.get-log-object-masked-read-of-large-object-not-found-rejected|run#18|AssertionError|assert first == _PAYLOAD.encode() + b"\n", (
Issue-Key: logs.get-log-object-pointer-after-log-group-delete-rejected|run#18|AssertionError|assert content == _PAYLOAD.encode() + b"\n", (
Issue-Key: logs.get-log-record-cut-short-pointer-not-found-rejected|run#21|AssertionError|assert found, f"the refusal message carries no lookup id: {text!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# logs ingest and large-object paths: 10 causes — API-key refusal body, bearer-token Deny, syslog TCP delivery, the 512 KiB transformer bypass, grok pattern caps, destination-policy principal, OTLP size limit and GetLogObject pointers

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLogEvents

## Description
Ten net-new root causes on the CloudWatch Logs ingest and large-object read paths. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328) is cited per cause; where the model says nothing, the recorded response is quoted.

Cause 1 of 10: the inactive-API-key refusal body uses the wrong member names.
AWS: an ingest with an Inactive CloudWatch Logs API key answers HTTP 403 with the JSON body {"Context": null, "Message": "Authentication failed: Please make sure your API Key is valid."} — the sentence is fixed text, and both member names are capitalised.
Emulator: the 403 body is {"message": "Authentication failed: Please make sure your API Key is valid."} — the `Context` member is missing and `Message` is lower-cased.
Fix: the refusal serializer on the API-key ingest endpoint.
Traces: logs.inactive-api-key-ingest-rejected-while-sibling-key-ingests.

Cause 2 of 10: an explicit Deny on logs:CallWithBearerToken is not enforced.
AWS: an API-key (bearer-token) ingest by a principal denied logs:CallWithBearerToken is refused; the user's KMS Deny is irrelevant to it.
Emulator: the Deny never refused the key — the last answer was HTTP 200 with body '{}'.
Fix: the bearer-token authorization check on the API-key ingest path.
Traces: logs.kms-log-group-api-key-ingest-ignores-user-kms-deny-but-bearer-deny-rejected.

Cause 3 of 10: syslog-over-TCP messages are never stored.
AWS: with PutSyslogConfiguration bound to a VPC endpoint, a 64 KiB syslog message is stored whole, a message one byte longer is never stored, and a short message sent after it on a new connection is stored as sent.
Emulator: nothing is ever stored — the at-limit and trailing control messages both stayed at 0 events for the whole budget, so the over-limit assertion is never even reachable.
Fix: the syslog ingest path behind PutSyslogConfiguration (delivery into the configured log group).
Traces: logs.syslog-tcp-message-over-64-kib-not-stored-rejected.

Cause 4 of 10: a transformer is applied to an event over the 512 KiB transformation limit.
AWS: a log group with a transformer transforms events up to the limit and stores a larger event untransformed.
Emulator: both the 4096-byte and the 589824-byte event came back carrying the transformer's added key ('through-pipeline'), so the oversized event was transformed too.
Fix: the size gate in the transformer stage of the PutLogEvents ingest path.
Traces: logs.transformed-group-stores-event-over-512-kib-untransformed.

Cause 5 of 10: the grok pattern-usage cap is not enforced by PutTransformer.
AWS: a grok processor may use a given pattern at most five times; a sixth use is refused with InvalidParameterException and `Pattern '<pattern>' is used more than the allowed limit of 5 times` — fixed text apart from the pattern name taken from the request — and the stored transformer is left unchanged.
Emulator: HTTP 200 with an empty body for both the sixth IP capture and the sixth IPv6 capture.
Fix: the grok pattern-count validation in the PutTransformer handler.
Traces: logs.grok-ip-five-captures-split-ingested-event-sixth-refused, logs.grok-ipv6-five-captures-kept-sixth-rejected.

Cause 6 of 10: PutDestinationPolicy accepts a Principal naming an IAM role ARN.
AWS: a destination access policy grants accounts only; a Principal holding a role ARN is refused with InvalidParameterException and `Principal section of policy contains ARN instead of account ID: <arn>` (fixed text plus the ARN from the request), nothing is stored, and the role's PutSubscriptionFilter stays refused.
Emulator: HTTP 200 with an empty body, so the policy is stored.
Fix: the policy-document validation in the PutDestinationPolicy handler.
Traces: logs.destination-policy-naming-a-role-arn-principal-rejected.

Cause 7 of 10: the OTLP ingest endpoint applies the PutLogEvents event-size limit to an OTLP field.
AWS: an OTLP log record carrying an oversized field is accepted and GetLogObject's field stream returns the full field.
Emulator: the OTLP POST answers HTTP 400 with `Log event too large: 3300105 bytes exceeds limit of 1048576`.
Fix: the size validation on the OTLP ingest endpoint (the per-event limit does not govern an OTLP field).
Traces: logs.get-log-object-field-stream-returns-full-oversized-otlp-field.

Cause 8 of 10: a masked GetLogObject read of a large object returns the unmasked bytes.
AWS: the masked read of that object is refused as not found, and only the explicitly unmasked read returns content.
Emulator: the unmasked read returned 103112 bytes (tail b'MMMM...'), i.e. the object is served where AWS refuses.
Fix: the masking/not-found handling in the GetLogObject handler.
Traces: logs.get-log-object-masked-read-of-large-object-not-found-rejected.

Cause 9 of 10: a GetLogObject pointer survives its log group's deletion.
AWS: after DeleteLogGroup the pointer is refused as not found.
Emulator: the object still holds its 153117 bytes (head and tail b'LLLL...').
Fix: pointer invalidation in the log-object state when a log group is deleted.
Traces: logs.get-log-object-pointer-after-log-group-delete-rejected.

Cause 10 of 10: the cut-short-pointer refusal carries no lookup id.
AWS: GetLogRecord with a truncated pointer is refused with a message naming the lookup id it could not resolve.
Emulator: `InvalidParameter Unable to deserialize token` — no lookup id at all.
Fix: the pointer-decoding diagnostic in the GetLogRecord handler.
Traces: logs.get-log-record-cut-short-pointer-not-found-rejected.

Why (all causes): ingest authorization and size rules are not applied, so events AWS refuses are stored (and vice versa), and a client that parses the refusal body or relies on a pointer being invalidated reads values AWS never produces — including data a masked read must not return.

## Evidence
Cause 1: "the inactive key's refusal body was {'message': 'Authentication failed: Please make sure your API Key is valid.'}" (expected {'Context': None, 'Message': 'Authentication failed: Please make sure your API Key is valid.'}).
Cause 2: "a Deny on logs:CallWithBearerToken never refused the API key: last answer was status 200, body '{}'".
Cause 3: "stored so far: [0, 0]".
Cause 4: "(length, added key) per event were [('4096', 'through-pipeline'), ('589824', 'through-pipeline')]; expected only the small event transformed".
Cause 5: "expected a refusal, the call returned {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}" for both the sixth IP and sixth IPv6 capture (expected ('InvalidParameterException', "Pattern 'IP' is used more than the allowed limit of 5 times")).
Cause 6: "the call was expected to be refused, but it returned {'ResponseMetadata': {... 'HTTPStatusCode': 200 ..., 'content-length': '2' ...}}" (expected ('InvalidParameterException', 'Principal section of policy contains ARN instead of account ID: <role arn>')).
Cause 7: "OTLP POST answered HTTP 400: b'\\x08\\x03\\x12;Log event too large: 3300105 bytes exceeds limit of 1048576'".
Cause 8: "the unmasked read returned 103112 bytes, tail b'MMMMMMMMMMMMMMMMMMMM'".
Cause 9: "the object holds 153117 bytes, head b'LLLLLLLLLLLLLLLLLLLL' tail b'LLLLLLLLLLLLLLLLLLLL'".
Cause 10: "the refusal message carries no lookup id: 'InvalidParameter Unable to deserialize token'".

## Steps to Reproduce
1. iam:CreateServiceSpecificCredential twice for a logs API-key user, set one Inactive, and ingest with it — the 403 body uses {'message': ...}; add an explicit Deny on logs:CallWithBearerToken and ingest again — HTTP 200.
2. logs:PutSyslogConfiguration against a VPC endpoint and send 64 KiB / 64 KiB+1 / short syslog messages over TCP — nothing is ever stored.
3. logs:PutTransformer on a group, then PutLogEvents a 4 KiB and a 576 KiB event — both are transformed.
4. logs:PutTransformer with a grok processor using the IP (then IPV6) pattern six times — accepted with 200.
5. logs:PutDestinationPolicy with a Principal holding a role ARN — accepted with 200.
6. POST an OTLP log record with an oversized field to the OTLP endpoint — HTTP 400 'Log event too large'.
7. GetLogObject with a masked read of a large object, with a pointer after DeleteLogGroup, and GetLogRecord with a truncated pointer.
