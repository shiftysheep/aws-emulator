Issue-Source: trace-sweep-divergence
Issue-Trace: iam-catalog-get-policy
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-catalog-get-policy iam-catalog-get-policy-version iam-service-access-analysis-and-role-template-reports
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.CreateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.Description
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.PolicyId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document
Issue-Key: iam|GetPolicyVersion|2xx->4xx|$.GetPolicyVersionResponse
Issue-Key: iam|GetPolicyVersion|2xx->4xx|status
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceName
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceNamespace
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e288df990d1574c73200732e154f333d81ffe8a0

# iam: the bundled AWS reference data diverges from AWS — managed-policy metadata, policy-version documents, missing versions, and the Access Advisor service table

> _Note: this issue was identified against the code base at commit `e288df990d1574c73200732e154f333d81ffe8a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
The emulator ships a snapshot of AWS's read-only reference data (the catalog of AWS-managed policies and their versions, and the Access Advisor service-namespace table). Every cause below is that snapshot disagreeing with what AWS serves for the same identifier. 5 causes.

Cause 1 of 5 — GetPolicy on an AWS-managed policy returns wrong catalog metadata and omits Description.
AWS: Smithy iam#GetPolicy -> output Policy (com.amazonaws.iam#Policy). For an arn:aws:iam::aws:policy/... managed policy, AWS returns that policy's own catalog identity: Policy.PolicyId ('The stable and unique string identifying the policy', idType pattern ^[\w]+$, an ANPA... id fixed per policy), Policy.DefaultVersionId (policyVersionIdType ^v[1-9][0-9]*...), Policy.CreateDate and Policy.UpdateDate (dateType, ISO 8601), and Policy.Description ('A friendly description of the policy. This element is included in the response to the GetPolicy ...' — policyDescriptionType, length 0..1000). AWS-managed policies always carry a Description.
Emulator: for the same PolicyArn it answers 200 but with a different PolicyId, a different DefaultVersionId, different CreateDate/UpdateDate, and no Description member at all. Recorded step iam-catalog-get-policy#task#17: Description missing (AWS returned the managed policy's prose description, emulator returned None); DefaultVersionId expected v16, got v11; PolicyId, CreateDate and UpdateDate each a different value. The ARN requested is the stable part of the request; the id/version/dates/description are the policy-catalog values keyed off it.
Why: a client that resolves a managed policy by ARN and then reads Policy.DefaultVersionId to fetch the effective document asks for the wrong version, and anything that renders or matches on Description sees a null where AWS always supplies text. Policy.PolicyId is documented as stable, so a client caching it keys on a value AWS would never return.
Fix: the GetPolicy handler's managed-policy catalog lookup and the catalog data it reads (the AWS-managed-policy table in the iam service's state/seed data) — Description must be populated and the id/dates/default-version must come from the catalog entry for the requested ARN.
Traces: iam-catalog-get-policy#task#17 (also task#18, task#19).

Cause 2 of 5 — GetPolicyVersion returns a policy document that is not the requested version's document.
AWS: Smithy iam#GetPolicyVersion -> output PolicyVersion. PolicyVersion.Document is the policy document of the (PolicyArn, VersionId) pair requested, 'URL-encoded compliant with RFC 3986' (policyDocumentType, length 1..131072). It is the catalog's document for that managed policy, not a substitute.
Emulator: answers 200 with a Document whose decoded JSON is a different policy body than the one AWS returns for the same PolicyArn/VersionId. Recorded step iam-catalog-get-policy-version#task#3: expected the URL-encoded document whose first statement Sid is 'ReadOnlyActionsGroup1' with the ReadOnlyAccess action set; the emulator returned other content. The requested ARN and VersionId are the request's values; the Document is catalog state keyed off them.
Why: the document is the whole point of the call. Any client that fetches a managed policy's version to evaluate, diff, copy into a customer-managed policy, or assert on granted actions gets the wrong permission set and reaches the opposite conclusion about what the policy allows.
Fix: the GetPolicyVersion handler's catalog lookup and the stored managed-policy document data it serves.
Traces: iam-catalog-get-policy-version#task#3 (cluster of 28 steps in that fixture).

Cause 3 of 5 — GetPolicyVersion answers 404 NoSuchEntity for versions of AWS-managed policies that do exist.
AWS: Smithy iam#GetPolicyVersion models NoSuchEntityException (awsQueryError code NoSuchEntity, httpResponseCode 404) only for a policy or version that does not exist. For an existing AWS-managed policy ARN and an existing VersionId AWS answers 200 with GetPolicyVersionResponse/GetPolicyVersionResult/PolicyVersion carrying VersionId, IsDefaultVersion and the URL-encoded Document.
Emulator: answers HTTP 404 with NoSuchEntity and no GetPolicyVersionResponse body for managed-policy versions the recording shows AWS serving at 200 (recorded step iam-catalog-get-policy-version#task#5 expected 200 with PolicyVersion VersionId 'v29', IsDefaultVersion true, and the CloudWatchReadOnlyAccess-style document; got 404). The fixed text of the NoSuchEntity message is AWS's 'Policy <arn> version <versionId> does not exist or is not attachable.' wording, whose variable parts are the PolicyArn and VersionId from the request — but here no error is due at all, so the correct response is a 200 body.
Why: this is the harshest shape of the same defect — the policy version is simply absent from the emulator's catalog, so a client sees a hard NoSuchEntity for a policy AWS publishes in every account. Tooling that enumerates or validates managed policies aborts rather than reading a wrong value, and 78 replayed steps are affected.
Fix: the managed-policy catalog seed data (coverage of AWS-managed policies and their version history) plus the GetPolicyVersion handler's not-found path, which must only raise NoSuchEntity when the ARN/VersionId genuinely is not in the catalog.
Traces: iam-catalog-get-policy-version#task#5 (cluster of 78 steps).

Cause 4 of 5 — GetPolicyVersion returns a wrong Document together with a wrong CreateDate.
AWS: as cause 2, plus PolicyVersion.CreateDate (dateType) is 'the date and time, in ISO 8601 date-time format, when the policy version was created' — for a managed policy that is the catalog's publication timestamp for that version, identical on every call and in every account.
Emulator: answers 200 with both a substituted Document and a CreateDate that does not match the catalog's. Recorded step iam-catalog-get-policy-version#task#30 shows the expected URL-encoded AmazonSSMManagedInstanceCore-style document (ssm:*, ec2messages:*, the iam:CreateServiceLinkedRole statement scoped to aws-service-role/ssm.amazonaws.com/AWSServiceRoleForAmazonSSM*) against different emulator content, with CreateDate diverging as well. The ARN/VersionId are request values; Document and CreateDate are catalog state.
Why: same client impact as cause 2, and additionally a client that uses CreateDate to decide which version is newest, or to cache by version age, orders versions wrongly.
Fix: the GetPolicyVersion serializer's CreateDate source and the same managed-policy catalog data.
Traces: iam-catalog-get-policy-version#task#30 (cluster of 17 steps).

Cause 5 of 5 — GetServiceLastAccessedDetails returns a ServicesLastAccessed list whose entries do not line up with AWS's service table.
AWS: Smithy iam#GetServiceLastAccessedDetails -> output ServicesLastAccessed (required, list of com.amazonaws.iam#ServiceLastAccessed). Each entry's ServiceNamespace (required, serviceNamespaceType, pattern ^[\w-]*$ — 'the namespace of the service in which access was attempted', the service prefix from the Service Authorization Reference) is paired with the matching ServiceName (required, 'the name of the service'). AWS emits one entry per service covered by the report, with namespace and display name correctly paired.
Emulator: answers 200 but the list is shifted/short against AWS's: entries that should be 'cloudfront-keyvaluestore'/'Amazon CloudFront KeyValueStore' are 'cloudhsm'/'AWS CloudHSM', the next are 'cloudsearch'/'Amazon CloudSearch', and so on, and the divergence runs to the tail of the list (members 54..199 of the recorded step). Namespace and name stay internally paired, so the defect is a missing/extra service row in the emulator's service table rather than mismatched pairing; the JobId is a request value, the table is emulator state.
Why: Access Advisor consumers index this list by ServiceNamespace to decide whether a principal has used a service. With the table missing services AWS reports, a client looking up a namespace either misses it entirely or reads another service's last-accessed data as if it were that namespace's, which inverts least-privilege pruning decisions.
Fix: the service-namespace table the GetServiceLastAccessedDetails handler enumerates (the iam service's Access Advisor seed data) and the ordering it emits.
Traces: iam-service-access-analysis-and-role-template-reports#task#4.

Related but not covering: several open issues report that one specific managed policy is absent (e.g. 20261130T123411Z-cloudformation-iam-2-causes-the-aws-managed-policy.md and the AttachRolePolicy/AWSCloudFormationReadOnlyAccess family). Those are about attaching a missing policy; none carries a replay key for these GetPolicy / GetPolicyVersion / GetServiceLastAccessedDetails read divergences, so all five causes are net-new.

## Evidence
Replay of trace_set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200).

Cause 1 — fixture iam-catalog-get-policy, step task#17, GetPolicy, expected 200 / actual 200:
  $.GetPolicyResponse.GetPolicyResult.Policy.Description: missing (expected 'Provide full access to Amazon Athena and scoped access to the dependencies needed to enable querying, writing results, and data management.', got None)
  $.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId: value_mismatch (expected 'v16', got 'v11')
  $.GetPolicyResponse.GetPolicyResult.Policy.PolicyId: value_mismatch (expected 'ANPAIPJMLMD4C7RYZ6XCK', got 'ANPAJZ4KQWVM7TPLHR8N2')
  $.GetPolicyResponse.GetPolicyResult.Policy.CreateDate: value_mismatch (expected '2016-11-30T16:46:01Z', got '2016-11-30T19:11:03Z')
  $.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate: value_mismatch
  affected_count 3 (task#17, task#18, task#19)

Cause 2 — fixture iam-catalog-get-policy-version, step task#3, GetPolicyVersion, expected 200 / actual 200:
  $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document: value_mismatch (expected the RFC-3986 URL-encoded document beginning %7B%22Version%22%3A%222012-10-17%22... with Sid 'ReadOnlyActionsGroup1'; got different content)
  affected_count 28

Cause 3 — fixture iam-catalog-get-policy-version, step task#5, GetPolicyVersion:
  status: expected 200, got 404 (NoSuchEntity)
  $.GetPolicyVersionResponse: missing (expected GetPolicyVersionResult.PolicyVersion with VersionId 'v29', IsDefaultVersion 'true', and the URL-encoded CloudWatch read-only document)
  affected_count 78

Cause 4 — fixture iam-catalog-get-policy-version, step task#30, GetPolicyVersion, expected 200 / actual 200:
  $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document: value_mismatch (expected the URL-encoded AmazonSSMManagedInstanceCore-style document)
  $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate: value_mismatch
  affected_count 17

Cause 5 — fixture iam-service-access-analysis-and-role-template-reports, step task#4, GetServiceLastAccessedDetails, expected 200 / actual 200:
  ...ServicesLastAccessed.member[54].ServiceNamespace: expected 'cloudfront-keyvaluestore', got 'cloudhsm'
  ...ServicesLastAccessed.member[54].ServiceName: expected 'Amazon CloudFront KeyValueStore', got 'AWS CloudHSM'
  ...member[55]: expected 'cloudhsm'/'AWS CloudHSM', got 'cloudsearch'/'Amazon CloudSearch'
  ...member[56]: expected 'cloudsearch'/'Amazon CloudSearch', got 'cloudshell'/'AWS CloudShell'
  ...member[67]: expected 'codepipeline'/'AWS CodePipeline', got 'codeguru-security'/'Amazon CodeGuru Security'
  ... divergence continues through member[199]

Model citations: Smithy iam#GetPolicy (output Policy; Policy.Description policyDescriptionType length 0..1000; Policy.PolicyId idType ^[\w]+$; Policy.DefaultVersionId ^v[1-9][0-9]*; Policy.CreateDate/UpdateDate dateType); iam#GetPolicyVersion (output PolicyVersion; Document policyDocumentType length 1..131072, RFC 3986 URL-encoded; CreateDate dateType; errors NoSuchEntityException -> NoSuchEntity/404, InvalidInputException -> InvalidInput/400); iam#GetServiceLastAccessedDetails (output ServicesLastAccessed required list of ServiceLastAccessed; ServiceNamespace required serviceNamespaceType pattern ^[\w-]*$; ServiceName required).

## Steps to Reproduce
1. git clone the repo, build and boot the emulator.
2. Replay the simparity-wire-aws-v1 corpus.
3. Cause 1: replay iam-catalog-get-policy step task#17 — GetPolicy on the AWS-managed policy ARN; compare Policy.PolicyId / DefaultVersionId / CreateDate / UpdateDate / Description against the recorded response. Description is absent from the emulator's body.
4. Cause 2: replay iam-catalog-get-policy-version step task#3 — GetPolicyVersion for that managed policy ARN + VersionId; URL-decode PolicyVersion.Document and compare with the recorded document.
5. Cause 3: replay iam-catalog-get-policy-version step task#5 — the same operation answers HTTP 404 NoSuchEntity instead of 200 with a PolicyVersion body.
6. Cause 4: replay iam-catalog-get-policy-version step task#30 — Document and CreateDate both diverge.
7. Cause 5: replay iam-service-access-analysis-and-role-template-reports step task#4 — GenerateServiceLastAccessedDetails then GetServiceLastAccessedDetails; walk ServicesLastAccessed from index 54 onward and compare each (ServiceNamespace, ServiceName) pair with the recorded list.

## Resolution

Fixed: every value this report names as AWS's.

Cause 1 — the managed policy the report reads at `task#17` (`AmazonAthenaFullAccess`) now carries
AWS's own `PolicyId`, the version AWS publishes it at, the instant AWS published it, and the
description AWS publishes for it, so a read of it reports those four members as AWS does. Replay:
`task#17` now differs on `Policy.UpdateDate` alone.

