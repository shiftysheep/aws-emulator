Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cloudformation.deploy-graphql-api-cfn-hyphenated-environment-key-fails-schema-validation-rejected appsync__cloudformation.deploy-graphql-schema-cfn-template-id-returned-by-ref-and-getatt appsync__cloudformation.deploy-graphql-api-cfn-template-arn-names-no-api-tag-read-rejected
Issue-Key: appsync__cloudformation.deploy-graphql-api-cfn-hyphenated-environment-key-fails-schema-validation-rejected|run#19|AssertionError|assert rows == want, f"validation rows {rows!r}, expected {want!r}"
Issue-Key: appsync__cloudformation.deploy-graphql-schema-cfn-template-id-returned-by-ref-and-getatt|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: appsync__cloudformation.deploy-graphql-api-cfn-template-arn-names-no-api-tag-read-rejected|until#18|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync__cloudformation: 3 net-new causes — no early PROPERTY_VALIDATION event for a bad AppSync property, AWS::AppSync::GraphQLSchema with an explicit Id fails to create, and an AppSync stack read never settles

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three independent divergences when AppSync resources are deployed through CloudFormation. Each cause is numbered; a fixer must close all three.

Cause 1 of 3: a template property CloudFormation rejects produces no VALIDATION_ERROR operation event.
AWS: a stack whose AWS::AppSync::GraphQLApi carries an EnvironmentVariables key with a hyphen fails early validation; the stack ends ROLLBACK_COMPLETE, the API resource itself never starts (no DescribeStackEvents rows for it), and DescribeEvents returns one OperationEvent with EventType VALIDATION_ERROR carrying LogicalResourceId = the resource's logical id, ValidationName "PROPERTY_VALIDATION", ValidationStatus "FAILED", ValidationFailureMode "FAIL", ValidationStatusReason "Unsupported property [<key>]" (fixed text with the offending key from the template) and ValidationPath "/Resources/<logical id>/Properties/EnvironmentVariables".
Emulator: the stack does end ROLLBACK_COMPLETE, but DescribeEvents returns no VALIDATION_ERROR OperationEvents at all (the validation row list is empty).
Why: a client cannot learn WHY the deployment was refused — the only machine-readable account of an early property-validation failure is missing.
Fix: CloudFormation's DescribeEvents OperationEvents (the early-validation events its state must record).
Traces: appsync__cloudformation.deploy-graphql-api-cfn-hyphenated-environment-key-fails-schema-validation-rejected

Cause 2 of 3: AWS::AppSync::GraphQLSchema with an explicit Id property fails to create.
AWS: the resource accepts an Id property; the stack reaches CREATE_COMPLETE, Ref and Fn::GetAtt Id on that resource both return the templated Id, while a schema resource without an Id returns "<apiId>GraphQLSchema" from both, and each API serves the schema its resource declared.
Emulator: the resource carrying an Id goes CREATE_FAILED, so the whole stack rolls back (ROLLBACK_COMPLETE) while the sibling schema without an Id succeeds — pinpointing the Id property as the cause.
Why: a template that is valid in AWS cannot be deployed at all, and the outputs built from Ref/GetAtt of the schema never exist.
Fix: the AWS::AppSync::GraphQLSchema resource handler (its Id property and the physical id it returns).
Traces: appsync__cloudformation.deploy-graphql-schema-cfn-template-id-returned-by-ref-and-getatt

Cause 3 of 3: the AppSync-in-CloudFormation ARN/tag read never settles.
AWS: the stack deploys, DescribeStacks reaches a terminal status and the tag-gated read of the API is refused as recorded, all within the check's budget.
Emulator: recorded behavior only — the check is cut off after its 60 s budget, so some call in the create/poll sequence never reaches a terminal state.
Why: a client deploying AppSync resources through CloudFormation hangs instead of reaching a terminal stack status.
Fix: the CloudFormation stack state machine for AppSync resource types (whatever leaves the stack non-terminal).
Traces: appsync__cloudformation.deploy-graphql-api-cfn-template-arn-names-no-api-tag-read-rejected

## Evidence
appsync__cloudformation.deploy-graphql-api-cfn-hyphenated-environment-key-fails-schema-validation-rejected: "validation rows [], expected [('Graph', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Unsupported property [Deploy-Tier]', '/Resources/Graph/Properties/EnvironmentVariables')]" (the logical id 'Graph' and key 'Deploy-Tier' are the template's values; the fixed text is "Unsupported property [<key>]").
appsync__cloudformation.deploy-graphql-schema-cfn-template-id-returned-by-ref-and-getatt: "stack ended 'ROLLBACK_COMPLETE': [('Plain', 'CREATE_COMPLETE'), ('Placed', 'CREATE_COMPLETE'), ('PlacedSchema', 'CREATE_FAILED'), ('PlainSchema', 'CREATE_COMPLETE'), …]" — only the schema resource carrying the Id property failed.
appsync__cloudformation.deploy-graphql-api-cfn-template-arn-names-no-api-tag-read-rejected: 'Check timed out after 60.0s'.

## Steps to Reproduce
1. CreateStack with an AWS::AppSync::GraphQLApi whose Properties.EnvironmentVariables has a hyphenated key (e.g. 'Deploy-Tier'); wait for ROLLBACK_COMPLETE, then call DescribeEvents(StackName=<id>) and look for OperationEvents with EventType VALIDATION_ERROR -> none are returned.
2. CreateStack with two AWS::AppSync::GraphQLApi resources and two AWS::AppSync::GraphQLSchema resources, one of which sets Properties.Id, with Outputs using Ref and Fn::GetAtt Id on both -> the schema with Id goes CREATE_FAILED and the stack rolls back.
3. CreateStack for the ARN/tag-read scenario -> the check never reaches a terminal stack status inside 60 s.
