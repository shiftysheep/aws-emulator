Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation.cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected|_registered_arn#15|Timeout|time.sleep(2)
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update|_registered_arn#15|Timeout|time.sleep(2)
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found|_public_inactive#3|AssertionError|assert inactive, f"the registry lists no inactive public {_PREFIX} resource type: {listed!r}"
Issue-Key: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id|run#19|KeyError|assert (ident, p["RoleName"], p["Arn"]) == (pid["Role"], n["Role"], out["RoleArn"]), (
Issue-Key: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types|run#28|AssertionError|assert got == want, f"load balancer read {got!r}, expected {want!r}"
Issue-Key: cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id|_returned#16|AssertionError|assert code == "returned", f"GetResource {type_name} refused: {code!r} {detail!r}"
Issue-Key: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled|run#31|AssertionError|assert props.get(key) == model.get(key), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: d3a6ac3fece0bbcbf6d7f362f7fa6b0304708168

# cloudcontrol__cloudformation: 6 net-new causes — GuardHook CreateResource never settles, no public third-party types in the registry, GetResource read models drop RoleName/Subnets and refuse an existing RouteTable, and the generated template omits StackName

> _Note: this issue was identified against the code base at commit `d3a6ac3fece0bbcbf6d7f362f7fa6b0304708168`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
Six net-new root causes found in the cloudcontrol__cloudformation behavioral surface. All six are in the same service pairing and are bundled here; each is numbered and carries its own failing check ids. A fixer must close all six before submitting. None of these is covered by an existing open issue: 20261220T201210Z-cloudcontrol-cloudformation-2-net-new-causes-createresource-s.md covers CreateResource model-validation wording for AWS::CloudFormation::StackSet, 20261222T125314Z-cloudcontrol-cloudformation-a-cloud-control-updateresource-on-aws.md covers UpdateResource on AWS::CloudFormation::Stack, 20261217T020047Z-cloudcontrol-cloudformation-logs-the-type-registry-exposes-no.md covers IMMUTABLE public types and the schema handlers block, and 20261218T084705Z-cloudcontrol-nine-net-new-causes-read-back-models.md covers read-back models dropping service defaults — none of them names the types or operations below.

=== Cause 1 of 6: Cloud Control CreateResource for AWS::CloudFormation::GuardHook never reaches a terminal OperationStatus ===
AWS: recorded behavior only (the Smithy model declares no settling contract). Cloud Control's CreateResource returns a ProgressEvent with a RequestToken, and GetResourceRequestStatus reports OperationStatus PENDING/IN_PROGRESS until the handler finishes, then SUCCESS (or FAILED with an ErrorCode). For AWS::CloudFormation::GuardHook — a synchronous registry write — the request settles promptly and the hook's ARN comes back as ProgressEvent.Identifier, after which CloudFormation DescribeType(Type="HOOK", TypeName=<Alias>) resolves that same ARN. Both recordings depend on that settling happening inside the check's own budget.
Emulator: both guard-hook checks end with `Error: Check timed out after 60.0s` — no assertion is ever reached. The only operations each check performs before its first assertion are ordinary S3 bucket/object setup, IAM CreateRole/PutRolePolicy, and then `CreateResource(TypeName="AWS::CloudFormation::GuardHook", DesiredState={Alias, RuleLocation.Uri, ExecutionRole, HookStatus, FailureMode, TargetOperations[, LogBucket, TargetFilters, StackFilters]})` followed by a GetResourceRequestStatus poll loop. Hypothesis: the GuardHook create request is accepted but its progress event stays PENDING/IN_PROGRESS forever (or the create call itself does not return), so the poll never terminates and the whole check is consumed by it.
Why: a client that creates a Guard hook through Cloud Control hangs instead of getting a hook. Every downstream behaviour the two recordings cover — the reserved-namespace Alias refusal (ValidationException, "Model validation failed (#/Alias: failed validation constraint for keyword [pattern])") and DescribeType answering TypeNotFoundException "The type '<alias>' cannot be found." for the refused alias, and the hook's CREATE_PRE_PROVISION/UPDATE_PRE_PROVISION evaluation of a stack — is unreachable.
Fix: the Cloud Control CreateResource handler for AWS::CloudFormation::GuardHook (its resource handler plus whatever drives request-status transitions) must drive the request to a terminal OperationStatus and publish Identifier.
Traces: cloudcontrol__cloudformation.cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected, cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update

