Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__network-firewall.firewall-create-and-delete-refusals-audited-with-their-codes-rejected cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome cloudtrail__network-firewall.rule-group-create-tag-delete-audit-names-the-group-response-arn cloudtrail__network-firewall.rule-group-update-with-superseded-token-audited-rejected
Issue-Key: cloudtrail__network-firewall.firewall-create-and-delete-refusals-audited-with-their-codes-rejected|run#16|KeyError|created_policy_id = made["ResponseMetadata"]["RequestId"]
Issue-Key: network-firewall|CreateFirewall|InvalidRequestException
Issue-Key: cloudtrail__network-firewall.rule-group-create-tag-delete-audit-names-the-group-response-arn|run#15|KeyError|"CreateRuleGroup": made["ResponseMetadata"]["RequestId"],
Issue-Key: cloudtrail__network-firewall|UpdateRuleGroup|InvalidTokenException
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# cloudtrail__network-firewall: Network Firewall responses carry no x-amzn-RequestId, so ResponseMetadata.RequestId is absent on every success and every refusal

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewall

## Description
Cause 1 of 1: the Network Firewall surface serves no request id, so a caller cannot correlate a call with its CloudTrail record.

AWS: Network Firewall is an awsJson1_0 service (Smithy: com.amazonaws.networkfirewall#NetworkFirewall). Every AWS response — a 200 and a modelled 400 alike — carries the `x-amzn-RequestId` response header, which botocore surfaces as `response["ResponseMetadata"]["RequestId"]` on a success and as `exc.response["ResponseMetadata"]["RequestId"]` on a ClientError. The recorded behavior shows that value is a lowercase UUID of the form `[0-9a-f]{8}-([0-9a-f]{4}-){3}[0-9a-f]{12}`, and that the same value appears as the `requestID` of the CloudTrail management event the call produces (source `network-firewall.amazonaws.com`). The id itself is a per-run value and is NOT a requirement; the PRESENCE of the header, and its form, are.

Emulator: no Network Firewall response carries the header at all. A replayed UpdateRuleGroup 200 came back with `ResponseMetadata: {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', 'content-length': ..., 'date': ...}, 'RetryAttempts': 0}` — `content-type`, `content-length` and `date` are the only headers, and there is no `RequestId` key. The same hole is on the refusal path: reading `exc.response["ResponseMetadata"]["RequestId"]` for a refused CreateFirewall raises `KeyError: 'RequestId'`. Four checks fail with exactly that KeyError, on CreateFirewall (refusal), CreateFirewallPolicy (success), CreateRuleGroup (success) and UpdateRuleGroup (refusal), i.e. it is the whole surface, not one operation.

Why: a client that logs or retries by request id gets nothing to log, and any workflow that joins an API call to its audit record — the normal way a caller proves which call an AWS Support case or a CloudTrail event belongs to — cannot be written against the emulator. Every SDK's ResponseMetadata contract is broken for this service, so even generic client middleware (retry logging, tracing) silently loses the correlation key.

Fix: the service's response framing — the shared serializer/middleware that writes response headers for this crate's operations (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112), on both the success path and the modelled-error path, must emit `x-amzn-RequestId` with a freshly generated lowercase UUID per request, and the same id must be the one the CloudTrail event for that call reports.

Traces: cloudtrail__network-firewall.firewall-create-and-delete-refusals-audited-with-their-codes-rejected (KeyError: 'RequestId' reading made["ResponseMetadata"]["RequestId"]), cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome (KeyError on the refused CreateFirewall), cloudtrail__network-firewall.rule-group-create-tag-delete-audit-names-the-group-response-arn (KeyError on the CreateRuleGroup 200), cloudtrail__network-firewall.rule-group-update-with-superseded-token-audited-rejected (KeyError on the refused UpdateRuleGroup).

## Evidence
Expected: every Network Firewall response, success or refusal, carries an `x-amzn-RequestId` header whose value is a lowercase UUID, so botocore exposes `ResponseMetadata.RequestId`; the CloudTrail management event for the call reports the same value as its requestID.
Actual: the header is absent. UpdateRuleGroup 200 ResponseMetadata: {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', 'content-length': '660', 'date': '...'}, 'RetryAttempts': 0} — no RequestId. Reading ResponseMetadata['RequestId'] on either a success or a ClientError raises KeyError: 'RequestId'; four audit checks die on that KeyError before they can assert anything about the audit trail.

## Steps to Reproduce
1. Create a stateful rule group: nfw.create_rule_group(RuleGroupName=<name>, Type='STATEFUL', Capacity=10, RuleGroup={'RulesSource': {'RulesString': 'alert icmp any any -> any any (msg:"x"; sid:1; rev:1;)'}}).
2. Read response['ResponseMetadata']['RequestId'] — KeyError: 'RequestId'.
3. Refuse a call, e.g. nfw.update_rule_group(RuleGroupArn=<arn>, UpdateToken=<a superseded token>, RuleGroup=...), and read exc.response['ResponseMetadata']['RequestId'] — KeyError: 'RequestId'.
4. Inspect response['ResponseMetadata']['HTTPHeaders'] in both cases: only content-type, content-length and date are present; x-amzn-requestid is absent.
