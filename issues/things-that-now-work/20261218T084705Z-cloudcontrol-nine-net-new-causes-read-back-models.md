Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.agent-space-name-only-create-read-delete-lifecycle cloudcontrol.delete-resource-json-identifier-naming-two-identifiers-rejected cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete cloudcontrol.update-resource-json-identifier-naming-two-identifiers-rejected cloudcontrol.secondary-identifier-as-plain-string-is-not-resolved-rejected cloudcontrol.secondary-identifier-json-reads-and-deletes-a-key-pair cloudcontrol.list-resources-names-rest-api-by-service-minted-id cloudcontrol.list-resources-of-acmpca-certificate-refused-as-unsupported cloudcontrol.list-resources-projects-stream-to-name-while-get-reads-full-state cloudcontrol.patch-document-one-past-length-limit-rejected cloudcontrol.patch-replace-nonexistent-path-rejected cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.agent-space-name-only-create-read-delete-lifecycle|run#20|AssertionError|assert set(props) == READ_BACK, f"Properties keys {sorted(props)!r}, expected {sorted(READ_BACK)!r}"
Issue-Key: cloudcontrol.delete-resource-json-identifier-naming-two-identifiers-rejected|run#16|AssertionError|assert (code, message) == (
Issue-Key: cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete|run#13|AssertionError|assert both == (
Issue-Key: cloudcontrol.update-resource-json-identifier-naming-two-identifiers-rejected|run#15|AssertionError|assert (code, message) == (
Issue-Key: cloudcontrol.secondary-identifier-as-plain-string-is-not-resolved-rejected|run#19|AssertionError|assert (code, message) == (
Issue-Key: cloudcontrol.secondary-identifier-json-reads-and-deletes-a-key-pair|run#30|AssertionError|assert (code, message) == (
Issue-Key: cloudcontrol.list-resources-names-rest-api-by-service-minted-id|run#21|AssertionError|assert (code, stem) == (
Issue-Key: cloudcontrol.list-resources-of-acmpca-certificate-refused-as-unsupported|run#25|AssertionError|assert re.fullmatch(re.escape(head) + token + r"\)", message), (
Issue-Key: cloudcontrol.list-resources-projects-stream-to-name-while-get-reads-full-state|run#15|AssertionError|assert full.get("StreamModeDetails") == {"StreamMode": "PROVISIONED"}, (
Issue-Key: cloudcontrol.patch-document-one-past-length-limit-rejected|_refused#11|AssertionError|raise AssertionError(f"the call was accepted, answering {reply!r}")
Issue-Key: cloudcontrol.patch-replace-nonexistent-path-rejected|_refusal#7|AssertionError|assert status == "FAILED", (
Issue-Key: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported|run#11|AssertionError|assert deployment_ident.split("|")[:2] == [app_id, env_id], (
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudcontrol: nine net-new causes — read-back models drop service defaults and unset properties, JSON-identifier and handler not-found messages are mis-worded, and PatchDocument length/absent-path refusals are never made

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
NINE net-new root causes in the cloudcontrol emulator. A fixer must close all nine before submitting. Smithy citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 9: GetResource omits the properties a DesiredState left unset instead of reading them back as the type's empty defaults.
AWS: recorded behavior only — a resource created from a Name alone reads back with every property of its schema that the handler materialises. For AWS::SecurityAgent::AgentSpace the read model carries AgentSpaceId, Name, CreatedAt, UpdatedAt AND the collection properties the request left out — IntegratedResources, TargetDomainIds and Tags — each as an empty list.
Emulator: the read model carries only ['AgentSpaceId','CreatedAt','Name','UpdatedAt']; the three collection properties are absent.
Why: a caller cannot distinguish "this resource has no integrated resources/target domains/tags" from "this emulator does not model the field". Code that reads props['Tags'] or iterates the collections raises KeyError against the emulator and works against AWS, and drift comparisons between a desired state and the read-back model report a spurious difference on every unset collection.
Fix: the AWS::SecurityAgent::AgentSpace read handler and the resource-model projection it feeds, which must emit each schema collection property with its empty default rather than dropping it.
Traces: cloudcontrol.agent-space-name-only-create-read-delete-lifecycle.

