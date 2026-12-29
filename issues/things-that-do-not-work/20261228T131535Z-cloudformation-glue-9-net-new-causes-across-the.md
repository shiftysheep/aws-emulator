Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue.deploy-glue-classifier-invalid-grok-pattern-rejected cloudformation__glue.deploy-glue-connection-invalid-connection-type-rejected cloudformation__glue.deploy-glue-connection-type-lifecycle cloudformation__glue.deploy-glue-integration-resource-property-round-trip-and-delete cloudformation__glue.deploy-glue-registry-schema-schemaversion-and-metadata-round-trip-and-delete cloudformation__glue.deploy-glue-schema-duplicate-name-rejected-and-rolled-back cloudformation__glue.deploy-glue-user-defined-function-missing-database-rejected cloudformation__glue.deploy-glue-user-defined-function-round-trip-child-drop-and-stack-delete cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete
Issue-Key: cloudformation__glue.deploy-glue-classifier-invalid-grok-pattern-rejected|run#12|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Key: cloudformation__glue.deploy-glue-connection-invalid-connection-type-rejected|run#18|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Key: cloudformation__glue.deploy-glue-connection-type-lifecycle|run#19|AssertionError|assert got == want, f"DescribeConnectionType {got!r}, expected {want!r}"
Issue-Key: cloudformation__glue.deploy-glue-integration-resource-property-round-trip-and-delete|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__glue.deploy-glue-registry-schema-schemaversion-and-metadata-round-trip-and-delete|expect_error#50|AssertionError|raise AssertionError(f"expected {code} but the call succeeded: {result!r}")
Issue-Key: cloudformation__glue.deploy-glue-schema-duplicate-name-rejected-and-rolled-back|run#10|AssertionError|assert got == _REJECTED, f"expected reason {_REJECTED!r}, got {got!r}"
Issue-Key: cloudformation__glue.deploy-glue-user-defined-function-missing-database-rejected|run#22|AssertionError|assert got == _REFUSED, f"handler reason {got!r}, expected {_REFUSED!r}"
Issue-Key: glue|GetUserDefinedFunction|EntityNotFoundException
Issue-Key: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete|run#26|AssertionError|assert wf_tags == {"sim2real": stack, "sim2real-workflow": name}, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue
Issue-Commit: c103ef703e98527afeeb3b785d0b1a13d8e56203

# cloudformation__glue: 9 net-new causes across the Glue resource handlers — classifier/schema validation, registry deletion, stack outputs, CFN system tags and five refusal wordings

> _Note: this issue was identified against the code base at commit `c103ef703e98527afeeb3b785d0b1a13d8e56203`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRegistry

## Description
Nine net-new root causes in the CloudFormation Glue resource handlers and the Glue state they write into. Each is independent and each has its own failing check. Two open issues name the same surface but neither covers these failures: 20261209T082855Z-cloudformation-glue-the-aws-glue-workflow-round-trip.md and 20261227T092052Z-cloudformation-glue-the-glue-workflow-round-trip-stack.md describe the workflow round-trip reaching no verdict at all; the workflow check now deploys and fails on its tag read instead (cause 9).

Cause 1 of 9: an invalid GrokPattern on AWS::Glue::Classifier is accepted instead of failing the create.
AWS: recorded behavior only — Glue CreateClassifier refuses a GrokClassifier whose GrokPattern is not a valid grok expression (400 InvalidInputException), so the resource ends CREATE_FAILED and the stack ends ROLLBACK_COMPLETE.
Emulator: the stack reaches CREATE_COMPLETE; the pattern is never validated.
Why: a template declaring a classifier AWS would never have created is reported as a successful deployment, and the crawler that uses it would silently never classify.
Fix: the AWS::Glue::Classifier handler's property validation and Glue CreateClassifier's grok-pattern validation.
Traces: cloudformation__glue.deploy-glue-classifier-invalid-grok-pattern-rejected

