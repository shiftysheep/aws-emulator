Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.log-class-and-reserved-name-refusals-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.log-class-and-reserved-name-refusals-rejected|_refused#35|AssertionError|raise AssertionError(f"the request was expected to be refused, yet AWS accepted it: {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 7f58b81c696ce698575f22a90828a81aa550edd8

# logs: CreateLogGroup accepts a reserved `aws:`-prefixed tag key with HTTP 200 instead of refusing it with InvalidParameterException

> _Note: this issue was identified against the code base at commit `7f58b81c696ce698575f22a90828a81aa550edd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLogGroup

## Description
Cause 1 of 1: CloudWatch Logs CreateLogGroup does not enforce the reserved `aws:` tag-key namespace — it creates the log group and answers 200 where AWS refuses the request.

AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328) models CreateLogGroup with input members logGroupName (@required, @length 1..512, @pattern ^[\.\-_/#A-Za-z0-9]+$) and tags (Tags map, @length 1..50, key TagKey @length 1..128 @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$), and binds the client error InvalidParameterException ("A parameter is specified incorrectly.", httpError 400). The TagKey pattern itself admits a colon, so the reserved-prefix rule is not expressible in the model: recorded behavior only — AWS reserves the `aws:`/`AWS:` tag namespace for its own use and refuses a user-supplied tag key in it. The recorded refusal is HTTP 400, error code `InvalidParameterException`, message `Tags starting with 'AWS:' are reserved for AWS use.` — that message is entirely fixed text for this error class (it names no request value, so nothing in it is substituted from the request or from state), and the check asserts it verbatim. The request need not otherwise be invalid: the log group name in the failing check is a perfectly legal name, and only the tag key is reserved.

Emulator: the same call is ACCEPTED. `CreateLogGroup(logGroupName=<valid name>, tags={"aws:x": "v"})` returns HTTP 200 with an empty body ({'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}) and the log group is created, so no error code and no message are produced at all. The emulator reaches this point having correctly served every earlier refusal in the same check (the DELIVERY-log-class retention refusal, the DELIVERY data-protection refusals, the INFREQUENT_ACCESS index-policy refusals and the empty-index-document refusal), so this is specifically a missing reserved-tag-namespace check on the tag map, not a generally missing validation layer.

Why: a client that relies on AWS rejecting reserved tag keys gets the opposite outcome — the group is created and silently carries a tag in the AWS-reserved namespace. Code that treats InvalidParameterException as the signal to strip or rename reserved keys (CDK/Terraform tag propagation, tagging policies, any wrapper that retries without the reserved key) never takes that branch, and the created resource then differs from what real AWS would hold, so the divergence escapes into subsequent reads and into teardown. Because the request succeeds, the emulator also leaves behind state (a log group) that AWS would never have created, which is the exact leak the check's "no refusal leaves state behind" assertion exists to catch.

Fix: the tag validation of the CreateLogGroup handler in the CloudWatch Logs service crate (service-com-amazonaws-cloudwatchlogs-logs-20140328) — reject any request whose tags map contains a key whose prefix is `aws:` (case-insensitive) with InvalidParameterException/400 and the message above, before any log group is inserted into state. The same reserved-namespace rule applies to the other tag-bearing entry points (TagResource / TagLogGroup), so it belongs in shared tag validation rather than inline in one handler.

Note on scope: because the check asserts the refusals in order, it is killed at this assertion, so the assertion that immediately follows it — CreateLogGroup under a reserved `aws/` name must be refused with InvalidParameterException and the message `Log groups starting with AWS/ are reserved for AWS.` — was never exercised and is NOT claimed here; re-replaying the listed check after the tag fix will reveal whether that one also diverges.

## Evidence
Failing check: logs.log-class-and-reserved-name-refusals-rejected (verdict: mismatch).

Expected (AWS, per the check and the recorded refusal):
  CreateLogGroup(logGroupName=<valid generated name>, tags={"aws:x": "v"})
  -> HTTP 400, Error.Code = "InvalidParameterException",
     Error.Message = "Tags starting with 'AWS:' are reserved for AWS use."
     and DescribeLogGroups(logGroupNamePrefix=<that name>) must contain no entry with that exact name.

Actual (emulator):
  HTTP 200, empty body, no Error member:
    {'ResponseMetadata': {'RequestId': '<per-run id>', 'HTTPStatusCode': 200,
     'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ..., 'content-length': '2'},
     'RetryAttempts': 0}}
  (the RequestId and date in the recorded response are per-run values and are not part of the requirement).

Assertion text from the replay:
  File "check_logs_log_class_and_reserved_name_refusals_rejected.py", line 135, in run
    got = _refused(lambda: logs.create_log_group(logGroupName=tagged, tags={"aws:x": "v"}))
  File "check_logs_log_class_and_reserved_name_refusals_rejected.py", line 55, in _refused
    raise AssertionError(f"the request was expected to be refused, yet AWS accepted it: {answer!r}")
  AssertionError: the request was expected to be refused, yet AWS accepted it: {...'HTTPStatusCode': 200...}

Smithy citation: CreateLogGroup.tags -> Tags (map, @length 1..50), key TagKey @length 1..128 @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$ (so `aws:x` satisfies the modelled pattern); modelled error InvalidParameterException, errorKind client, httpError 400.

No open issue covers this operation/cause: the open logs issues concern other causes (e.g. 20261220T141902Z-logs-4-net-new-causes-across-associatekmskey-getlogrecord..., 20261203T055052Z-logs-3-net-new-causes-createloganomalydetector-s-empty..., 20261222T235551Z-logs-an-insights-query-selecting-ptr-is-accepted...), none of which is CreateLogGroup tag-key validation.

## Steps to Reproduce
1. Boot the emulator and point a botocore `logs` client at it.
2. Pick a fresh, legal log group name, e.g. name = "sim2real-cls-tag-<suffix>" (matches ^[\.\-_/#A-Za-z0-9]+$).
3. Call CreateLogGroup(logGroupName=name, tags={"aws:x": "v"}).
   Expected: ClientError with HTTP 400, Code "InvalidParameterException", Message "Tags starting with 'AWS:' are reserved for AWS use.".
   Observed: HTTP 200 and an empty body; no exception is raised.
4. Call DescribeLogGroups(logGroupNamePrefix=name) and look for an entry whose logGroupName equals name.
   Expected: no such entry (the refusal left no state).
   Observed: the log group exists.
5. Equivalently, replay the suite check logs.log-class-and-reserved-name-refusals-rejected; it fails at the CreateLogGroup-with-`aws:`-tag assertion after passing every preceding log-class refusal.