Cause 2 of 9: the JSON-identifier ValidationException lists the type's identifier pointer groups in the wrong order.
AWS: when Identifier is JSON naming more than one identifier, Cloud Control refuses with ValidationException and Message "When specifying the identifier as JSON, you must specify exactly one identifier from <groups>, and no additional properties can be specified". The fixed text is "When specifying the identifier as JSON, you must specify exactly one identifier from " + ", and no additional properties can be specified"; the variable part <groups> is built from the type's registry schema as the additionalIdentifiers groups FIRST, then the primaryIdentifier group, each group rendered as [pointer, pointer...] inside one outer []. For AWS::EC2::KeyPair that is [[/properties/KeyPairId], [/properties/KeyName]]; for AWS::AppConfig::Application it is [[/properties/Name], [/properties/ApplicationId]].
Emulator: the groups are emitted primaryIdentifier-first — '[[/properties/KeyName], [/properties/KeyPairId]]' and '[[/properties/ApplicationId], [/properties/Name]]'. The code (ValidationException) and the surrounding fixed text are right; only the group order is inverted.
Why: the message is the only place a caller is told which identifier forms the type accepts. Clients and docs tooling that parse the group list, and humans reading it, are told the primary identifier is the first acceptable form when AWS lists the secondary identifiers first; a test or snapshot written against AWS's wording fails on an otherwise correct refusal.
Fix: the JSON-identifier validator in the Cloud Control request path that renders the pointer-group list — it must concatenate schema.additionalIdentifiers before [schema.primaryIdentifier].
Traces: cloudcontrol.delete-resource-json-identifier-naming-two-identifiers-rejected, cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete, cloudcontrol.update-resource-json-identifier-naming-two-identifiers-rejected.

