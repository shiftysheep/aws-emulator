Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__datazone.deploy-datazone-glue-data-source-round-trip-then-stack-delete cloudformation__datazone.deploy-datazone-glue-data-source-run-imports-only-filtered-tables cloudformation__datazone.deploy-datazone-glue-data-source-without-manage-access-role-rejected cloudformation__datazone.deploy-datazone-subscription-target-round-trip-update-then-stack-delete cloudformation__datazone.deploy-datazone-subscription-target-unknown-environment-rejected
Issue-Key: cloudformation__datazone|CreateEnvironment|NotImplemented
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.datazone#DataZone
Issue-Commit: de2ca7cac0a5f29aff72e5da8ce85076e9f1079b

# cloudformation__datazone: DataZone CreateEnvironment answers NotImplemented, so every AWS::DataZone::DataSource / SubscriptionTarget stack deploy is blocked

> _Note: this issue was identified against the code base at commit `de2ca7cac0a5f29aff72e5da8ce85076e9f1079b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Cause 1 of 1: DataZone CreateEnvironment is a scaffolded stub, so the whole CloudFormation DataZone data-source / subscription-target deploy surface is unreachable.

AWS: DataZone CreateEnvironment (Smithy: com.amazonaws.datazone#CreateEnvironment, bound to the DataZone service; input requires domainIdentifier, projectIdentifier and an environment profile/blueprint identifier) creates an environment and answers 201 with the environment's id, status and provisioned resources. Its modeled errors are ValidationException, AccessDeniedException, ConflictException, ResourceNotFoundException, ServiceQuotaExceededException, ThrottlingException, InternalServerException and UnauthorizedException; NotImplemented is not one of them, and AWS never answers it for a GA operation. Every one of the five checks below creates a DataZone environment first (directly or as the parent of the stack's AWS::DataZone::DataSource / AWS::DataZone::SubscriptionTarget), so none of them can reach the CloudFormation behaviour they grade.

Emulator: the call is refused with `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateEnvironment operation: operation CreateEnvironment is scaffolded but not implemented in this emulator`. The handler is the unimplemented scaffold stub for CreateEnvironment in the datazone crate (services/service-com-amazonaws-datazone-datazone/src/ops/create_environment.rs).

Why: a client cannot stand up any DataZone environment, so nothing that hangs off an environment works: a Glue data source cannot be created, run or refused for a missing manage-access role, and a subscription target cannot be created, updated, deleted or refused for an unknown environment. Both the happy-path and the negative (refusal) behaviour of those resources are unobservable, and a CloudFormation stack that declares them cannot reach any terminal status for the right reason.

Fix: implement the CreateEnvironment handler (and the environment state it writes) in the datazone service crate so that the operation answers the modeled output instead of the scaffold refusal.

Related open issue: `20261223T073644Z-datazone-createenvironment-stub.md` ("Implement datazone CreateEnvironment: unimplemented scaffold stub") names the same operation under the bare `datazone` token. It is NOT recorded as owning these replay keys — the suite marked none of the five checks below as ALREADY FILED or OWNED — so this issue carries them; closing the stub issue without re-replaying the five check ids listed here leaves this cause unverified for the CloudFormation surface.

Traces: the five failing behavioral checks listed in trace_ids, all under the suite heading `### cloudformation__datazone`, all failing on the same NotImplemented refusal of CreateEnvironment.

## Evidence
Expected (AWS): CreateEnvironment answers 201 with the created environment (id/status), after which the stack's AWS::DataZone::DataSource and AWS::DataZone::SubscriptionTarget resources provision and the stack reaches CREATE_COMPLETE (or the modelled refusal for the negative arms: a missing manage-access role / an unknown environment identifier is refused with the DataZone-modelled error class and message, and the stack rolls back).

Actual (emulator), identical for all five checks:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateEnvironment operation: operation CreateEnvironment is scaffolded but not implemented in this emulator

Stack frame from the replay: File "context.py", line 123, in wrapper -> File "client.py", line 1100, in _make_api_call -> raise error_class(parsed_response, operation_name).

The error code `NotImplemented` and the message text "operation CreateEnvironment is scaffolded but not implemented in this emulator" are emulator-authored; neither appears in the DataZone model's error set.

## Steps to Reproduce
1. Boot the emulator and point a botocore datazone + cloudformation client at it.
2. Create a DataZone domain and project (these succeed).
3. Call datazone CreateEnvironment with the domain/project identifiers and an environment profile identifier — observe the 'NotImplemented' ClientError instead of a created environment.
4. Equivalently, replay any of the five checks in trace_ids (suite heading `### cloudformation__datazone`); each aborts at the same CreateEnvironment call before it can deploy its AWS::DataZone::DataSource / AWS::DataZone::SubscriptionTarget stack.