=== Cause 2 of 6: the CloudFormation type registry publishes no public third-party resource types, so a never-activated public extension cannot be reached at all ===
AWS: Smithy: ListTypes input carries Visibility, ProvisioningType, Type (RegistryType) and Filters (TypeFilters, whose Category admits THIRD_PARTY and whose TypeNamePrefix filters by name prefix); output is TypeSummaries, paginated on NextToken. In a real account, ListTypes(Visibility=PUBLIC, Type=RESOURCE, ProvisioningType=NON_PROVISIONABLE, Filters={Category: THIRD_PARTY, TypeNamePrefix: "AWSQS::"}) lists the public AWS Quick Start extensions, each with IsActivated=false because a new account has activated none of them; DescribeType with that PublisherId then reports Visibility=PUBLIC and IsActivated=false, while DescribeType without a PublisherId is refused TypeNotFoundException "The type '<TypeName>' cannot be found."
Emulator: that ListTypes call returns an empty TypeSummaries across every page — the recording fails with `AssertionError: the registry lists no inactive public AWSQS:: resource type: []`. The registry holds no public third-party resource type at all.
Why: a client cannot discover, describe, or activate any public third-party extension, and the whole "listed but not activated" state — the state in which Cloud Control's ListResources/GetResource/CreateResource/UpdateResource/DeleteResource must all answer TypeNotFoundException "The type '<TypeName>' cannot be found." — does not exist in the emulator. The fixed text of that refusal is "The type '" + TypeName + "' cannot be found.", with TypeName taken from the request.
Fix: the CloudFormation type-registry state and its ListTypes/DescribeType handlers must carry public THIRD_PARTY resource types with IsActivated=false and a PublisherId, and the Cloud Control type-resolution path must refuse them as TypeNotFoundException until activated.
Traces: cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found

=== Cause 3 of 6: Cloud Control GetResource on AWS::IAM::Role answers Properties with no RoleName member ===
AWS: Smithy: GetResource output is ResourceDescription, whose Properties is the resource's read model as JSON. For AWS::IAM::Role, whose primary identifier is RoleName, the read model contains RoleName (equal to the identifier the call was made with), Arn, Policies, AssumeRolePolicyDocument and Tags.
Emulator: `KeyError: 'RoleName'` — GetResource(TypeName="AWS::IAM::Role", Identifier=<role name>) answers a Properties document that has no RoleName key, for a role CloudFormation had just provisioned under an explicit RoleName.
Why: a client reading a role through Cloud Control cannot recover the role's own name from the read model, so it cannot correlate the read back to the identifier it asked for, nor round-trip the model into a CreateResource/UpdateResource payload.
Fix: the Cloud Control read handler (and the read model it projects) for AWS::IAM::Role must include the primary identifier property RoleName.
Traces: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id

=== Cause 4 of 6: Cloud Control GetResource on AWS::ElasticLoadBalancingV2::LoadBalancer answers Properties with no Subnets ===
AWS: recorded behavior only for the resource schema; the read model of AWS::ElasticLoadBalancingV2::LoadBalancer reports Subnets as the list of subnet ids the load balancer was created in, alongside LoadBalancerArn, LoadBalancerName, Scheme and Type.
Emulator: GetResource answers LoadBalancerArn, LoadBalancerName, Scheme and Type correctly but Subnets is absent (reads as None), where the recording expects the list holding the stack's subnet id. The other four members matching exactly shows the handler is reached and only this property is dropped.
Why: a client reading a load balancer through Cloud Control sees no network placement, so it cannot tell which subnets the balancer occupies and cannot rebuild the resource from its own read model.
Fix: the Cloud Control read handler for AWS::ElasticLoadBalancingV2::LoadBalancer must project the balancer's subnet ids into the Subnets property.
Traces: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types