Cause 3 of 9: the AWS::EC2::KeyPair read handler's not-found message is the generic resource-not-found template instead of the handler's own bare diagnosis.
AWS: GetResource for a key pair that does not exist (or for an Identifier that is not the primary identifier, e.g. a bare KeyPairId) is refused with ResourceNotFoundException (Smithy: com.amazonaws.cloudcontrol#ResourceNotFoundException, errorKind client, @httpError 404 but the recorded wire status for this service is 400) and Message "AWS::EC2::KeyPair Handler returned status FAILED: NotFound (HandlerErrorCode: NotFound, RequestToken: <token>)". The fixed text is "<TypeName> Handler returned status FAILED: NotFound (HandlerErrorCode: NotFound, RequestToken: " + ")"; the only variable parts are the TypeName from the request and the per-request handler token.
Emulator: the message is the generic template "AWS::EC2::KeyPair Handler returned status FAILED: Resource of type 'AWS::EC2::KeyPair' with identifier '<identifier>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)".
Why: the EC2 key-pair handler reports absence without echoing an identifier; the emulator's wording additionally reflects back the caller-supplied identifier. A caller that matches the handler's diagnosis (or snapshots it) sees a message AWS never produces, and the echoed identifier makes a non-primary identifier look like a resolved-but-missing resource.
Fix: the AWS::EC2::KeyPair read handler's error rendering, not the shared not-found template.
Traces: cloudcontrol.secondary-identifier-as-plain-string-is-not-resolved-rejected, cloudcontrol.secondary-identifier-json-reads-and-deletes-a-key-pair.

Cause 4 of 9: the AWS::ApiGateway::RestApi read handler does not relay API Gateway's own 404, it substitutes the generic template.
AWS: GetResource for a REST API identifier API Gateway does not know is ResourceNotFoundException whose Message relays the downstream service error: "AWS::ApiGateway::RestApi Handler returned status FAILED: Invalid API identifier specified <account-id>:<identifier> (Service: ApiGateway, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: <n>) (HandlerErrorCode: NotFound, RequestToken: <uuid>)". Fixed text: "Handler returned status FAILED: Invalid API identifier specified ", "(Service: ApiGateway, Status Code: 404, Request ID: ", "(SDK Attempt Count: ", "(HandlerErrorCode: NotFound, RequestToken: ". Variable parts: TypeName, the account id and the identifier from the request, and the per-request ids/attempt count.
Emulator: a 242-character generic message of the "Resource of type '<TypeName>' with identifier '<id>' was not found." form, with no relayed Service/Status Code/Request ID/SDK Attempt Count segments.
Why: Cloud Control's contract is that handler failures carry the owning service's error verbatim. A caller that parses the relayed segment to learn WHICH service refused and with what status cannot, and the same operator-facing diagnosis differs between emulator and AWS. (A sibling of this defect was already fixed for AWS::SNS::Topic in 20261109T222806Z-cloudcontrol-the-aws-sns-topic-handler-not-found.md; this is the API Gateway handler.)
Fix: the AWS::ApiGateway::RestApi read handler's downstream-error relay.
Traces: cloudcontrol.list-resources-names-rest-api-by-service-minted-id.

Cause 5 of 9: for a type with a compound identifier, the not-found message echoes the whole compound string instead of the primary identifier.
AWS: AWS::ACMPCA::Certificate is addressed with the compound Identifier "<certificate-arn>|<certificate-authority-arn>", but the read handler's not-found Message names only the resource's own primary identifier: "AWS::ACMPCA::Certificate Handler returned status FAILED: Resource of type 'AWS::ACMPCA::Certificate' with identifier '<certificate-arn>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)". The fixed text is the shared not-found template; the variable parts are the TypeName, the PRIMARY identifier resolved from the request, and the handler token.
Emulator: it echoes the request string unsplit — identifier '<certificate-arn>|<certificate-authority-arn>' — so the pipe-joined compound value appears inside the quoted identifier.
Why: the message is how a caller learns which resource was looked for. Echoing the joined form tells the caller an identifier AWS would never report, and anything that extracts the ARN from the message to retry or log gets a non-ARN string.
Fix: the compound-identifier decomposition feeding the not-found renderer in the Cloud Control read path (the handler must report the primary identifier it resolved, not the raw request value).
Traces: cloudcontrol.list-resources-of-acmpca-certificate-refused-as-unsupported.

Cause 6 of 9: GetResource omits properties the owning service defaults, so a service-computed default is invisible.
AWS: recorded behavior only — a Kinesis stream created with ShardCount and no StreamModeDetails reads back through GetResource with the service default StreamModeDetails {"StreamMode": "PROVISIONED"} alongside Name, ShardCount, RetentionPeriodHours, Arn and Tags.
Emulator: StreamModeDetails is absent from the read model (reads back as None) although the rest of the configured state is present.
Why: the read model is supposed to be the authoritative full state; a caller that branches on PROVISIONED vs ON_DEMAND, or that round-trips the read model back into a create/update, loses the stream's mode entirely.
Fix: the AWS::Kinesis::Stream read handler, which must project the owning service's defaulted attributes into the resource model.
Traces: cloudcontrol.list-resources-projects-stream-to-name-while-get-reads-full-state.

Cause 7 of 9: UpdateResource does not enforce the modelled PatchDocument length limit.
AWS: Smithy: UpdateResource.PatchDocument @length min 1 max 262144. A 262145-character document is refused at the front door with ValidationException and Message "1 validation error detected: Value at 'patchDocument' failed to satisfy constraint: Member must have length less than or equal to 262144" — fixed text apart from the member name and the limit, both taken from the model — and nothing is applied; a document of exactly 262144 characters is accepted and applied.
Emulator: the 262145-character PatchDocument is ACCEPTED with HTTP 200 and an IN_PROGRESS UPDATE ProgressEvent, and the patch is applied.
Why: a client relying on the modelled cap to reject oversized patches locally/at the service gets a silent success instead of a validation error, so an over-limit request that real AWS always refuses appears to work and the emulator's behaviour diverges exactly at the boundary an SDK retry/validation layer tests. Note the related fixed issue 20261216T194152Z-cloudcontrolapi-requests-at-the-modelled-length-limits-and.md moved the AT-cap case from refused to accepted; the ONE-OVER case is now not refused at all.
Fix: the UpdateResource input validation (front-door constraint checks for the PatchDocument member).
Traces: cloudcontrol.patch-document-one-past-length-limit-rejected.

Cause 8 of 9: a JSON-Patch "replace" against a path absent from the current resource state is applied instead of refused.
AWS: "replace" requires the path to exist. Updating an AWS::Logs::LogGroup created without RetentionInDays with [{"op":"replace","path":"/RetentionInDays","value":7}] is refused with ValidationException and Message "[REPLACE Operation] noSuchPath in source, path provided : /<path>" (recorded: "[REPLACE Operation] noSuchPath in source, path provided : //RetentionInDays"); the fixed text is "[REPLACE Operation] noSuchPath in source, path provided : " and the variable part is the path from the patch document. Nothing is applied — the property must still be absent afterwards. The same "add" creates the path, and the identical "replace" then succeeds, so the rule is about path absence, not about replace being unsupported.
Emulator: the replace on the absent path reaches OperationStatus SUCCESS and the ResourceModel comes back with RetentionInDays 7 — i.e. replace upserts.
Why: a caller using "replace" as its "this must already be set" guard gets a silent create; a patch generated for one resource state is applied to a different one without the refusal that would have stopped it, so state converges differently from AWS. It also makes the neighbouring write-only-property refusal indistinguishable.
Fix: the JSON-Patch applier in the UpdateResource path, which must resolve the path against the current model and refuse a replace on a missing member.
Traces: cloudcontrol.patch-replace-nonexistent-path-rejected.

Cause 9 of 9: AWS::AppConfig::Deployment is given a single-part Identifier instead of its composite primary identifier.
AWS: the type's primaryIdentifier is the composite of ApplicationId, EnvironmentId and DeploymentNumber, so ProgressEvent.Identifier / ResourceDescription.Identifier is "<ApplicationId>|<EnvironmentId>|<DeploymentNumber>" — its first two parts are exactly the application and environment the deployment was created against (Smithy: ProgressEvent.Identifier documents "the primary identifier for the resource").
Emulator: the create's Identifier has ONE part and does not begin with the ApplicationId and EnvironmentId of the request.
Why: every later call (GetResource/DeleteResource, and the unsupported-UPDATE refusal the same check exercises) is addressed by that identifier; a caller that splits it to recover the application, environment or deployment number — as AWS's own docs and the CloudFormation schema require — gets nothing, and an identifier minted this way cannot be resolved back to the AppConfig deployment. Open issue 20261218T004805Z-appconfig-cloudcontrol-2-net-new-causes-aws-appconfig.md records the same composition defect under the appconfig__cloudcontrol heading; this check is listed under cloudcontrol and that issue does not carry its replay key.
Fix: the AWS::AppConfig::Deployment create handler and the identifier projection it feeds.
Traces: cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). Identifiers, account ids, generated names, request tokens and timestamps below are per-run fill-ins of the message templates, not requirements.

