Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified
Issue-Key: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified|run#37|AssertionError|assert got == want, f"DescribeBroker {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mq#mq
Issue-Commit: 75f428ee636989b8cb5bc651b5b3feea14371a48

# cloudformation__mq: DescribeBroker reports a three-component EngineVersion ('5.19.0') for a broker created with the two-component version the request supplied ('5.19')

> _Note: this issue was identified against the code base at commit `75f428ee636989b8cb5bc651b5b3feea14371a48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBroker

## Description
1 root cause, grounded in the failing behavioral check the replay report lists under the heading '### cloudformation__mq'. The check is NOT marked ALREADY FILED or OWNED in this report, so no open issue carries its replay key. The other two failures under that heading are owned by 20261216T234230Z-cloudformation-mq-an-out-of-enum-aws-amazonmq.md and 20261211T013219Z-cloudformation-mq-an-amazon-mq-resource-refused-by.md and are untouched by this one.

=== Cause 1 of 1: the broker's EngineVersion is rewritten into a patch-level form instead of being echoed as submitted. Failing check: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified ===

AWS: Smithy (com.amazonaws.mq) models the engine version as an opaque string on both sides — CreateBroker's input member EngineVersion targets __string (jsonName engineVersion) and DescribeBroker's output member EngineVersion targets __string (jsonName engineVersion); neither carries a pattern, an enum or any normalization trait, and nothing in the model licenses the service to rewrite the value. Recorded behavior: a broker created from an AWS::AmazonMQ::Broker whose EngineVersion property is the two-component value the request supplied reads back from DescribeBroker with EngineVersion exactly that same string, character for character, alongside the BrokerName, EngineType, DeploymentMode, HostInstanceType, PubliclyAccessible, SubnetIds and SecurityGroups the request supplied.
Emulator: DescribeBroker answers 200 with every other member correct but EngineVersion expanded to a three-component form — the submitted major.minor is reported as major.minor.0, i.e. the handler appends a patch component the request never supplied.
Why: a client that compares the engine version it deployed with the engine version the service reports — CloudFormation drift detection, an idempotent redeploy that diffs template properties against live state, or any inventory that pins the broker's version — reads a value it never submitted and concludes the broker diverges from its template. The same mismatch breaks a conditional UpdateBroker that only proceeds when the live EngineVersion equals the intended one.
Fix: the mq crate's CreateBroker handler and broker state (and the DescribeBroker serializer that reads it) — store and report the EngineVersion string exactly as submitted; do not canonicalize it to major.minor.patch. The same value must come back from DescribeBroker, ListBrokers and the CloudFormation resource's attributes.
Traces: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified.

## Evidence
Replay report, service heading '### cloudformation__mq' (3 of 4 checks failed; this one unowned and not ALREADY FILED):

  #### [mismatch] cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified
  File "check_cloudformation__mq_deploy_amazonmq_broker_engine_version_rejected_then_config_association_verified.py", line 369, in run
  assert got == want, f"DescribeBroker {got!r}, expected {want!r}"
  AssertionError: DescribeBroker {..., 'EngineType': 'ActiveMQ', 'EngineVersion': '5.19.0', 'DeploymentMode': 'SINGLE_INSTANCE', 'HostInstanceType': 'mq.t3.micro', 'PubliclyAccessible': False, ...}, expected {..., 'EngineType': 'ActiveMQ', 'EngineVersion': '5.19', 'DeploymentMode': 'SINGLE_INSTANCE', 'HostInstanceType': 'mq.t3.micro', 'PubliclyAccessible': False, ...}

  Expected (AWS): DescribeBroker.EngineVersion is the exact string the template's EngineVersion property carried.
  Actual (emulator): the same value with a '.0' patch component appended. Every other compared member (BrokerArn, BrokerName, EngineType, DeploymentMode, HostInstanceType, PubliclyAccessible, SubnetIds, SecurityGroups) matches. The broker name, broker id, subnet id, security-group id and account id in the quoted response are per-run values from the request and the environment and are not requirements; the rewriting of the submitted version string is.

Model evidence (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json): CreateBroker input EngineVersion -> __string (jsonName engineVersion), POST /v1/brokers; DescribeBroker output EngineVersion -> __string (jsonName engineVersion), GET /v1/brokers/{BrokerId}; no pattern, enum or default on either.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), check cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified.
2. CreateStack with an AWS::AmazonMQ::Broker whose Properties are {BrokerName: <name>, EngineType: 'ACTIVEMQ', EngineVersion: '5.19' (a two-component major.minor version), DeploymentMode: 'SINGLE_INSTANCE', HostInstanceType: 'mq.t3.micro', PubliclyAccessible: false, Users: [...], SubnetIds: [<subnet>], SecurityGroups: [<sg>]}; poll DescribeStacks to CREATE_COMPLETE.
3. Call DescribeBroker with the broker id the stack produced and read EngineVersion: it is '5.19.0' where the request supplied '5.19'.
4. Expected after a fix: DescribeBroker reports EngineVersion '5.19' — the exact string submitted — with every other member unchanged; the same value is reported by ListBrokers and by the CloudFormation resource's attributes.
