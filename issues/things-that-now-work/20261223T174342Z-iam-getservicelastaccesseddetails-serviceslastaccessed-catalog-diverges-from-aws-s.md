Issue-Source: trace-sweep-divergence
Issue-Trace: iam-service-access-analysis-and-role-template-reports
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-service-access-analysis-and-role-template-reports
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceName
Issue-Key: iam|GetServiceLastAccessedDetails|2xx->2xx|$.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[*].ServiceNamespace
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: cd1f2401957d532aef0ca7cdaf71cb8e8c95f1ce

# iam GetServiceLastAccessedDetails ServicesLastAccessed catalog diverges from AWS's service list

> _Note: this issue was identified against the code base at commit `cd1f2401957d532aef0ca7cdaf71cb8e8c95f1ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceLastAccessedDetails

## Description
Cause 1 of 1: the set and ordering of ServiceLastAccessed entries the emulator returns for a service-granularity access-advisor report is not the set and ordering AWS returns, so the whole tail of the list is wrong from index 49 onward.

AWS: Smithy: GetServiceLastAccessedDetails output member ServicesLastAccessed (target ServicesLastAccessed, required) is a list of ServiceLastAccessed, whose ServiceName (required) and ServiceNamespace (required, @length 1..64, @pattern ^[\w-]*$) are the human-readable service name and the service's IAM namespace prefix; errors InvalidInputException (InvalidInput, 400) and NoSuchEntityException (NoSuchEntity, 404). The model does not enumerate which namespaces a completed report covers, so for the catalog itself this is recorded behavior only: the recording shows a COMPLETED service-level report that enumerates every service namespace IAM tracks, one entry per namespace, in a single fixed order, and that catalog contains the entry ServiceNamespace 'cleanrooms-ml' / ServiceName 'AWS Clean Rooms ML' positioned immediately before 'cloud9' / 'AWS Cloud9'. The catalog AWS serves is a property of the service, not of the account: each entry's identity is the (ServiceNamespace, ServiceName) pair, and its position is fixed by that one ordering — the per-report values (LastAuthenticated, LastAuthenticatedEntity, TotalAuthenticatedEntities) are the only account-specific parts and are not what diverges here.

Emulator: status is 200 and the envelope is well formed, but the emulated catalog omits entries AWS lists and carries entries at positions AWS does not use, so every member from index 49 to index 199 mismatches on both ServiceNamespace and ServiceName. At the first divergent position the emulator has already dropped one entry — ServicesLastAccessed.member[49] is 'cloud9' / 'AWS Cloud9' where AWS has 'cleanrooms-ml' / 'AWS Clean Rooms ML', and member[50] is 'cloudcontrolapi' / 'AWS Cloud Control API' where AWS has 'cloud9' / 'AWS Cloud9' — and further down the drift reverses, so member[57] is 'cloudshell' / 'AWS CloudShell' where AWS has 'cloudtrail' / 'AWS CloudTrail', member[58] is 'cloudtrail' where AWS has 'cloudwatch' / 'Amazon CloudWatch', and member[59] is 'cloudwatch' where AWS has 'codeartifact' / 'AWS CodeArtifact'. That reversal shows the divergence is not a single omission but a catalog whose membership and ordering both differ from AWS's.

Why: a client that reads an access-advisor report positionally or that looks a namespace up by the pair it expects gets the wrong service. Tooling that prunes permissions from service-last-accessed data (the normal consumer of this API) will attribute one service's last-accessed facts to a neighbouring service, and a namespace AWS reports on ('cleanrooms-ml' among them) is reported as absent from the account's tracked services altogether, so permissions for it are never considered.

Fix: the IAM GetServiceLastAccessedDetails handler and the service-namespace catalog it enumerates when it materialises ServicesLastAccessed — the table of (ServiceNamespace, ServiceName) pairs and the order it is emitted in must be the full AWS set in AWS's order, not an emulator-authored subset. No other member of the response diverges, so the per-entry serialisation is fine; only the catalog backing it is wrong.

Traces: iam-service-access-analysis-and-role-template-reports#task#4 (the only step in the cluster). No open issue owns this step — the replay reports owned_by empty for it, and the open IAM issues cover the managed-policy catalog (20261222T200958Z-iam-managed-policy-catalog-diverges-getpolicy-metadata-and.md) and the workload-identity surface, not the access-advisor service catalog.

## Evidence
Fixture iam-service-access-analysis-and-role-template-reports, step task#4, GetServiceLastAccessedDetails: expected status 200, actual status 200, but 151 positions of ServicesLastAccessed diverge (member[49]..member[199], ServiceName and ServiceNamespace).

Expected vs actual, first divergent positions:
- $.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[49].ServiceNamespace: expected 'cleanrooms-ml', got 'cloud9'
- member[49].ServiceName: expected 'AWS Clean Rooms ML', got 'AWS Cloud9'
- member[50].ServiceNamespace: expected 'cloud9', got 'cloudcontrolapi'
- member[50].ServiceName: expected 'AWS Cloud9', got 'AWS Cloud Control API'
- member[57].ServiceNamespace: expected 'cloudtrail', got 'cloudshell'
- member[57].ServiceName: expected 'AWS CloudTrail', got 'AWS CloudShell'
- member[58].ServiceNamespace: expected 'cloudwatch', got 'cloudtrail'
- member[59].ServiceNamespace: expected 'codeartifact', got 'cloudwatch'

The emulator is one entry AHEAD at member[49]-[50] (an AWS entry is missing) and one entry BEHIND by member[57]-[59] (entries AWS does not place there have been inserted), so both membership and order differ. Status, error code and the rest of the response envelope match; the divergence is confined to the ServicesLastAccessed catalog contents.

## Steps to Reproduce
1. Replay fixture iam-service-access-analysis-and-role-template-reports against the emulator.
2. At step task#4, GenerateServiceLastAccessedDetails has already produced a COMPLETED service-granularity job; call GetServiceLastAccessedDetails with that JobId and MaxItems large enough to return the whole report.
3. Compare ServicesLastAccessed entry-by-entry against the recorded response: from member[49] onwards every (ServiceNamespace, ServiceName) pair is offset against AWS's catalog — 'cleanrooms-ml'/'AWS Clean Rooms ML' is absent, and positions 57-59 carry the entry AWS places one slot earlier.
4. Equivalent direct check: look up the entry whose ServiceNamespace is 'cleanrooms-ml' in the emulator's ServicesLastAccessed; it is not present, though AWS reports it.

## Resolution
Fixed: every position this report's evidence pins. The catalog the report projects
(`src/state/reported_services.rs`) now carries `cleanrooms-ml` / 'AWS Clean Rooms ML' at its place
in the ascending order, enumerates nothing for the resource-API facade (`cloudcontrolapi`) or the
key-value capability published beside `cloudfront` (`cloudfront-keyvaluestore`), carries the
development service's own prefix (`codestar`), publishes the container deployment option's recorded
display name (`emr-containers`) and enumerates nothing for `entityresolution`. Replay: members
[49], [50], [57], [58], [59] now match, and so does every member from [0] through [121] — the first
divergence moved from member[49] to member[122].

Still open: `ServicesLastAccessed.member[*].ServiceName` and `.ServiceNamespace` diverge again at
member[122], past that verified prefix. AWS reports a pair there that is none of the catalog's next
rows — replaying with `evidently`, with `evs` and with `execute-api` at that position each leaves
both members mismatched — and the replay withholds the recorded value, so it cannot be named from
here. Closing it needs evidence of the same shape as the list above for the first position that
still differs: the index, the ServiceNamespace AWS reports there, and the ServiceName it reports for
it.