Cause 1 — cloudcontrol.agent-space-name-only-create-read-delete-lifecycle: AssertionError "Properties keys ['AgentSpaceId', 'CreatedAt', 'Name', 'UpdatedAt'], expected ['AgentSpaceId', 'CreatedAt', 'IntegratedResources', 'Name', 'Tags', 'TargetDomainIds', 'UpdatedAt']"; the check then requires IntegratedResources/TargetDomainIds/Tags to read back as [].

Cause 2 — cloudcontrol.delete-resource-json-identifier-naming-two-identifiers-rejected: got ('ValidationException', 'When specifying the identifier as JSON, you must specify exactly one identifier from [[/properties/KeyName], [/properties/KeyPairId]], and no additional properties can be specified'); expected the groups as additionalIdentifiers-then-primary, i.e. [[/properties/KeyPairId], [/properties/KeyName]] (the check builds them from cloudformation.describe_type(Type='RESOURCE', TypeName='AWS::EC2::KeyPair')['Schema']). cloudcontrol.secondary-identifier-json-names-the-resource-for-read-update-and-delete and cloudcontrol.update-resource-json-identifier-naming-two-identifiers-rejected: got '[[/properties/ApplicationId], [/properties/Name]]', expected '[[/properties/Name], [/properties/ApplicationId]]'.

