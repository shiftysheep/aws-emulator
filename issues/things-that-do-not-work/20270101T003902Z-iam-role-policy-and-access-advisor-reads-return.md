Issue-Source: trace-sweep-divergence
Issue-Trace: iam-acquire-role-replacement-values-list-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-acquire-role-replacement-values-list-bounds iam-service-access-analysis-and-role-template-reports
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetRolePolicy|2xx->2xx|$.GetRolePolicyResponse.GetRolePolicyResult.PolicyDocument
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceName
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceNamespace
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# iam: role-policy and access-advisor reads return body content AWS does not

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRolePolicy

## Description
Two read paths answer 200 with body content that differs from what AWS returns for the same state: the inline role policy does not round-trip, and the Access Advisor service list is not AWS's service-namespace sequence.

Cause 1 of 2: GetRolePolicy does not return the inline policy document that was stored.
AWS: Smithy: GetRolePolicy output PolicyDocument -> policyDocumentType, required, @length 1..131072, pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$; IAM returns the inline policy exactly as PutRolePolicy stored it, URL-encoded per RFC 3986 (the model states policy documents are 'URL-encoded compliant with RFC 3986'). The document is caller-supplied state, so the requirement is a byte-exact round trip after URL-decoding — including the statement's full Resource list, its key order and its whitespace. The recording puts a document whose single statement carries an sns:CreatePlatformEndpoint/DeleteEndpoint/Publish action list and a multi-entry Resource list of platform-application ARNs, then reads it back.
Emulator: status 200, but $.GetRolePolicyResponse.GetRolePolicyResult.PolicyDocument is a different value from the stored document — the fixture exercises the upper bound of the Resource list, and the read-back does not reproduce it. (The replay detail truncates the recorded expectation and the emulator's value, so diff against the fixture's recorded PolicyDocument.)
Why: every drift-detection and policy-editing client reads back the inline policy it wrote (IaC plan/apply, console policy editors); a document that differs from the one written shows permanent spurious drift, and a document whose Resource list is not reproduced understates the permissions the role actually holds.
Fix: the PutRolePolicy/GetRolePolicy inline-policy state and the GetRolePolicy serializer — store the submitted document verbatim and URL-encode it on read without re-normalizing, re-ordering or bounding its lists.

Cause 2 of 2: GetServiceLastAccessedDetails reports a ServicesLastAccessed sequence that is not AWS's service set.
AWS: Smithy: GetServiceLastAccessedDetails -> ServicesLastAccessed (required list of ServiceLastAccessed, whose ServiceName and ServiceNamespace are both required; ServiceNamespace is documented as the service prefix from the Service Authorization Reference). For an account/entity-level Access Advisor job AWS reports one entry per service namespace in that reference, in namespace order, so the sequence content is an AWS-side fact rather than a per-run value.
Emulator: status 200, but from member[76] onward the sequence diverges and stays diverged through member[199]+: it carries namespaces AWS's report does not place there and omits ones it does, which shifts every later entry by one or more positions. In the replay, member[76] is 'comprehendmedical' (Amazon Comprehend Medical) where AWS has 'compute-optimizer' (AWS Compute Optimizer), and 'consoleapp' (AWS Console Mobile App) and 'consolidatedbilling' (AWS Consolidated Billing) never appear while 'connect-campaigns' (Amazon Connect Outbound Campaigns) appears in their place.
Why: Access Advisor is read to decide which services a principal has never used before pruning permissions; a report missing services (or listing ones AWS does not) leads a client to prune access it still needs, and an index-based reader sees the wrong service at every position past the first divergence.
Fix: the service-namespace catalog behind the GetServiceLastAccessedDetails handler — it must enumerate the same namespace set, in the same order, that the report is recorded with.

Traces: iam-acquire-role-replacement-values-list-bounds#task#4 (Cause 1); iam-service-access-analysis-and-role-template-reports#task#4 (Cause 2).

## Evidence
Cause 1 — fixture iam-acquire-role-replacement-values-list-bounds step task#4, GetRolePolicy, expected 200 / actual 200:
  $.GetRolePolicyResponse.GetRolePolicyResult.PolicyDocument: value_mismatch. Expected the URL-encoded document %7B%0A  %22Version%22%3A %222012-10-17%22%2C ... %22Action%22%3A [sns:CreatePlatformEndpoint, sns:DeleteEndpoint, sns:Publish] with a Resource list of arn:aws:sns:<region>:<account>:app/APNS_SANDBOX/<app> entries (13+ shown before the replay detail truncates); the emulator returns a different value at this member.

Cause 2 — fixture iam-service-access-analysis-and-role-template-reports step task#4, GetServiceLastAccessedDetails, expected 200 / actual 200:
  $...ServicesLastAccessed.member[76].ServiceNamespace: expected 'compute-optimizer', got 'comprehendmedical'
  $...ServicesLastAccessed.member[76].ServiceName: expected 'AWS Compute Optimizer', got 'Amazon Comprehend Medical'
  $...ServicesLastAccessed.member[77]: expected 'config'/'AWS Config', got 'compute-optimizer'/'AWS Compute Optimizer'
  $...ServicesLastAccessed.member[78]: expected 'connect'/'Amazon Connect', got 'config'/'AWS Config'
  $...ServicesLastAccessed.member[79]: expected 'consoleapp'/'AWS Console Mobile App', got 'connect'/'Amazon Connect'
  $...ServicesLastAccessed.member[80]: expected 'consolidatedbilling'/'AWS Consolidated Billing', got 'connect-campaigns'/'Amazon Connect Outbound Campaigns'
  ... the divergence_key lists the same pair of members diverging continuously through member[199].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture iam-acquire-role-replacement-values-list-bounds step task#4 — PutRolePolicy an inline policy with a maximal Resource list, then GetRolePolicy; URL-decode the returned PolicyDocument and diff it against the document submitted.
3. Cause 2: replay fixture iam-service-access-analysis-and-role-template-reports step task#4 — GenerateServiceLastAccessedDetails then GetServiceLastAccessedDetails; compare ServicesLastAccessed from index 76 onward with the recorded namespace sequence.