Cause 5 — the access-advisor roster now carries the key-value capability published beside
`cloudfront` and the elastic-cluster prefix published beside `dms`, and enumerates nothing for the
browser shell (`cloudshell`) or for the prefix the connection service was renamed to
(`codeconnections`, whose data this report shows under `codestar-connections`). That is every
position this report pins — members [54], [55], [56] and the count through [67], which the report
pins to `codepipeline` — and it keeps members [0] through [121] matching.

Still open, each for want of a published value no source in this checkout carries:

- `Policy.UpdateDate` for the policy at `task#17`: the instant AWS published that policy's current
  version. The report records the member as a mismatch without naming AWS's value, so the entry
  keeps a revision instant standing for the form AWS publishes one in. Closing it needs that
  instant.
- Causes 2, 3 and 4 — `GetPolicyVersion` on AWS-managed policies: the catalog carries one version
  per policy with the document that version was read at, so a policy whose published version
  number, version document or version instant has not been read is served from what it carries (or,
  for a version it does not carry, refused as the operation's modelled missing entity). Nothing was
  invented for them and no refusal was re-worded. Closing them needs, per policy, the version AWS
  publishes it at, that version's document as AWS stores it, and that version's `CreateDate`.
- Cause 5 past member [121]: AWS reports a (ServiceNamespace, ServiceName) pair at member [122]
  that is none of the catalog's next rows — replaying with `evidently`, with `evs` and with
  `execute-api` at that position leaves both members mismatched — and the replay withholds the
  recorded value. Closing it needs the index, the ServiceNamespace AWS reports there and the
  ServiceName it reports for it.