Cause 3 — cloudcontrol.secondary-identifier-as-plain-string-is-not-resolved-rejected: got ('ResourceNotFoundException', "AWS::EC2::KeyPair Handler returned status FAILED: Resource of type 'AWS::EC2::KeyPair' with identifier 'key-0000000000000008f' was not found. (HandlerErrorCode: NotFound, RequestToken: <uuid>)"); expected "AWS::EC2::KeyPair Handler returned status FAILED: NotFound (HandlerErrorCode: NotFound, RequestToken: <uuid>)". cloudcontrol.secondary-identifier-json-reads-and-deletes-a-key-pair: identical divergence after the delete, with the key name in the echoed identifier.

Cause 4 — cloudcontrol.list-resources-names-rest-api-by-service-minted-id: "GetResource by the Name gave 'ResourceNotFoundException' with a message of 242 chars"; the check requires the message stem "AWS::ApiGateway::RestApi Handler returned status FAILED: Invalid API identifier specified <account>:<name> (Service: ApiGateway, Status Code: 404," followed by " Request ID: <uuid>) (SDK Attempt Count: <n>) (HandlerErrorCode: NotFound, RequestToken: <uuid>)".

Cause 5 — cloudcontrol.list-resources-of-acmpca-certificate-refused-as-unsupported: got message "...with identifier 'arn:aws:acm-pca:<region>:<account>:certificate-authority/<uuid>/certificate/<hex>|arn:aws:acm-pca:<region>:<account>:certificate-authority/<uuid>' was not found."; expected "...with identifier 'arn:aws:acm-pca:<region>:<account>:certificate-authority/<uuid>/certificate/<hex>' was not found." The UnsupportedActionException legs of the same check (LIST and UPDATE) now pass.

Cause 6 — cloudcontrol.list-resources-projects-stream-to-name-while-get-reads-full-state: "the default stream mode reads back as None" (expected {'StreamMode': 'PROVISIONED'}); the listing projection and the rest of the full read now pass.

Cause 7 — cloudcontrol.patch-document-one-past-length-limit-rejected: a 262145-character PatchDocument was "accepted, answering {'ProgressEvent': {'TypeName': 'AWS::Logs::LogGroup', 'Identifier': '<name>', 'Operation': 'UPDATE', 'OperationStatus': 'IN_PROGRESS', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}"; expected ('ValidationException', "1 validation error detected: Value at 'patchDocument' failed to satisfy constraint: Member must have length less than or equal to 262144").

Cause 8 — cloudcontrol.patch-replace-nonexistent-path-rejected: "operation was expected to be refused but reached SUCCESS: {'TypeName': 'AWS::Logs::LogGroup', 'Identifier': '<name>', 'Operation': 'UPDATE', 'OperationStatus': 'SUCCESS', 'ResourceModel': '{... \"RetentionInDays\":7 ...}'}"; expected ('ValidationException', '[REPLACE Operation] noSuchPath in source, path provided : //RetentionInDays') with RetentionInDays still absent.