=== Cause 5 of 6: Cloud Control GetResource on AWS::EC2::RouteTable refuses an existing route table as not found ===
AWS: Smithy: GetResource declares ResourceNotFoundException (httpError 404) for an identifier that does not exist. A route table CloudFormation has just provisioned and reports as that stack resource's PhysicalResourceId does exist, so GetResource answers it; ResourceNotFoundException is reserved for an identifier with no resource behind it.
Emulator: GetResource(TypeName="AWS::EC2::RouteTable", Identifier=<the stack resource's PhysicalResourceId>) is refused with code `ResourceNotFoundException` and message `AWS::EC2::RouteTable Handler returned status FAILED: Resource of type 'AWS::EC2::RouteTable' with identifier '<rtb-id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)`, while the route table is live. In that message the fixed text is "<TypeName> Handler returned status FAILED: Resource of type '<TypeName>' with identifier '<identifier>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)"; the route-table id and request token are per-run values, and the defect is that this refusal is produced at all for a resource that exists.
Why: a client cannot read an EC2 route table through Cloud Control at all — a resource the emulator itself provisioned reads as gone, which also makes the stack's resources unmappable by their physical ids.
Fix: the Cloud Control read handler for AWS::EC2::RouteTable must resolve the route-table id (the same value CloudFormation reports as PhysicalResourceId) against EC2 state instead of answering NotFound.
Traces: cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id

=== Cause 6 of 6: the IaC generator's generated template omits StackName when it models an AWS::CloudFormation::Stack ===
AWS: recorded behavior only. CreateGeneratedTemplate over a resource entry {ResourceType: "AWS::CloudFormation::Stack", ResourceIdentifier: {StackId: <id>}} reaches Status COMPLETE with that resource COMPLETE, and GetGeneratedTemplate(Format="JSON") returns a template whose single AWS::CloudFormation::Stack resource carries the same Properties that Cloud Control's GetResource reports for that stack — StackName, TemplateBody, Tags, DisableRollback and EnableTerminationProtection all agreeing with the Cloud Control read model, with StackName equal to the stack's name and Tags equal to the tags it was created with.
Emulator: the generated template's Properties has no StackName (reads as None) while Cloud Control's GetResource for the same stack reports the stack's name — `AssertionError: StackName is None in the generated template, '<stack name>' in Cloud Control`. The generator therefore emits a stack resource that cannot be deployed, since StackName is where the stack's identity lives.
Why: a client using the IaC generator to import an existing stack gets a template that does not name the stack, so re-deploying it mints a differently-named stack (or is refused), and the generated template disagrees with the Cloud Control read model it is documented to be derived from.
Fix: the CreateGeneratedTemplate/GetGeneratedTemplate resource-modelling path must project the Cloud Control read model's properties — StackName first — into the generated resource's Properties for AWS::CloudFormation::Stack.
Traces: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled

## Evidence
All seven failing checks are from the behavioral suite replay against this build (cloudcontrol__cloudformation 5/15 passed, 10 failed; three of the ten are already owned by open issues and are skipped).

Cause 1 — expected: CreateResource for AWS::CloudFormation::GuardHook settles to a terminal OperationStatus so the check can assert the hook's registry ARN and the reserved-Alias ValidationException. Actual:
  [mismatch] cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected -> Error: Check timed out after 60.0s
  [mismatch] cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update -> Error: Check timed out after 60.0s

Cause 2 — expected: at least one public THIRD_PARTY RESOURCE type under the AWSQS:: prefix with IsActivated=false. Actual:
  AssertionError: the registry lists no inactive public AWSQS:: resource type: []
(call: list_types(Visibility="PUBLIC", Type="RESOURCE", MaxResults=100, ProvisioningType="NON_PROVISIONABLE", Filters={"Category": "THIRD_PARTY", "TypeNamePrefix": "AWSQS::"}), paged to exhaustion)

Cause 3 — expected: GetResource("AWS::IAM::Role", <role name>) Properties contains RoleName == the role name and Arn == the stack's RoleArn output. Actual:
  KeyError: 'RoleName'   (at `assert (ident, p["RoleName"], p["Arn"]) == (pid["Role"], n["Role"], out["RoleArn"])`)

Cause 4 — expected vs actual (GetResource on AWS::ElasticLoadBalancingV2::LoadBalancer):
  actual:   {'LoadBalancerArn': 'arn:aws:elasticloadbalancing:...:loadbalancer/net/<name>/<hex>', 'LoadBalancerName': '<name>', 'Scheme': 'internal', 'Type': 'network', 'Subnets': None}
  expected: {'LoadBalancerArn': '...same...', 'LoadBalancerName': '<name>', 'Scheme': 'internal', 'Type': 'network', 'Subnets': ['<the stack's subnet id>']}

Cause 5 — expected: GetResource("AWS::EC2::RouteTable", <PhysicalResourceId>) returns the live route table. Actual:
  AssertionError: GetResource AWS::EC2::RouteTable refused: 'ResourceNotFoundException' "AWS::EC2::RouteTable Handler returned status FAILED: Resource of type 'AWS::EC2::RouteTable' with identifier '<rtb-id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)"

Cause 6 — expected: the generated template's AWS::CloudFormation::Stack Properties agree with Cloud Control's read model for StackName/TemplateBody/Tags/DisableRollback/EnableTerminationProtection. Actual:
  AssertionError: StackName is None in the generated template, '<stack name>' in Cloud Control

## Steps to Reproduce
Replay the behavioral suite and re-run the seven cloudcontrol__cloudformation checks listed in trace_ids. Per cause:

Cause 1: create an S3 bucket holding a Guard rule file and an IAM role trusted by hooks.cloudformation.amazonaws.com, then call cloudcontrol CreateResource(TypeName="AWS::CloudFormation::GuardHook", DesiredState={"Alias": "Simreal::X::G<hex>", "RuleLocation": {"Uri": "s3://<bucket>/<key>"}, "ExecutionRole": "<role arn>", "HookStatus": "DISABLED", "FailureMode": "WARN", "TargetOperations": ["STACK"]}) and poll GetResourceRequestStatus(RequestToken=...) — it never leaves PENDING/IN_PROGRESS.

Cause 2: cloudformation list_types(Visibility="PUBLIC", Type="RESOURCE", ProvisioningType="NON_PROVISIONABLE", Filters={"Category": "THIRD_PARTY", "TypeNamePrefix": "AWSQS::"}) across all pages — TypeSummaries is empty.

Cause 3: deploy a stack with CAPABILITY_NAMED_IAM containing an AWS::IAM::Role with an explicit RoleName, then cloudcontrol get_resource(TypeName="AWS::IAM::Role", Identifier=<that role name>) and json.loads(ResourceDescription.Properties) — no "RoleName" key.

Cause 4: deploy a stack with an internal network AWS::ElasticLoadBalancingV2::LoadBalancer in one subnet, then cloudcontrol get_resource(TypeName="AWS::ElasticLoadBalancingV2::LoadBalancer", Identifier=<the balancer ARN>) — Properties has no Subnets.

Cause 5: deploy a stack with an AWS::EC2::RouteTable, read its PhysicalResourceId with DescribeStackResource, then cloudcontrol get_resource(TypeName="AWS::EC2::RouteTable", Identifier=<that id>) — refused 404 ResourceNotFoundException/HandlerErrorCode NotFound.

Cause 6: cloudcontrol create_resource(TypeName="AWS::CloudFormation::Stack", DesiredState={"StackName": <name>, "TemplateBody": <inner template>, "Tags": [...]}), then cloudformation create_generated_template(GeneratedTemplateName=<n>, Resources=[{"ResourceType": "AWS::CloudFormation::Stack", "ResourceIdentifier": {"StackId": <id>}}]), wait for COMPLETE, and get_generated_template(Format="JSON") — the modelled resource's Properties omits StackName.
