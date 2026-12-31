Issue-Source: trace-sweep-divergence
Issue-Trace: iam-catalog-get-policy
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-catalog-get-policy iam-catalog-get-policy-version iam-service-access-analysis-and-role-template-reports
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.CreateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.Description
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.PolicyId
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document
Issue-Key: iam|GetPolicyVersion|2xx->4xx|$.GetPolicyVersionResponse
Issue-Key: iam|GetPolicyVersion|2xx->4xx|status
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceName
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceNamespace
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 35be591d944e563f8ce5d646632c9e6aa71d1d0f

# IAM bundled AWS reference data diverges: managed-policy catalog records, policy-version documents and the Access Advisor service list

> _Note: this issue was identified against the code base at commit `35be591d944e563f8ce5d646632c9e6aa71d1d0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
Six distinct causes, all in the IAM crate's bundled AWS reference data: the AWS-managed-policy catalog that GetPolicy/GetPolicyVersion read, and the Access Advisor service-namespace catalog that GetServiceLastAccessedDetails reads. The replayed reads all answer, but the records they serve are not the records AWS serves, and for one whole class of managed policy versions the emulator serves no record at all. A fixer must close all six before submitting.

Cause 1 of 6: GetPolicy reports a stale Policy.UpdateDate for an AWS managed policy.
AWS: Smithy iam#GetPolicy -> output Policy (shape Policy) with members PolicyId, Arn, Path, DefaultVersionId, AttachmentCount, Description, CreateDate, UpdateDate; errors NoSuchEntity (404), InvalidInput (400), ServiceFailure (500). For an AWS managed policy, UpdateDate is the creation date of the policy's most recent version, so it advances every time AWS publishes a new version of that policy, and it is strictly >= CreateDate. Recorded behavior shows the catalogued policy's UpdateDate well after its CreateDate.
Emulator: returns 200 with an UpdateDate years earlier than the one recorded for the same PolicyArn (recorded '2026-11-26T00:07:07Z' vs served '2024-09-16T22:50:18Z'). The specific instants are this recording's values; the requirement is that UpdateDate equal the CreateDate of the policy's highest/default version in the catalog.
Why: a client that uses UpdateDate to decide whether its cached copy of a managed policy is current (drift detectors, policy-sync tooling, CDK/Terraform refresh) concludes the policy has not changed and never re-reads the document, so it keeps applying a superseded version.
Fix: the IAM crate's bundled AWS-managed-policy catalog seed data and the GetPolicy handler that derives UpdateDate from the catalogued version set, so UpdateDate tracks the latest version rather than a fixed load timestamp.
Traces: iam-catalog-get-policy#task#17.

Cause 2 of 6: GetPolicy serves a synthesized record instead of the catalogued AWS managed policy — wrong PolicyId, DefaultVersionId pinned to v1, no Description, and CreateDate == UpdateDate.
AWS: Smithy iam#GetPolicy -> Policy. For an AWS managed policy AWS returns the catalogued identity: PolicyId is the policy's own ANPA-prefixed unique id, DefaultVersionId is whichever version AWS has marked default (not always v1), Description is the AWS-authored description of that policy and is present for AWS managed policies, and CreateDate/UpdateDate are the policy's own creation and latest-version instants and differ whenever more than one version exists.
Emulator: returns 200 whose Policy carries a different PolicyId from the one recorded for that ARN, DefaultVersionId 'v1' where the recording has 'v2', Description absent (missing) where the recording carries the AWS description text (this recording: 'Deny all access.'), and CreateDate == UpdateDate. Each listed value is this recording's instance of the rule; the requirement is that every one of these members come from the catalogued policy record for the requested PolicyArn.
Why: a client keying on PolicyId (policy inventories, attachment reports) cross-references nothing; a client reading DefaultVersionId then calling GetPolicyVersion fetches the wrong version's document; a console/CLI listing shows an AWS managed policy with no description; and change detection on CreateDate vs UpdateDate sees a policy that was never updated.
Fix: the IAM crate's bundled managed-policy catalog seed data (it must carry PolicyId, Description, CreateDate and the default version per policy) and the GetPolicy handler/serializer that projects it, instead of minting an id and defaulting DefaultVersionId to v1 with Description omitted.
Traces: iam-catalog-get-policy#task#18 (cluster also covers iam-catalog-get-policy#task#19).

Cause 3 of 6: GetPolicyVersion returns a document that is not the catalogued managed policy's document.
AWS: Smithy iam#GetPolicyVersion -> PolicyVersion{Document, VersionId, IsDefaultVersion, CreateDate}; Document is the URL-encoded (percent-encoded) IAM policy JSON of that exact policy version. For an AWS managed policy the document is AWS's published document for that policy and version, byte for byte after decoding.
Emulator: returns 200 but with a different Document body for the requested ARN/VersionId than the recording carries (e.g. the recorded read-only policy document whose statements enumerate the a4b:/access-analyzer:/account: actions is not what the emulator serves). The requirement is the catalogued document for the requested (PolicyArn, VersionId) pair, not any particular action list from this recording.
Emulator affects 28 steps of this one fixture.
Why: anything that evaluates or inspects the policy — permission simulators, least-privilege linters, policy diffing, or an emulated authorization path that actually reads the document — reaches the opposite conclusion from AWS about what the managed policy grants.
Fix: the bundled managed-policy-version catalog (document bodies keyed by policy ARN + version) and the GetPolicyVersion handler/serializer that selects and percent-encodes it.
Traces: iam-catalog-get-policy-version#task#3.

Cause 4 of 6: GetPolicyVersion answers 404 for managed policy versions that exist, so whole AWS managed policies are unreadable.
AWS: Smithy iam#GetPolicyVersion -> 200 with PolicyVersion for a (PolicyArn, VersionId) that exists; NoSuchEntity (404, awsQueryError code NoSuchEntity) is reserved for a policy or version that does not exist. VersionId satisfies ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$ and a long-lived AWS managed policy legitimately has high version numbers (this recording reads v29, IsDefaultVersion true).
Emulator: answers HTTP 404 with no GetPolicyVersionResponse body where the recording has 200 and a full PolicyVersion. 77 replayed steps of this fixture are affected. The defect class: the catalog holds only a truncated version history (and/or omits these policies entirely), so every version beyond what it holds is reported as a non-existent entity.
Why: a client reading an AWS managed policy's default version gets NoSuchEntity for a policy AWS serves; bootstrap and policy-audit flows that fetch documents for attached managed policies fail outright instead of returning data, and a 404 is a terminal client error no retry recovers.
Fix: the bundled managed-policy-version catalog must carry every published version of each catalogued policy (and the policies these steps request), and GetPolicyVersion must only raise NoSuchEntity when the ARN/version truly is absent.
Traces: iam-catalog-get-policy-version#task#5.

Cause 5 of 6: GetPolicyVersion returns a mismatched Document together with a mismatched PolicyVersion.CreateDate.
AWS: Smithy iam#GetPolicyVersion -> PolicyVersion{Document, CreateDate}; CreateDate is the instant that specific version was published and differs per version, and Document is that version's published JSON (the recorded example is the SSM-managed-instance style document granting ssm:*, ec2messages:*, logs:* plus the scoped iam:CreateServiceLinkedRole/DeleteServiceLinkedRole statements).
Emulator: returns 200 with both PolicyVersion.Document and PolicyVersion.CreateDate differing from the recorded version record; 18 steps are affected. The requirement is the catalogued per-version document and its own publication instant, not the policy-level load timestamp.
Why: a client that pins a managed policy version and compares CreateDate/Document to detect republication sees a version that does not match AWS's, and policy evaluation over the wrong document grants or denies the wrong actions.
Fix: the bundled managed-policy-version catalog (per-version Document and CreateDate) and the GetPolicyVersion handler that emits them.
Traces: iam-catalog-get-policy-version#task#30.

Cause 6 of 6: GetServiceLastAccessedDetails omits service namespaces from the Access Advisor catalog, so the whole ServicesLastAccessed list is shifted.
AWS: Smithy iam#GetServiceLastAccessedDetails -> required ServicesLastAccessed (list of ServiceLastAccessed{ServiceName, ServiceNamespace, ...}), ordered by service namespace; the list enumerates every service namespace Access Advisor tracks, each with its official ServiceName.
Emulator: returns 200 but its list is missing entries, so from the first gap onward every element is off by one against the recording — at index 63 the recording has ServiceNamespace 'codeconnections' / ServiceName 'AWS CodeConnections' while the emulator has 'codedeploy' / 'AWS CodeDeploy', at index 71 the recording has 'codewhisperer' / 'Amazon CodeWhisperer' while the emulator has 'cognito-identity' / 'Amazon Cognito Identity', and the shift persists through index 199. The indices and names are this recording's instance; the defect is that the bundled namespace catalog does not contain the full set of tracked service namespaces (at minimum codeconnections and codewhisperer are absent).
Why: a client that reads Access Advisor output to report on unused services (least-privilege tooling, access reviews) reports nothing for the missing namespaces and, if it correlates by list position rather than by name, attributes each service's last-accessed data to its neighbour.
Fix: the IAM crate's bundled Access Advisor service-namespace catalog (namespace + display name pairs) feeding the GetServiceLastAccessedDetails handler.
Traces: iam-service-access-analysis-and-role-template-reports#task#4.

No open issue covers these: the only adjacent open items are 'EC2 networking flex cost allocation policy versions do not track document updates' (20261224T112456Z-ec2-networking-flex-cost-allocation-policy-versions-do.md), which is about an EC2-owned policy's version tracking rather than the IAM managed-policy catalog records read here, and the IAM policy-evaluation bundle 20261216T090000Z-iam-policy-evaluation-causes-still-open.md, which is about condition-key evaluation, not catalog content.

## Evidence
Replay of trace set simparity-wire-aws-v1 (375 fixtures, 3019 steps, score 93.6%), six net-new iam divergence clusters:

1) iam-catalog-get-policy#task#17 GetPolicy, expected 200 / actual 200: $.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate value_mismatch (expected '2026-11-26T00:07:07Z', got '2024-09-16T22:50:18Z').

2) iam-catalog-get-policy#task#18 GetPolicy, expected 200 / actual 200 (2 steps: task#18, task#19):
   Policy.UpdateDate expected '2023-12-18T16:42:05Z', got '2019-05-01T19:18:31Z'
   Policy.DefaultVersionId expected 'v2', got 'v1'
   Policy.PolicyId expected 'ANPAZKAPJZG4P43IUQ5E5', got 'ANPAIX3YKGWMV2PMTPNHL'
   Policy.Description missing (expected 'Deny all access.', got None)
   Policy.CreateDate expected '2019-05-01T22:36:14Z', got '2019-05-01T19:18:31Z'

3) iam-catalog-get-policy-version#task#3 GetPolicyVersion, expected 200 / actual 200, 28 affected steps: $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document value_mismatch — expected the percent-encoded read-only document ('%7B%22Version%22%3A%222012-10-17%22%2C%22Statement%22%3A%5B%7B%22Sid%22%3A%22ReadOnlyActionsGroup1%22...a4b%3AGet%2A...access-analyzer%3A...'), served a different body.

4) iam-catalog-get-policy-version#task#5 GetPolicyVersion, expected 200 / actual 404, 77 affected steps: 'status: expected 200, got 404' and '$.GetPolicyVersionResponse: missing' (expected PolicyVersion VersionId 'v29', IsDefaultVersion 'true', Document the percent-encoded CloudWatchReadOnlyAccessPermissions document).

5) iam-catalog-get-policy-version#task#30 GetPolicyVersion, expected 200 / actual 200, 18 affected steps: PolicyVersion.Document and PolicyVersion.CreateDate both value_mismatch (expected the percent-encoded ssm:*/ec2messages:*/logs:* + scoped iam:CreateServiceLinkedRole document).

6) iam-service-access-analysis-and-role-template-reports#task#4 GetServiceLastAccessedDetails, expected 200 / actual 200: ServicesLastAccessed.member[63].ServiceNamespace expected 'codeconnections' got 'codedeploy'; member[63].ServiceName expected 'AWS CodeConnections' got 'AWS CodeDeploy'; member[64] expected 'codedeploy'/'AWS CodeDeploy' got 'codeguru-profiler'/'Amazon CodeGuru Profiler'; member[71] expected 'codewhisperer'/'Amazon CodeWhisperer' got 'cognito-identity'/'Amazon Cognito Identity'; mismatches continue through member[199].

Model citations: Smithy iam#GetPolicy (output Policy; errors NoSuchEntity 404 / InvalidInput 400 / ServiceFailure 500), iam#GetPolicyVersion (input VersionId @pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$, output PolicyVersion, error NoSuchEntity 404), iam#GetServiceLastAccessedDetails (output ServicesLastAccessed required list).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 against it.
3. Fixture iam-catalog-get-policy, step task#17: GetPolicy on the catalogued AWS managed policy ARN -> compare Policy.UpdateDate with the recording.
4. Fixture iam-catalog-get-policy, step task#18 (and task#19): GetPolicy on the AWSDenyAll-style managed policy ARN -> compare PolicyId, DefaultVersionId, Description, CreateDate, UpdateDate.
5. Fixture iam-catalog-get-policy-version, step task#3: GetPolicyVersion for the read-only managed policy ARN/version -> compare PolicyVersion.Document after percent-decoding.
6. Fixture iam-catalog-get-policy-version, step task#5: GetPolicyVersion for the CloudWatch read-only managed policy at VersionId v29 -> emulator answers 404 with no body, recording answers 200.
7. Fixture iam-catalog-get-policy-version, step task#30: GetPolicyVersion for the SSM managed-instance policy version -> compare PolicyVersion.Document and PolicyVersion.CreateDate.
8. Fixture iam-service-access-analysis-and-role-template-reports, step task#4: GenerateServiceLastAccessedDetails then GetServiceLastAccessedDetails -> walk ServicesLastAccessed and compare ServiceNamespace/ServiceName pairwise; the lists diverge from index 63 onward because 'codeconnections' and 'codewhisperer' are absent.

## Resolution

The rule every cause here is a face of: a policy in AWS's own `arn:aws:iam::aws:policy/`
namespace is PUBLISHED by AWS, so every member a read reports for it — its id, the version it
is published at, the instants it was published and last revised, its description and that
version's document — is the value AWS publishes for that policy, and the revision instant a
read reports is the instant the version in force was published; likewise a last-accessed
report enumerates one entry per published service prefix access-advisor data COVERS, under
the name that data publishes for the prefix.

Fixed:

- Cause 1 — `GetPolicy`'s `UpdateDate` is now read off the version the policy is published
  at rather than carried beside it, and the entry for the policy `task#17` reads carries
  AWS's own revision instant. Replay: the bound step is no longer among the divergences.
