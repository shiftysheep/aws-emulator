Issue-Source: trace-sweep-divergence
Issue-Trace: iam-catalog-get-policy
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-catalog-get-policy iam-catalog-get-policy-version
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.Description
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.PolicyId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.CreateDate
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document
Issue-Key: iam|GetPolicyVersion|2xx->4xx|$.GetPolicyVersionResponse
Issue-Key: iam|GetPolicyVersion|2xx->4xx|status
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 2969dd04faac61fbdc4bea065059f5a01782433e

# iam managed-policy catalog diverges: GetPolicy metadata and GetPolicyVersion documents do not match AWS

> _Note: this issue was identified against the code base at commit `2969dd04faac61fbdc4bea065059f5a01782433e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
The emulator ships a built-in catalog of AWS-managed policies that GetPolicy and GetPolicyVersion read from. That catalog is a stale and incomplete snapshot: it carries the wrong stable PolicyId for a managed policy, fewer policy versions than AWS publishes, no Description for several policies, older UpdateDate/CreateDate values, and for a large set of (policy, version) pairs no version record at all. Eight distinct causes, all rooted in that one catalog plus the two handlers that serialize it. This is ONE issue with EIGHT causes; all eight must be closed before submitting.

--- Cause 1 of 8: GetPolicy returns the wrong PolicyId / DefaultVersionId / UpdateDate and omits Description (fixture iam-catalog-get-policy, step task#9) ---
AWS: GetPolicy answers 200 with a Policy structure. Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): GetPolicy input PolicyArn -> arnType (required, @length 20..2048); output member Policy -> structure Policy, whose members include PolicyId -> idType (@length 16..128, @pattern ^[\w]+$) documented as "The stable and unique string identifying the policy", DefaultVersionId -> policyVersionIdType (@pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$) documented as "The identifier for the version of the policy that is set as the default version", Description -> policyDescriptionType (@length 0..1000) documented as "A friendly description of the policy. This element is included in the response to the GetPolicy operation", and CreateDate/UpdateDate -> dateType (timestamp, ISO 8601). Errors: InvalidInputException (InvalidInput, 400), NoSuchEntityException (NoSuchEntity, 404), ServiceFailureException (ServiceFailure, 500). For which identifiers, versions and descriptions a given AWS-managed policy carries, the model says nothing, so this is recorded behavior only: the recording shows AWS answering 200 with PolicyId 'ANPAJWLAS474LDBXNNTM4', DefaultVersionId 'v6', UpdateDate '2026-03-04T19:12:14Z', and a non-empty Description (the Amazon VPC CNI Plugin text, which names the plugin, the permissions it grants over Elastic Network Interfaces, and links to https://github.com/aws/amazon-vpc-cni-k8s).
Emulator: answers 200 but with PolicyId 'ANPATN4KQZWVP6MJHLRCB', DefaultVersionId 'v5', UpdateDate '2023-03-15T18:58:53Z', and no Description element at all.
Why: PolicyId is documented as the stable, unique identifier for the policy, and for an AWS-managed policy it is a fixed global value, not a per-account or per-run id. A client that pins or caches a managed policy by PolicyId, or that diffs an account's attached managed policies against a reference inventory keyed on PolicyId, matches nothing. A client that reads DefaultVersionId to fetch the policy's effective document fetches an older version than the one AWS has defaulted to, and so evaluates a stale permission set. A console or report that renders Description shows an empty field where AWS shows the policy's purpose.
Fix: the static AWS-managed-policy catalog the GetPolicy handler reads from, plus the handler's serializer for the Description element (the member is absent, not empty, which is a serializer omission on top of a missing catalog value).
Traces: iam-catalog-get-policy#task#9.

--- Cause 2 of 8: GetPolicy reports a higher DefaultVersionId than AWS plus wrong PolicyId and UpdateDate (fixture iam-catalog-get-policy, step task#14) ---
AWS: as Cause 1 (Smithy: GetPolicy -> Policy.PolicyId/DefaultVersionId/UpdateDate). Recorded behavior only for the values: AWS answers 200 with PolicyId 'ANPAINUGF2JSOSUY76KYA', DefaultVersionId 'v15' and UpdateDate '2021-01-29T17:38:30Z'.
Emulator: answers 200 with PolicyId 'ANPAJQ7WTVM4ZKP3NHLRD', DefaultVersionId 'v19' and UpdateDate '2023-05-15T18:28:57Z'.
Why: this cause runs the other way from Cause 1 — the catalog claims a NEWER default version than AWS has. A client that resolves the default version and then calls GetPolicyVersion for it asks for a version AWS does not have, and a client reconciling policy drift sees a spurious change. Together with Cause 1 this shows the catalog's version/identity data is not merely behind, it is unrelated to AWS's.
Fix: the static AWS-managed-policy catalog the GetPolicy handler reads from.
Traces: iam-catalog-get-policy#task#14.

--- Cause 3 of 8: GetPolicy omits Description and reports a CreateDate one second off, plus wrong PolicyId/DefaultVersionId/UpdateDate (fixture iam-catalog-get-policy, step task#16; same cluster also at task#17, task#18, task#19) ---
AWS: as Cause 1, and Policy.CreateDate -> dateType, documented as "The date and time, in ISO 8601 date-time format, when the policy was created". Recorded behavior only for the values: AWS answers 200 with PolicyId 'ANPAJWVBEE4I2POWLODLW', DefaultVersionId 'v7', UpdateDate '2026-02-12T18:02:00Z', CreateDate '2015-02-06T18:39:49Z', and Description 'Provides access to AWS CloudFormation via the AWS Management Console.'
Emulator: answers 200 with PolicyId 'ANPAJ5WQZKMT7VPNHLR06', DefaultVersionId 'v2', UpdateDate '2021-11-29T19:14:33Z', CreateDate '2015-02-06T18:39:50Z', and no Description element.
Why: CreateDate for an AWS-managed policy is a fixed historical fact, not a per-run clock reading, so a one-second offset is a wrong recorded value rather than environment drift; a client that keys or de-duplicates managed policies on (Arn, CreateDate), or asserts creation order, gets a value that never matches AWS. The missing Description and the wrong PolicyId/DefaultVersionId have the same consequences as Cause 1.
Fix: the static AWS-managed-policy catalog the GetPolicy handler reads from, and the handler's Description serialization.
Traces: iam-catalog-get-policy#task#16 (cluster also covers task#17, task#18, task#19).

--- Cause 4 of 8: GetPolicy reports a wrong PolicyId and a much older UpdateDate (fixture iam-catalog-get-policy, step task#21) ---
AWS: as Cause 1. Recorded behavior only for the values: AWS answers 200 with PolicyId 'ANPAJVTME3YLVNL72YR2K' and UpdateDate '2024-01-05T22:38:26Z'.
Emulator: answers 200 with PolicyId 'ANPAJVTME3YLEHUIWKTDA' and UpdateDate '2018-11-21T19:23:16Z'.
Why: as Cause 1 — a managed policy that cannot be identified by its published PolicyId, and an UpdateDate that tells a drift-detection client the policy has not changed in years when AWS says it has.
Fix: the static AWS-managed-policy catalog the GetPolicy handler reads from.
Traces: iam-catalog-get-policy#task#21.

--- Cause 5 of 8: GetPolicyVersion returns a policy Document whose statements differ from AWS's (fixture iam-catalog-get-policy-version, step task#2; cluster of 26 steps) ---
AWS: GetPolicyVersion answers 200 with PolicyVersion. Smithy: GetPolicyVersion input PolicyArn -> arnType (required) and VersionId -> policyVersionIdType (required, @pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$); output member PolicyVersion -> structure PolicyVersion, whose Document -> policyDocumentType (@length 1..131072) is documented as returned "URL-encoded compliant with RFC 3986". Which statements a given AWS-managed policy version contains is recorded behavior only: the recording shows the document for this version granting, in its second statement, the Action list account:GetAccountInformation, account:GetGovCloudAccountInformation, account:GetPrimaryEmail, account:ListRegions, iam:CreateServiceLinkedRole, iam:DeleteServiceLinkedRole, iam:ListRoles, organizations:DescribeEffectivePolicy, organizations:DescribeOrganization.
Emulator: answers 200 with a URL-encoded document whose second statement omits account:GetGovCloudAccountInformation, account:GetPrimaryEmail and organizations:DescribeEffectivePolicy, and lists the remaining actions in a different order.
Why: the policy document IS the policy. A client that renders, audits, diffs or re-evaluates an AWS-managed policy reads a permission set that is strictly narrower than the one AWS publishes, so a permissions audit reports actions as not granted when AWS grants them, and an access simulation built on the fetched document decides differently from AWS.
Fix: the static AWS-managed-policy catalog's stored version documents, read by the GetPolicyVersion handler.
Traces: iam-catalog-get-policy-version#task#2 (cluster of 26 steps).

--- Cause 6 of 8: GetPolicyVersion answers 404 for versions of AWS-managed policies that exist (fixture iam-catalog-get-policy-version, step task#4; cluster of 81 steps) ---
AWS: GetPolicyVersion answers 200 with PolicyVersion {VersionId, IsDefaultVersion, Document, CreateDate} for any version the managed policy actually has; NoSuchEntityException (code 'NoSuchEntity', HTTP 404) is modelled only for a policy or version that does not exist. Recorded behavior: AWS answers 200 for these requests — for the representative step, VersionId 'v7', IsDefaultVersion 'true', CreateDate '2026-02-12T18:02:00Z', and a Document granting the cloudformation:Describe*/BatchDescribe*/EstimateTemplateCost/Get*/List*/ValidateTemplate/Detect* read actions on Resource '*'.
Emulator: answers HTTP 404 with no GetPolicyVersionResponse body at all — the whole response element is absent.
Why: this is the largest cluster in the corpus (81 steps). Any client that resolves a managed policy's default version and fetches its document — an audit tool, a policy renderer, a least-privilege analyser, a CloudFormation/CDK path that reads the managed policies it attaches — gets NoSuchEntity for a policy version AWS serves, so the whole read path fails rather than returning a merely stale document. It also follows directly from Causes 1-4: the catalog's DefaultVersionId points at versions the catalog does not store.
Fix: the static AWS-managed-policy catalog's per-policy version set (the versions are missing, so the GetPolicyVersion handler falls through to its NoSuchEntity path); the handler's not-found branch is correct, the catalog behind it is not.
Traces: iam-catalog-get-policy-version#task#4 (cluster of 81 steps).

--- Cause 7 of 8: GetPolicyVersion answers 200 but omits the Document element entirely (fixture iam-catalog-get-policy-version, step task#30; cluster of 18 steps) ---
AWS: as Cause 5 — PolicyVersion.Document is the URL-encoded policy document and is present in every GetPolicyVersion 200. Recorded behavior: AWS returns the document (for the representative step, the AmazonSSMManagedInstanceCore-shaped document granting cloudwatch:PutMetricData, ds:CreateComputer, ds:DescribeDirectories, ec2:DescribeInstanceStatus, logs:*, ssm:*, ec2messages:*, plus the scoped iam:CreateServiceLinkedRole / iam:DeleteServiceLinkedRole / iam:GetServiceLinkedRoleDeletionStatus statements for ssm.amazonaws.com and the ssmmessages channel actions), together with the version's CreateDate.
Emulator: answers 200 with a PolicyVersion that has NO Document member (and a diverging CreateDate).
Why: a 200 that omits the document is worse than a 404 — a client that treats a successful GetPolicyVersion as authoritative concludes the policy grants nothing, or dereferences a null document and fails. SDK models mark Document optional, so the error surfaces far from the call.
Fix: the static AWS-managed-policy catalog (version records stored without a document body) and the GetPolicyVersion handler's serializer, which must not emit a 200 PolicyVersion with no Document.
Traces: iam-catalog-get-policy-version#task#30 (cluster of 18 steps).

--- Cause 8 of 8: GetPolicyVersion reports a wrong version CreateDate (fixture iam-catalog-get-policy-version, step task#34) ---
AWS: Smithy: PolicyVersion.CreateDate -> dateType (timestamp), documented as "The date and time, in ISO 8601 date-time format, when the policy version was created". Recorded behavior only for the value: AWS answers 200 with CreateDate '2022-05-19T21:39:11Z'.
Emulator: answers 200 with CreateDate '2021-11-02T17:33:11Z'.
Why: the creation date of a published AWS-managed policy version is a fixed historical fact, not a per-run clock reading. A client that orders versions by CreateDate, or reports when a managed policy last changed, reports the wrong date — and combined with Causes 1-4 it confirms the catalog snapshot is from a different point in time than AWS's.
Fix: the static AWS-managed-policy catalog's per-version CreateDate, read by the GetPolicyVersion handler.
Traces: iam-catalog-get-policy-version#task#34.

No open issue covers these: the nearest IAM policy-catalog issues on file concern missing AWS-managed policies for CDK bootstrap (e.g. 20261130T143112Z-cloudformation-dynamodb-s3-ssm-cdk-deploy-all-of.md, which reports IAM having no AWSCloudFormationReadOnlyAccess managed policy at all) and policy EVALUATION (20261216T090000Z-iam-policy-evaluation-causes-still-open.md); neither addresses GetPolicy metadata fidelity or GetPolicyVersion version coverage. All eight clusters report owned_by [] and stub_path "".

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Service iam. All eight clusters: verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture iam-catalog-get-policy, step task#9, GetPolicy, expected 200 / actual 200:
  $.GetPolicyResponse.GetPolicyResult.Policy.PolicyId: expected 'ANPAJWLAS474LDBXNNTM4', got 'ANPATN4KQZWVP6MJHLRCB'
  ...Policy.DefaultVersionId: expected 'v6', got 'v5'
  ...Policy.UpdateDate: expected '2026-03-04T19:12:14Z', got '2023-03-15T18:58:53Z'
  ...Policy.Description: missing (expected the Amazon VPC CNI Plugin description text, got None)

Cause 2 - fixture iam-catalog-get-policy, step task#14, GetPolicy, 200/200:
  ...Policy.PolicyId: expected 'ANPAINUGF2JSOSUY76KYA', got 'ANPAJQ7WTVM4ZKP3NHLRD'
  ...Policy.DefaultVersionId: expected 'v15', got 'v19'
  ...Policy.UpdateDate: expected '2021-01-29T17:38:30Z', got '2023-05-15T18:28:57Z'

Cause 3 - fixture iam-catalog-get-policy, step task#16 (affected_count 4: task#16, task#17, task#18, task#19), GetPolicy, 200/200:
  ...Policy.PolicyId: expected 'ANPAJWVBEE4I2POWLODLW', got 'ANPAJ5WQZKMT7VPNHLR06'
  ...Policy.DefaultVersionId: expected 'v7', got 'v2'
  ...Policy.UpdateDate: expected '2026-02-12T18:02:00Z', got '2021-11-29T19:14:33Z'
  ...Policy.CreateDate: expected '2015-02-06T18:39:49Z', got '2015-02-06T18:39:50Z'
  ...Policy.Description: missing (expected 'Provides access to AWS CloudFormation via the AWS Management Console.', got None)

Cause 4 - fixture iam-catalog-get-policy, step task#21, GetPolicy, 200/200:
  ...Policy.PolicyId: expected 'ANPAJVTME3YLVNL72YR2K', got 'ANPAJVTME3YLEHUIWKTDA'
  ...Policy.UpdateDate: expected '2024-01-05T22:38:26Z', got '2018-11-21T19:23:16Z'

Cause 5 - fixture iam-catalog-get-policy-version, step task#2 (affected_count 26), GetPolicyVersion, 200/200:
  $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document: value_mismatch. URL-decoded, the expected second statement's Action list is [account:GetAccountInformation, account:GetGovCloudAccountInformation, account:GetPrimaryEmail, account:ListRegions, iam:CreateServiceLinkedRole, iam:DeleteServiceLinkedRole, iam:ListRoles, organizations:DescribeEffectivePolicy, organizations:DescribeOrganization]; the emulator's is [iam:CreateServiceLinkedRole, iam:DeleteServiceLinkedRole, iam:ListRoles, organizations:DescribeOrganization, account:ListRegions, account:GetAccountInformation] - three actions absent.

Cause 6 - fixture iam-catalog-get-policy-version, step task#4 (affected_count 81), GetPolicyVersion, expected 200 / actual 404:
  status: expected 200, got 404
  $.GetPolicyVersionResponse: missing (expected GetPolicyVersionResult.PolicyVersion {VersionId 'v7', IsDefaultVersion 'true', CreateDate '2026-02-12T18:02:00Z', Document = the cloudformation read-only document}, got None)

Cause 7 - fixture iam-catalog-get-policy-version, step task#30 (affected_count 18), GetPolicyVersion, 200/200:
  ...PolicyVersion.Document: missing (expected the SSM managed-instance-core document, got None)
  ...PolicyVersion.CreateDate also in the divergence key

Cause 8 - fixture iam-catalog-get-policy-version, step task#34, GetPolicyVersion, 200/200:
  ...PolicyVersion.CreateDate: expected '2022-05-19T21:39:11Z', got '2021-11-02T17:33:11Z'

No host, port, request id, account id or other per-run value is involved in any of the eight: every diverging field is either a fixed AWS-published identifier (PolicyId), a version pointer (DefaultVersionId/VersionId), a historical timestamp of a published managed policy, a documented Description, or the policy document itself.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from this checkout.
2. Replay the wire corpus for trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture iam-catalog-get-policy to step task#9 and compare $.GetPolicyResponse.GetPolicyResult.Policy's PolicyId, DefaultVersionId, UpdateDate and Description against the recorded AWS response - the emulator returns a different PolicyId and DefaultVersionId, an older UpdateDate, and no Description element.
4. Cause 2: same fixture, step task#14 - PolicyId and UpdateDate diverge and DefaultVersionId is HIGHER than AWS's ('v19' vs 'v15').
5. Cause 3: same fixture, step task#16 (and task#17-19) - PolicyId, DefaultVersionId, UpdateDate diverge, CreateDate is one second later than AWS's, and Description is absent.
6. Cause 4: same fixture, step task#21 - PolicyId and UpdateDate diverge.
7. Cause 5: replay fixture iam-catalog-get-policy-version to step task#2, URL-decode PolicyVersion.Document and diff it against the recorded document - three Action entries are missing from the second statement.
8. Cause 6: same fixture, step task#4 - GetPolicyVersion for the policy's existing version answers HTTP 404 with no GetPolicyVersionResponse, instead of AWS's 200 + PolicyVersion. 81 steps in this fixture fail the same way.
9. Cause 7: same fixture, step task#30 - GetPolicyVersion answers 200 but the PolicyVersion carries no Document member.
10. Cause 8: same fixture, step task#34 - PolicyVersion.CreateDate is '2021-11-02T17:33:11Z' instead of AWS's '2022-05-19T21:39:11Z'.
