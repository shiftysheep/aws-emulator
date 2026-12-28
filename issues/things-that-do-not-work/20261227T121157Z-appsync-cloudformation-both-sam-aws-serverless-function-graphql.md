Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cloudformation.sam-graphqlapi-round-trip-and-removed-on-delete appsync__cloudformation.sam-graphqlapi-missing-auth-rejected
Issue-Key: appsync__cloudformation.sam-graphqlapi-round-trip-and-removed-on-delete|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: appsync__cloudformation.sam-graphqlapi-missing-auth-rejected|run#16|AssertionError|assert good_status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# appsync__cloudformation: both SAM AWS::Serverless::Function GraphQL stacks roll back — the function resource ends CREATE_FAILED so the AppSync API is torn down again

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
1 net-new root cause in this service.

Cause 1 of 1: a SAM-transformed stack whose change set reaches CREATE_COMPLETE still rolls back at execution because its AWS::Serverless::Function (expanded to AWS::Lambda::Function) ends CREATE_FAILED.
AWS: once ExecuteChangeSet is called on a CREATE_COMPLETE change set for a valid SAM template, the stack settles CREATE_COMPLETE and every resource — Api, ApiSchema, ApiNoneDataSource and the function — reaches CREATE_COMPLETE. A negative check that removes the auth configuration expects only the GraphQLApi to be refused, with the control twin creating cleanly.
Emulator: the change set is CREATE_COMPLETE but execution gives resource rows [Api CREATE_COMPLETE, ApiNoneDataSource CREATE_COMPLETE, ApipingFn CREATE_FAILED, ApiSchema CREATE_COMPLETE] followed by the matching DELETE_COMPLETE rows and the stack ends ROLLBACK_COMPLETE. Both the positive round trip and the control arm of the negative check fail this way, so the AppSync behaviour under test is never reached.
Why: a client deploying any SAM GraphQL application against the emulator gets a stack that validates and then rolls back, leaving no API, schema or data source, and a negative test can no longer attribute the failure to the property it is probing.
Fix: the AWS::Serverless::Function → AWS::Lambda::Function expansion and the Lambda function resource handler invoked during ExecuteChangeSet.
Traces: appsync__cloudformation.sam-graphqlapi-round-trip-and-removed-on-delete, appsync__cloudformation.sam-graphqlapi-missing-auth-rejected

## Evidence
sam-graphqlapi-round-trip-and-removed-on-delete:
  expected: stack CREATE_COMPLETE with Api/ApiSchema/ApiNoneDataSource/ApipingFn all CREATE_COMPLETE
  actual:   AssertionError: stack sim2real-sam-gql-0da5c690eee2 ended 'ROLLBACK_COMPLETE' (change set 'CREATE_COMPLETE': None): [('Api','CREATE_COMPLETE'),('ApiNoneDataSource','CREATE_COMPLETE'),('ApipingFn','CREATE_FAILED'),('ApiSchema','CREATE_COMPLETE'),...]

sam-graphqlapi-missing-auth-rejected:
  expected: the control stack (valid auth) CREATE_COMPLETE
  actual:   AssertionError: the control stack ended 'ROLLBACK_COMPLETE' (change set 'CREATE_COMPLETE': None): [... ('ApipingFn','CREATE_FAILED') ...]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateChangeSet with Transform: AWS::Serverless-2016-10-31 and CAPABILITY_AUTO_EXPAND for a template holding an AWS::Serverless::GraphQLApi (NONE data source + a resolver) plus an AWS::Serverless::Function.
3. DescribeChangeSet: CREATE_COMPLETE. ExecuteChangeSet.
4. Wait for the stack: it ends ROLLBACK_COMPLETE; DescribeStackEvents shows the expanded function resource CREATE_FAILED.