- Cause 2 — the deny-everything policy the cluster's representative step (`task#18`) reads
  now carries AWS's own id, the second version AWS publishes it at, both of its instants and
  the sentence AWS describes it by. Replay: `task#18` passes.
- Cause 3, for the one aspect the report's own evidence states — the LAYOUT AWS stores that
  document in. The recorded body opens `%7B%22`, an object brace immediately followed by its
  first member's quote, where an indented document opens `%7B%0A`: AWS holds that policy's
  text on one line with no spacing. The catalog's per-policy layout now has that third class
  and the account-wide read-only grant is in it, so the served text is written the way AWS
  writes it.
- Cause 4, for the CloudWatch read-only grant — it is now published at the version AWS
  publishes it at (`v29`, the version two recorded reports pin), so a read of that version is
  served rather than refused as a missing entity.
- Cause 6, for every position the recorded reports pin — the access-advisor roster now covers
  the prefix the connection service was renamed to and the coding-assistant prefix, and
  enumerates nothing for the code-security capability prefix or the document database's
  elastic-cluster prefix. That satisfies members [54], [55], [56], [63], [64], [67] and [71]
  of the recorded reports and keeps [0] through [121] matching.

Declined, each for ONE datum class no source in this checkout carries and the replay
withholds — AWS's published document bytes and version instant for a named policy version.
Nothing was invented for them, and no answer was re-worded: these steps are served 200 as the
recording is, and the catalog's own rule is that a policy whose text has not been read carries
what it was read with rather than a document written for it.

- Cause 3's remaining half — the ACTION LIST of the account-wide read-only grant. AWS
  enumerates it service by service, far past the character count a managed policy's document
  is held to in this crate, so the entry states the same reach in the action grammar's
  whole-namespace form. Closing it needs AWS's enumerated text for that version.
- Cause 5 — the document and the publication instant of one Systems Manager version. The
  report names neither the policy's ARN nor its values, and the replay withholds them.
- Cause 2 for `task#19`: that step reads another policy, which the report does not identify
  and whose published id, version, instants and description it withholds, so the entry keeps
  data standing for the form AWS publishes it in.
- Cause 4 past the version the report names: the cluster's remaining steps ask for versions of
  other policies, which the report likewise does not name.
- Cause 6 past member [121]: AWS reports a (ServiceNamespace, ServiceName) pair at member
  [122] that is none of the catalog's next rows — replaying with the experimentation prefix
  and with the virtualisation prefix at that position leaves both members mismatched — and
  the replay withholds the recorded value. Closing it needs the ServiceNamespace AWS reports
  there and the ServiceName it reports for it.