Cause 2 of 9: the refusal reason for an AWS::Glue::Connection whose ConnectionType is not an available connector is a client-side enum-constraint message, not Glue's sentence.
AWS: the resource-handler failure reason is 'The connection type is not available. (Service: Glue, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' with HandlerErrorCode InvalidRequest. Fixed text: 'The connection type is not available.' followed by the '(Service: Glue, Status Code: 400, Request ID: …) (SDK Attempt Count: …)' envelope; the only variable parts are the request id and the attempt count.
Emulator: the reason is '1 validation error detected: Value \'<type>\' at \'connection.connectionType\' failed to satisfy constraint: Member must satisfy enum value set: [GUSTO, SAPCONCUR, …]' with HandlerErrorCode InvalidRequest — the whole connector catalogue is echoed and the service envelope is absent.
Why: automation that matches AWS's one-sentence refusal does not match, and the operator is shown a several-kilobyte enum dump instead of the reason the connector was refused.
Fix: the AWS::Glue::Connection handler's ConnectionType validation — it must let Glue CreateConnection refuse the value and surface that error, wrapped in the service envelope.
Traces: cloudformation__glue.deploy-glue-connection-invalid-connection-type-rejected

Cause 3 of 9: DescribeConnectionType lower-cases the authentication property names the stack declared.
AWS: recorded behavior only — a REST connection type's AuthenticationConfiguration property names are published exactly as declared (e.g. USERNAME and PASSWORD), including their case, together with their required flag and location.
Emulator: DescribeConnectionType reports the same two properties keyed and named 'username' and 'password'.
Why: a client that looks a property up by the name it declared, or round-trips the catalogue, cannot find it — the name is a value from the request and must be echoed verbatim.
Fix: the Glue connection-type state written by the AWS::Glue::ConnectionType handler and DescribeConnectionType's serializer (preserve property-name case).
Traces: cloudformation__glue.deploy-glue-connection-type-lifecycle

Cause 4 of 9: a stack carrying AWS::Glue::Integration / IntegrationResourceProperty publishes an Outputs entry with no OutputValue.
AWS: every entry in DescribeStacks Stacks[].Outputs carries both OutputKey and OutputValue; an output whose value cannot be resolved fails the stack instead of being published half-formed.
Emulator: DescribeStacks returns an Outputs entry that has OutputKey but no OutputValue member at all (the client raises KeyError: 'OutputValue').
Why: any client that reads stack outputs as a key/value map crashes, and the integration's resolved attributes are unavailable.
Fix: the AWS::Glue::Integration / IntegrationResourceProperty handler's attribute resolution and the DescribeStacks Outputs serializer.
Traces: cloudformation__glue.deploy-glue-integration-resource-property-round-trip-and-delete

Cause 5 of 9: a deleted Glue registry stays readable — GetRegistry answers 200 with Status DELETING instead of EntityNotFoundException.
AWS: once the stack that owns an AWS::Glue::Registry is deleted the registry is gone, and GetRegistry on its ARN answers 400 EntityNotFoundException. Smithy (glue): GetRegistry declares EntityNotFoundException (client, 400); DeleteRegistry returns the registry's Status and completes the deletion.
Emulator: GetRegistry(RegistryId={'RegistryArn': …}) keeps answering HTTP 200 with Status 'DELETING' after the stack delete has completed.
Why: a client polling for removal never observes the registry gone, and a re-create under the same name sees a registry that should not exist.
Fix: Glue's registry state (DeleteRegistry must finish the delete rather than park the row in DELETING) and GetRegistry's not-found path.
Traces: cloudformation__glue.deploy-glue-registry-schema-schemaversion-and-metadata-round-trip-and-delete