Cause 9 — cloudcontrol.update-resource-of-appconfig-deployment-refused-as-unsupported: "the deployment identifier has 1 parts and does not start with its application and environment" (the check asserts Identifier.split('|')[:2] == [ApplicationId, EnvironmentId]).

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), cfn/ec2/kinesis clients likewise.

Cause 1: cc.create_resource(TypeName="AWS::SecurityAgent::AgentSpace", DesiredState='{"Name":"<name>"}'), poll to SUCCESS, then cc.get_resource(TypeName=..., Identifier=<as-...>) → Properties must also carry IntegratedResources [], TargetDomainIds [] and Tags []; observed only AgentSpaceId/Name/CreatedAt/UpdatedAt.
Cause 2: create an AWS::EC2::KeyPair, then cc.delete_resource(TypeName="AWS::EC2::KeyPair", Identifier=json.dumps({"KeyName": name, "KeyPairId": pair_id})) → ValidationException whose group list is [[/properties/KeyPairId], [/properties/KeyName]]; observed the primary-first order. Same with cc.get_resource / cc.update_resource on AWS::AppConfig::Application and {"Name":..., "ApplicationId":...}.
Cause 3: cc.get_resource(TypeName="AWS::EC2::KeyPair", Identifier="<a bare KeyPairId>") → Message must be "AWS::EC2::KeyPair Handler returned status FAILED: NotFound (HandlerErrorCode: NotFound, RequestToken: <token>)"; observed the generic "Resource of type ... with identifier ... was not found." form.
Cause 4: create an AWS::ApiGateway::RestApi through Cloud Control, then cc.get_resource(TypeName="AWS::ApiGateway::RestApi", Identifier="<the Name, not the minted id>") → Message must relay "Invalid API identifier specified <account>:<name> (Service: ApiGateway, Status Code: 404, Request ID: ...) (SDK Attempt Count: ...)"; observed the generic template.
Cause 5: cc.get_resource(TypeName="AWS::ACMPCA::Certificate", Identifier="<cert-arn>|<ca-arn>") → the quoted identifier in the message must be <cert-arn> alone; observed the whole pipe-joined value.
Cause 6: cc.create_resource(TypeName="AWS::Kinesis::Stream", DesiredState='{"Name":"<n>","ShardCount":1,"RetentionPeriodHours":24}'), poll to SUCCESS, then cc.get_resource(... Identifier="<n>") → Properties must carry StreamModeDetails {"StreamMode":"PROVISIONED"}; observed it absent.
Cause 7: create an AWS::Logs::LogGroup, then cc.update_resource(TypeName="AWS::Logs::LogGroup", Identifier=<name>, PatchDocument=json.dumps([{"op":"replace","path":"/RetentionInDays","value":3}]).ljust(262145)) → must be ValidationException on 'patchDocument' length; observed HTTP 200 IN_PROGRESS. The same document padded to exactly 262144 must be accepted.
Cause 8: create an AWS::Logs::LogGroup with NO RetentionInDays, then cc.update_resource(..., PatchDocument='[{"op":"replace","path":"/RetentionInDays","value":7}]') → must be ValidationException '[REPLACE Operation] noSuchPath in source, path provided : //RetentionInDays' with the property still absent; observed SUCCESS with RetentionInDays 7. Then 'add' of the same path must succeed and a subsequent 'replace' must succeed.
Cause 9: create AWS::AppConfig::Application, ::Environment, ::ConfigurationProfile, ::HostedConfigurationVersion, ::DeploymentStrategy, then cc.create_resource(TypeName="AWS::AppConfig::Deployment", DesiredState={ApplicationId, EnvironmentId, ConfigurationProfileId, ConfigurationVersion, DeploymentStrategyId, ...}) → the Identifier must be "<ApplicationId>|<EnvironmentId>|<DeploymentNumber>"; observed a single-part identifier.
