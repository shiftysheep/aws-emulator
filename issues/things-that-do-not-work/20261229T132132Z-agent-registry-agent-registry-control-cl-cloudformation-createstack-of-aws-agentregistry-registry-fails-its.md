Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-registry__agent-registry-control__cloudformation.deploy-registry-authorizer-type-change-replaces-registry agent-registry__agent-registry-control__cloudformation.deploy-registry-custom-jwt-without-authorizer-configuration-rejected
Issue-Key: agent-registry__agent-registry-control__cloudformation.deploy-registry-authorizer-type-change-replaces-registry|run#20|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: agent-registry__agent-registry-control__cloudformation.deploy-registry-custom-jwt-without-authorizer-configuration-rejected|run#15|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Trace-Services: com.amazonaws.agentregistry#AgentRegistry com.amazonaws.agentregistrycontrol#AgentRegistryControl com.amazonaws.cloudformation#CloudFormation
Issue-Commit: c59fcf127803febb0ce18d076ffbe13bc2302fe7

# cloudformation: CreateStack of AWS::AgentRegistry::Registry fails its create handler and rolls the stack back, so no registry can be deployed by CloudFormation

> _Note: this issue was identified against the code base at commit `c59fcf127803febb0ce18d076ffbe13bc2302fe7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose only resource is an AWS::AgentRegistry::Registry never reaches CREATE_COMPLETE — the resource goes CREATE_FAILED and the stack ends ROLLBACK_COMPLETE.
Failing checks: agent-registry__agent-registry-control__cloudformation.deploy-registry-authorizer-type-change-replaces-registry, agent-registry__agent-registry-control__cloudformation.deploy-registry-custom-jwt-without-authorizer-configuration-rejected.

AWS: CreateStack with a template declaring a single resource of type AWS::AgentRegistry::Registry whose Properties are {"Name": <registry name>, "AuthorizerType": "AWS_IAM"} provisions one registry and the stack settles CREATE_COMPLETE. The resource's Ref resolves to the registry ARN and Fn::GetAtt ["<logical id>", "RegistryId"] to the registry id, so a stack Output built from them reads arn:<partition>:agent-registry:<region>:<account>:registry/<registry id>. The handler's backing call is agent-registry-control CreateRegistry — Smithy: CreateRegistry POST /registries, HTTP 202, input member `name` @required @length min 1 max 64 @pattern ^[a-zA-Z0-9][a-zA-Z0-9_\-\.\/]*$, `discoveryConfiguration` optional, output member `registryArn` @required @pattern ^arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/[a-zA-Z0-9]{12,16}$; modeled errors ValidationException (400), ConflictException (409), AccessDeniedException (403), ServiceQuotaExceededException (402), ThrottlingException (429), InternalServerException (500). The template's AuthorizerType AWS_IAM is the registry's discovery authorizer, which agent-registry-control GetRegistry then reads back as discoveryConfiguration == {"authorizerType": "AWS_IAM"}. The registry names used here are ctx.unique_name("sim2real-...") values well inside that length and pattern, and nothing in the template is optional-but-missing, so AWS accepts the create.

Emulator: the stack is accepted and then immediately rolls back. DescribeStackEvents' decisive rows for the first check are [('Index','CREATE_FAILED'), ('Index','DELETE_COMPLETE'), (<stack name>,'ROLLBACK_COMPLETE')] and for the second [('Shelf','CREATE_FAILED'), ('Shelf','DELETE_COMPLETE'), (<stack name>,'ROLLBACK_COMPLETE')] — i.e. the resource type IS dispatched (a create handler ran and a rollback delete ran), but the create handler reports failure for a template AWS provisions. The replay prints only the decisive (logical id, status) pairs, so the ResourceStatusReason carried on the CREATE_FAILED row is not in the output and the emulator's stated reason is not quoted here; the deterministic, observed divergence is the terminal stack status ROLLBACK_COMPLETE where AWS gives CREATE_COMPLETE. Note the plain agent-registry/agent-registry-control data-plane checks all pass (14/14), so CreateRegistry itself answers — the defect is on the CloudFormation provisioning path into it, not in the control-plane operation.

Why: a client cannot deploy an agent registry through CloudFormation at all. Every stack that declares AWS::AgentRegistry::Registry comes back ROLLBACK_COMPLETE with no registry created and no Outputs, so infrastructure-as-code consumers get a hard deployment failure instead of a registry, and the entire downstream deploy surface is unreachable and unverified: create-only replacement on an AuthorizerType change (AWS_IAM -> CUSTOM_JWT must mint a NEW registry id under the same name), the rollback path for a CUSTOM_JWT change submitted with no AuthorizerConfiguration (must end UPDATE_ROLLBACK_COMPLETE with a resource-handler reason wrapping ValidationException/InvalidRequest and leave the original IAM registry serving), and the stack-delete path that must make the registry answer ResourceNotFoundException.

Fix: the CloudFormation AWS::AgentRegistry::Registry resource provisioner in the cloudformation service crate — the create handler that maps template Properties (Name, AuthorizerType, DiscoveryConfiguration.AuthorizerConfiguration.CustomJWTAuthorizer) onto the agent-registry-control CreateRegistry request, and the Ref / Fn::GetAtt RegistryId attribute resolution that feeds the stack Outputs. If the create handler is deliberately refusing the request, its refusal is the bug: an AWS_IAM registry with only a Name is a valid create.

Not covered by an existing issue: open issue 20261109T123400Z-cloudformation-schemas-createstack-refuses-aws-eventschemas-registry-registrypolicy.md is a different resource family (AWS::EventSchemas::Registry/RegistryPolicy/Schema) and a different failure mode (CreateStack refused outright as an unrecognized type); here the type is recognized and the create handler itself fails.

Traces: the two failing checks named above, both dying on the first `assert status == "CREATE_COMPLETE"` after wait_stack on the initial AWS_IAM template.

## Evidence
Expected (AWS): wait_stack(cfn, stack_id) returns 'CREATE_COMPLETE' for a stack whose single resource is {"Type": "AWS::AgentRegistry::Registry", "Properties": {"Name": "<unique name>", "AuthorizerType": "AWS_IAM"}}; stack Outputs then carry IndexArn/ShelfArn == arn:<partition>:agent-registry:<region>:<account>:registry/<RegistryId>, and agent-registry-control GetRegistry(registryId=<RegistryId>) returns discoveryConfiguration == {"authorizerType": "AWS_IAM"}.

Actual (emulator), check deploy-registry-authorizer-type-change-replaces-registry:
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Index', 'CREATE_FAILED'), ('Index', 'DELETE_COMPLETE'), ('sim2real-xsvc-arjwt-<suffix>', 'ROLLBACK_COMPLETE')]
  (check_..._deploy_registry_authorizer_type_change_replaces_registry.py line 274, `assert status == "CREATE_COMPLETE"`)

Actual (emulator), check deploy-registry-custom-jwt-without-authorizer-configuration-rejected:
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Shelf', 'CREATE_FAILED'), ('Shelf', 'DELETE_COMPLETE'), ('sim2real-xsvc-arnocfg-<suffix>', 'ROLLBACK_COMPLETE')]
  (check_..._deploy_registry_custom_jwt_without_authorizer_configuration_rejected.py line 281, same assertion)

The stack names shown ('sim2real-xsvc-arjwt-e65cfd269c4c', 'sim2real-xsvc-arnocfg-f012daf96c29' in this run) are per-run unique_name values and are not part of the requirement; the requirement is the terminal status CREATE_COMPLETE and the absence of any CREATE_FAILED row for the registry resource. Both checks fail identically at the FIRST stack create, before any update, so none of their later assertions (replacement on authorizer change, the config-less-JWT UPDATE_ROLLBACK_COMPLETE reason, the delete-then-ResourceNotFoundException path) were ever exercised.

## Steps to Reproduce
1. Boot the emulator and point a botocore client at it (cloudformation + agent-registry-control).
2. CreateStack with StackName=<unique>, TemplateBody = {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Index":{"Type":"AWS::AgentRegistry::Registry","Properties":{"Name":"<unique registry name>","AuthorizerType":"AWS_IAM"}}},"Outputs":{"IndexArn":{"Value":{"Ref":"Index"}},"IndexId":{"Value":{"Fn::GetAtt":["Index","RegistryId"]}}}}, Tags=[{"Key":"sim2real","Value":"<stack name>"}].
3. Poll DescribeStacks(StackName=<StackId>) every 2s until StackStatus is terminal.
4. Observe StackStatus == 'ROLLBACK_COMPLETE' (expected 'CREATE_COMPLETE').
5. DescribeStackEvents(StackName=<StackId>) and read the non-*_IN_PROGRESS rows: the registry's logical id is CREATE_FAILED then DELETE_COMPLETE. Read the ResourceStatusReason on that CREATE_FAILED row to see why the create handler refused a template AWS accepts.
6. For contrast, call agent-registry-control CreateRegistry(name="<unique registry name>") directly: it succeeds, confirming the defect is on the CloudFormation provisioning path.
