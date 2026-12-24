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
Issue-Commit: bf73a64d77fe2b6b1f3e06c486e96effa65a9a16

# iam Access Advisor service catalog diverges: an extra namespace entry displaces every later ServicesLastAccessed entry

> _Note: this issue was identified against the code base at commit `bf73a64d77fe2b6b1f3e06c486e96effa65a9a16`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceLastAccessedDetails

## Description
Cause 1 of 1: GetServiceLastAccessedDetails serves a ServicesLastAccessed catalog whose entries do not line up with AWS's, because the emulator's catalog carries a service namespace AWS does not report at that position and mislabels an adjacent one. The insertion shifts every following entry by one slot, so the whole tail of the list is wrong.

AWS: GetServiceLastAccessedDetails answers 200 with ServicesLastAccessed, one entry per AWS service namespace the Access Advisor job covered, each entry carrying ServiceNamespace (the IAM service prefix) and ServiceName (that service's display name). Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): GetServiceLastAccessedDetails output member ServicesLastAccessed -> list ServicesLastAccessed, required; the model does not enumerate which namespaces appear or what their display names are, so for the catalog's membership, ordering and labels this is recorded behavior only. The recording shows AWS's run of entries at the point where the two lists part company as: ServiceNamespace 'cassandra' with ServiceName 'Amazon Keyspaces (for Apache Cassandra)', then 'ce' / 'AWS Cost Explorer Service', then 'chatbot' / 'AWS Chatbot', then 'chime' / 'Amazon Chime', then 'cleanrooms' / 'AWS Clean Rooms' — with no 'cases' entry anywhere in that run.

Emulator: answers 200 but places ServiceNamespace 'cases' / ServiceName 'Amazon Connect Cases' immediately ahead of 'cassandra', and labels the 'cassandra' entry 'Amazon Keyspaces' rather than AWS's 'Amazon Keyspaces (for Apache Cassandra)'. Because that extra entry is inserted and nothing is dropped, every entry after it sits one slot later than AWS reports it: where AWS has 'ce' the emulator has 'cassandra', where AWS has 'chatbot' the emulator has 'ce', where AWS has 'chime' the emulator has 'chatbot', and so on. The replay reports the resulting ServiceNamespace/ServiceName mismatches continuously from the insertion point to the last member of the list, so the divergence is the whole tail of the catalog, not two isolated entries. Hypothesis: the emulator builds the catalog by sorting its own namespace table lexicographically, and 'cases' sorts before 'cassandra', whereas AWS's reported catalog simply does not contain that namespace entry here.

Why: a client reading an Access Advisor report cannot trust any entry past the insertion point. Code that correlates ServicesLastAccessed with a request's ordering, pairs the list positionally with a second Access Advisor call (for example a GetServiceLastAccessedDetailsWithEntities follow-up per index), or diffs the report against a reference list of service namespaces attributes each service's last-accessed data to the neighbouring service, and a client looking a service up by display name never finds Amazon Keyspaces under the name AWS publishes for it.

Fix: the static Access Advisor service-namespace catalog that the GetServiceLastAccessedDetails handler serializes into ServicesLastAccessed — the catalog's membership (the 'cases' entry AWS does not report in this run) and the ServiceName label it carries for the 'cassandra' namespace.

Traces: iam-service-access-analysis-and-role-template-reports#task#4.

## Evidence
Fixture iam-service-access-analysis-and-role-template-reports, step task#4, operation GetServiceLastAccessedDetails, service iam. Expected status 200, actual status 200 — the divergence is in the response body.

Expected (recorded AWS response), $.GetServiceLastAccessedDetailsResponse.GetServiceLastAccessedDetailsResult.ServicesLastAccessed.member[...]:
  [44] ServiceNamespace 'cassandra', ServiceName 'Amazon Keyspaces (for Apache Cassandra)'
  [45] ServiceNamespace 'ce', ServiceName 'AWS Cost Explorer Service'
  [46] ServiceNamespace 'chatbot', ServiceName 'AWS Chatbot'
  [47] ServiceNamespace 'chime', ServiceName 'Amazon Chime'
  [48] ServiceNamespace 'cleanrooms', ServiceName 'AWS Clean Rooms'

Actual (emulator):
  [44] ServiceNamespace 'cases', ServiceName 'Amazon Connect Cases'   <- entry AWS does not report in this run
  [45] ServiceNamespace 'cassandra', ServiceName 'Amazon Keyspaces'   <- displaced, and mislabelled
  [46] ServiceNamespace 'ce', ServiceName 'AWS Cost Explorer Service'
  [47] ServiceNamespace 'chatbot', ServiceName 'AWS Chatbot'
  [48] ServiceNamespace 'chime', ServiceName 'Amazon Chime'

The replay's divergence key lists mismatching ServiceName/ServiceNamespace members from the insertion point through the final member of the list (member[199]), i.e. every entry after the inserted one is off by one position. Both halves of the divergence are structural: the presence of the 'cases' entry, and the ServiceName text for the 'cassandra' namespace ('Amazon Keyspaces' vs AWS's 'Amazon Keyspaces (for Apache Cassandra)'). No per-run value (job id, timestamp, request id) is involved.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture iam-service-access-analysis-and-role-template-reports and let it reach step task#4.
3. That step calls iam GenerateServiceLastAccessedDetails for the probe principal and then GetServiceLastAccessedDetails with the returned JobId.
4. Compare the ServicesLastAccessed list in the 200 response against the recorded AWS response element by element: from the entry where AWS reports ServiceNamespace 'cassandra', the emulator instead reports 'cases'/'Amazon Connect Cases' and every subsequent namespace/name pair is one position later than AWS reports it; the 'cassandra' entry also carries ServiceName 'Amazon Keyspaces' instead of 'Amazon Keyspaces (for Apache Cassandra)'.

## Resolution

Fixed: the catalog's membership and labels at the positions this report enumerates. The
report enumerates one entry per service prefix the published access-advisor data covers and
no entry for any other prefix, so the prefix a product's cases capability is published under
is now a row a read accepts and no report enumerates, and the Keyspaces namespace carries the
name that data publishes for it (`src/state/reported_services.rs`). Replaying
iam-service-access-analysis-and-role-template-reports#task#4 then agrees element by element
from the start of the list through the run this report cites — the cited positions report
'cassandra', 'ce', 'chatbot', 'chime' and 'cleanrooms' — and on past it: four more rows the
same rule corrects were found the same way, by replaying position by position (the elastic
DocumentDB prefix and the activation and support prefixes of one appliance family are rows no
report enumerates; the appliance-and-software service and the inference service are rows every
report does, the latter absent from the catalog altogether).

Still open: `ServicesLastAccessed.member[*].ServiceName` past that verified prefix. The first
position that still differs is member[118], whose ServiceNamespace MATCHES ('emr-containers')
while its ServiceName does not, and member[120] after it. The replay withholds the recorded
names, and the spellings the service's own documentation, its `sdkId` and the recorded Service
Quotas inventory publish for that prefix were each tried and rejected. Closing it needs the
same evidence shape this report carries for the positions it enumerates: the index, the
recorded ServiceNamespace and the recorded ServiceName at the first still-diverging position.