Cause 6 of 9: a duplicate AWS::Glue::Schema name is refused as a malformed name instead of an existing one.
AWS: the resource-handler failure reason is "Resource of type 'AWS::Glue::Schema' with identifier '<name>' already exists." with HandlerErrorCode AlreadyExists — fixed text with the type and the declared schema name substituted. Smithy (glue): CreateSchema declares AlreadyExistsException and its SchemaName is SchemaRegistryNameString @pattern ^[a-zA-Z0-9-_$#.]+$, which the colliding name satisfies.
Emulator: the reason is 'The parameter value contains one or more characters that are not valid. Parameter Name: schemaName' with HandlerErrorCode InvalidRequest.
Why: a name collision is reported as an invalid name, so a client cannot tell 'taken' from 'malformed' and retry logic that keys on AlreadyExists never fires.
Fix: the AWS::Glue::Schema handler and Glue CreateSchema's duplicate-name path (raise AlreadyExistsException), and its schemaName pattern check, which is rejecting a name the model permits.
Traces: cloudformation__glue.deploy-glue-schema-duplicate-name-rejected-and-rolled-back

Cause 7 of 9: the AWS::Glue::UserDefinedFunction missing-database failure reason drops the service envelope.
AWS: the resource-handler failure reason is 'Database <name> not found. Response body: {"__type":"EntityNotFoundException"} (Service: Glue; Operation: CreateUserDefinedFunction; Status Code: 400; Error Code: EntityNotFoundException; Request ID: <id>)' with HandlerErrorCode NotFound. Fixed text: the sentence, the 'Response body: {"__type":"EntityNotFoundException"}' clause and the semicolon-separated Service/Operation/Status Code/Error Code envelope; the variable parts are the database name from the request and the request id. Smithy (glue): CreateUserDefinedFunction declares EntityNotFoundException (client, 400).
Emulator: the reason is only 'Database <name> not found.' with HandlerErrorCode NotFound.
Why: the reason no longer names the operation, status or error code, which is what a client parses out of a CREATE_FAILED reason to decide whether the failure is retryable.
Fix: the AWS::Glue::UserDefinedFunction handler's failure-reason construction (wrap the Glue error with its response body and service envelope).
Traces: cloudformation__glue.deploy-glue-user-defined-function-missing-database-rejected

Cause 8 of 9: GetUserDefinedFunction's not-found message is request-derived instead of AWS's fixed sentence.
AWS: after the function is dropped, GetUserDefinedFunction answers 400 EntityNotFoundException with the fixed message 'Cannot find function.' — it contains no value from the request. Smithy (glue): GetUserDefinedFunction declares EntityNotFoundException (client, 400).
Emulator: the message is 'Function <function-name> not found.', built from the FunctionName in the request.
Why: a client matching AWS's wording does not match, and the emulator leaks the requested name into a message AWS keeps fixed.
Fix: Glue GetUserDefinedFunction's EntityNotFoundException message.
Traces: cloudformation__glue.deploy-glue-user-defined-function-round-trip-child-drop-and-stack-delete

Cause 9 of 9: a CloudFormation-provisioned AWS::Glue::Workflow carries CloudFormation's aws:cloudformation:* system tags in Glue.
AWS: recorded behavior only — Glue GetTags on a workflow a stack created returns only the tags the template declared on the resource; CloudFormation does not propagate aws:cloudformation:logical-id, aws:cloudformation:stack-name or aws:cloudformation:stack-id onto Glue workflows. Smithy (glue): GetTags output Tags is TagsMap @length 0..50.
Emulator: GetTags on the workflow ARN returns the two declared tags plus aws:cloudformation:logical-id, aws:cloudformation:stack-name and aws:cloudformation:stack-id.
Why: a client that reads a tag set and writes it back, or that counts tags against Glue's 50-tag limit, sees three tags AWS never set.
Fix: the AWS::Glue::Workflow handler's tagging path (do not write CloudFormation system tags into Glue's tag store).
Traces: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete

## Evidence
Cause 1: [mismatch] cloudformation__glue.deploy-glue-classifier-invalid-grok-pattern-rejected — AssertionError: rejected stack ended 'CREATE_COMPLETE' (expected 'ROLLBACK_COMPLETE').

Cause 2: [mismatch] cloudformation__glue.deploy-glue-connection-invalid-connection-type-rejected — AssertionError: handler reason ("1 validation error detected: Value 'NOT_A_REAL_TYPE' at 'connection.connectionType' failed to satisfy constraint: Member must satisfy enum value set: [GUSTO, SAPCONCUR, …]", 'InvalidRequest'); expected ('The connection type is not available. (Service: Glue, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest').

