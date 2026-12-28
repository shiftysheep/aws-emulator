Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-client-token-length-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-client-token-length-bounds cloudcontrol-create-desired-state-length-floor cloudcontrol-create-desired-state-over-modelled-length-accepted cloudcontrol-create-resource-type-name-and-version-length-edges cloudcontrol-create-resource-type-name-and-version-pattern-edges cloudcontrol-delete-identifier-pattern cloudcontrol-delete-resource-type-name-and-version-length-edges cloudcontrol-delete-resource-type-name-and-version-pattern-edges cloudcontrol-update-patch-document-length-floor update-resource-patch-document-length-bounds
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|GetResource|2xx->2xx|$.ResourceDescription.Properties
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 0693c4d183907fd18d78771e9680e6b1bdeabe05

# cloudcontrolapi: GetResource on AWS::Logs::LogGroup omits the read-only LogGroupArn property from the resource model

> _Note: this issue was identified against the code base at commit `0693c4d183907fd18d78771e9680e6b1bdeabe05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
Single root cause, reproduced by 12 recorded steps across 11 fixtures (one divergence cluster, divergence_key service=cloudcontrolapi|GetResource|status=200->200|keys=$.ResourceDescription.Properties).

Cause 1 of 1: the Cloud Control read model for AWS::Logs::LogGroup is serialized without the LogGroupArn property.

AWS: Cloud Control's GetResource returns ResourceDescription.Properties as the resource type's read model, serialized as a JSON document. For AWS::Logs::LogGroup that read model carries BOTH ARN forms of the log group, because CloudWatch Logs itself publishes both. Smithy (com.amazonaws.cloudwatchlogs#LogGroup): member `arn` targets Arn and is documented "The Amazon Resource Name (ARN) of the log group. This version of the ARN includes a trailing :* after the log group name."; member `logGroupArn` targets Arn and is documented "The Amazon Resource Name (ARN) of the log group. This version of the ARN doesn't include a trailing :* after the log group name.", to be used "In the logGroupIdentifier input field in many CloudWatch Logs APIs", "In the resourceArn field in tagging APIs" and in IAM policies for TagResource/UntagResource/ListTagsForResource. The resource schema surfaces them as the read-only properties `Arn` (arn:aws:logs:<region>:<account>:log-group:<LogGroupName>:*) and `LogGroupArn` (arn:aws:logs:<region>:<account>:log-group:<LogGroupName>, no trailing :*). Recorded behavior confirms it: the recorded 200 answer for GetResource on a log group created through CreateResource carries the nine properties FieldIndexPolicies, RetentionInDays, BearerTokenAuthenticationEnabled, LogGroupClass, LogGroupName, Arn, LogGroupArn, DeletionProtectionEnabled and DataProtectionPolicy.

Emulator: the same GetResource answers 200 with a Properties document holding only eight of those nine members — LogGroupName, Arn, LogGroupClass, RetentionInDays, DataProtectionPolicy, FieldIndexPolicies, DeletionProtectionEnabled, BearerTokenAuthenticationEnabled. `LogGroupArn` is absent entirely (not null, not empty — the key is not serialized). Every other member, including the trailing-:* `Arn`, matches the recording value for value; only the no-:* ARN form is dropped. The status, the error-free verdict and the surrounding ProgressEvent steps are all correct, so the handler is reached and only this one property is missing from its projection.

Why: LogGroupArn is the ARN form that CloudWatch Logs' own APIs require — logGroupIdentifier inputs, resourceArn in TagResource/UntagResource/ListTagsForResource, and IAM policy statements for those three actions. A client that reads a log group through Cloud Control and then feeds Properties["LogGroupArn"] into any of those calls gets a KeyError/None instead of an ARN, and cannot derive it safely either (stripping ":*" off Arn is the caller guessing at a property AWS publishes). Drift detection and read-model round-tripping against a template that declares the resource also see a model missing a property AWS always returns, so a read-modify-write through Cloud Control silently loses it.

Fix: the Cloud Control read-handler / property projection for AWS::Logs::LogGroup — the code that builds ResourceDescription.Properties for that type must emit LogGroupArn (the log group ARN without the trailing ":*") alongside the existing Arn, rather than omitting it. The underlying log-group state already holds the name, account and region needed to form it, since Arn is produced correctly.

Not already covered: the cluster carries no owned_by and no stub_path. The nearest open issues are 20261224T102405Z-cloudcontrol-2-net-new-causes-getresource-on-aws.md (GetResource on AWS::AppConfig::Deployment omits State) and 20261222T171506Z-cloudcontrol-cloudformation-6-net-new-causes-guardhook-createresource.md (GetResource read models dropping RoleName on AWS::IAM::Role and Subnets on AWS::ElasticLoadBalancingV2::LoadBalancer). Both are behavioral issues about other resource types and neither carries this replay key, so this divergence is net-new.

Traces: cloudcontrol-create-client-token-length-bounds#task#5 (representative) and the other 11 steps in the cluster: cloudcontrol-create-desired-state-length-floor#task#4, cloudcontrol-create-desired-state-over-modelled-length-accepted#task#3, cloudcontrol-create-resource-type-name-and-version-length-edges#task#6, cloudcontrol-create-resource-type-name-and-version-pattern-edges#task#6, cloudcontrol-delete-identifier-pattern#task#3, cloudcontrol-delete-resource-type-name-and-version-length-edges#task#5, cloudcontrol-delete-resource-type-name-and-version-pattern-edges#task#5, cloudcontrol-update-patch-document-length-floor#task#3, cloudcontrol-update-patch-document-length-floor#task#6, update-resource-patch-document-length-bounds#task#4, update-resource-patch-document-length-bounds#task#7.

## Evidence
Wire replay of simparity-wire-aws-v1 against this build: 261 steps, 249 passed, 12 mismatched, all 12 in ONE cluster.

Cluster: service=cloudcontrolapi, operation=GetResource, verdict=mismatch, expected_status=200, actual_status=200, diverging key $.ResourceDescription.Properties, affected_count=12, stub_path="", owned_by=[].

Representative step cloudcontrol-create-client-token-length-bounds#task#5:
  detail: $.ResourceDescription.Properties: value_mismatch
  expected (9 members): {"FieldIndexPolicies":[],"RetentionInDays":1,"BearerTokenAuthenticationEnabled":false,"LogGroupClass":"STANDARD","LogGroupName":"<log group name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<log group name>:*","LogGroupArn":"arn:aws:logs:<region>:<account>:log-group:<log group name>","DeletionProtectionEnabled":false,"DataProtectionPolicy":{}}
  actual   (8 members): {"LogGroupName":"<log group name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<log group name>:*","LogGroupClass":"STANDARD","RetentionInDays":1,"DataProtectionPolicy":{},"FieldIndexPolicies":[],"DeletionProtectionEnabled":false,"BearerTokenAuthenticationEnabled":false}
  delta: expected-minus-actual = {"LogGroupArn"}; actual-minus-expected = {} — member ordering differs but is not the defect.

The generated log-group name, the account id and the region in the ARNs above are one run's values filling the template; the requirement is that LogGroupArn is present and equals the log group ARN with no trailing ":*", formed from the same name/account/region the correctly-serialized Arn is formed from.

Smithy citation: com.amazonaws.cloudwatchlogs#LogGroup, member arn -> Arn ("includes a trailing :*") and member logGroupArn -> Arn ("doesn't include a trailing :*", required for logGroupIdentifier inputs, resourceArn in tagging APIs, and IAM permissions for TagResource/UntagResource/ListTagsForResource).

## Steps to Reproduce
1. Replay fixture cloudcontrol-create-client-token-length-bounds and stop at step task#5 (or any of the 11 other steps listed in the description — each performs the same read).
2. Through Cloud Control, CreateResource(TypeName="AWS::Logs::LogGroup", DesiredState={"LogGroupName": <name>, "RetentionInDays": 1}) and wait for the request to reach SUCCESS.
3. Call GetResource(TypeName="AWS::Logs::LogGroup", Identifier=<name>) and json.loads(ResourceDescription.Properties).
4. Observe the parsed object has no "LogGroupArn" key, while it does carry "Arn" ending in ":*". AWS returns both: Arn with the trailing ":*" and LogGroupArn without it.