Cause 3: [mismatch] cloudformation__glue.deploy-glue-connection-type-lifecycle — AssertionError: DescribeConnectionType (…, {'username': ('username', True, 'HEADER'), 'password': ('password', True, 'HEADER')}); expected (…, {'USERNAME': ('USERNAME', True, 'HEADER'), 'PASSWORD': ('PASSWORD', True, 'HEADER')}).

Cause 4: [error] cloudformation__glue.deploy-glue-integration-resource-property-round-trip-and-delete — KeyError: 'OutputValue' while building {o['OutputKey']: o['OutputValue'] for o in stack.get('Outputs', [])}.

Cause 5: [mismatch] cloudformation__glue.deploy-glue-registry-schema-schemaversion-and-metadata-round-trip-and-delete — AssertionError: expected EntityNotFoundException but the call succeeded: {'RegistryName': …, 'RegistryArn': …, 'Status': 'DELETING', …, 'HTTPStatusCode': 200}.

Cause 6: [mismatch] cloudformation__glue.deploy-glue-schema-duplicate-name-rejected-and-rolled-back — AssertionError: expected reason ("Resource of type 'AWS::Glue::Schema' with identifier '<name>' already exists.", 'AlreadyExists'), got ('The parameter value contains one or more characters that are not valid. Parameter Name: schemaName', 'InvalidRequest').

Cause 7: [mismatch] cloudformation__glue.deploy-glue-user-defined-function-missing-database-rejected — AssertionError: handler reason ('Database <name> not found.', 'NotFound'), expected ('Database <name> not found. Response body: {"__type":"EntityNotFoundException"} (Service: Glue; Operation: CreateUserDefinedFunction; Status Code: 400; Error Code: EntityNotFoundException; Request ID: <id>)', 'NotFound').

Cause 8: [mismatch] cloudformation__glue.deploy-glue-user-defined-function-round-trip-child-drop-and-stack-delete — AssertionError: expected ('EntityNotFoundException', 'Cannot find function.'), got ('EntityNotFoundException', 'Function <function-name> not found.').

Cause 9: [mismatch] cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete — AssertionError: GetTags on the workflow reads the two declared tags plus 'aws:cloudformation:logical-id', 'aws:cloudformation:stack-name' and 'aws:cloudformation:stack-id'; expected only the declared tags.

## Steps to Reproduce
1. CreateStack with an AWS::Glue::Classifier whose GrokClassifier.GrokPattern is not a valid grok expression; poll DescribeStacks — the stack reaches CREATE_COMPLETE instead of ROLLBACK_COMPLETE.
2. CreateStack with an AWS::Glue::Connection whose ConnectionType is not an available connector; read the CREATE_FAILED event's ResourceStatusReason.
3. Deploy an AWS::Glue::ConnectionType declaring REST authentication properties named USERNAME and PASSWORD, then call DescribeConnectionType and compare the property names.
4. Deploy a stack with AWS::Glue::Integration plus an IntegrationResourceProperty and an Output referencing it, then call DescribeStacks and read Stacks[0]['Outputs'].
5. Deploy an AWS::Glue::Registry (with schema, schema version and metadata), delete the stack, then call GetRegistry(RegistryId={'RegistryArn': <arn>}).
6. Deploy an AWS::Glue::Schema, then deploy a second stack declaring the same schema name in the same registry; read the CREATE_FAILED reason and HandlerErrorCode.
7. CreateStack with an AWS::Glue::UserDefinedFunction whose DatabaseName does not exist; read the CREATE_FAILED reason.
8. Deploy an AWS::Glue::UserDefinedFunction, drop it from the template, then call GetUserDefinedFunction(DatabaseName=…, FunctionName=…).
9. Deploy an AWS::Glue::Workflow with two template tags, then call GetTags(ResourceArn=<workflow arn>).
