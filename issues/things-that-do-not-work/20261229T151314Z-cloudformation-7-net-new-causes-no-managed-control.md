Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.change-set-removing-a-non-empty-bucket-warns-and-stays-available cloudformation.describe-events-change-set-reports-in-use-table-removal-finding cloudformation.update-stack-in-use-table-warn-finding-names-a-registered-managed-control cloudformation.create-stack-rejects-a-name-held-as-an-alias cloudformation.set-alias-rejects-an-alias-active-on-another-stack cloudformation.stack-alias-naming-another-live-stack-rejected cloudformation.set-alias-on-a-stack-that-already-has-one-rejected cloudformation.deregister-type-without-deregister-permission-denied cloudformation.disable-validation-needs-only-create-change-set-permission cloudformation.set-type-configuration-grant-scoped-to-another-type-arn-denied cloudformation.deploy-type-activation-of-a-public-extension-reads-back-then-deprecates-on-delete cloudformation.list-types-summarizes-an-activated-lambda-hook cloudformation.type-activation-unknown-publisher-id-rejected-then-succeeds-with-the-real-one cloudformation.resource-hook-completes-before-its-resource-creation-starts cloudformation.set-type-configuration-disabled-lambda-hook-skips-named-stacks-until-reenabled
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.change-set-removing-a-non-empty-bucket-warns-and-stays-available|run#23|AssertionError|assert found == want, f"validation findings for the non-empty bucket: expected {want!r}, got {found!r}"
Issue-Key: cloudformation.describe-events-change-set-reports-in-use-table-removal-finding|run#25|AssertionError|assert len(mine) == 1, (
Issue-Key: cloudformation.update-stack-in-use-table-warn-finding-names-a-registered-managed-control|run#29|AssertionError|assert len(hits) == 1, (
Issue-Key: cloudformation.create-stack-rejects-a-name-held-as-an-alias|run#14|AssertionError|assert got == want, f"CreateStack under an alias answered {got!r}, expected {want!r}"
Issue-Key: cloudformation.set-alias-rejects-an-alias-active-on-another-stack|run#14|AssertionError|assert got == want, f"SetAlias of a held alias answered {got!r}, expected {want!r}"
Issue-Key: cloudformation.stack-alias-naming-another-live-stack-rejected|run#11|AssertionError|assert got == ("ValidationError", f"Stack {taken} already exists. An alias cannot have the "
Issue-Key: cloudformation.set-alias-on-a-stack-that-already-has-one-rejected|run#17|AssertionError|assert (code, message) == ("LimitExceededException", want), (
Issue-Key: cloudformation.deregister-type-without-deregister-permission-denied|run#28|AssertionError|assert refused == ("AccessDenied", (
Issue-Key: cloudformation.disable-validation-needs-only-create-change-set-permission|run#23|AssertionError|assert refused == ("AccessDenied", (
Issue-Key: cloudformation.set-type-configuration-grant-scoped-to-another-type-arn-denied|run#35|AssertionError|assert refused == ("AccessDenied", f"User: {other_caller} is not authorized to perform: "
Issue-Key: cloudformation.deploy-type-activation-of-a-public-extension-reads-back-then-deprecates-on-delete|run#7|AssertionError|assert _live(cfn, alias) == [out["ActivationRef"]] == [out["ActivationArn"]], (
Issue-Key: cloudformation|DescribeType|TypeNotFoundException
Issue-Key: cloudformation.type-activation-unknown-publisher-id-rejected-then-succeeds-with-the-real-one|run#5|AssertionError|assert status == "ROLLBACK_COMPLETE", f"unknown-publisher stack ended {status!r}"
Issue-Key: cloudformation.resource-hook-completes-before-its-resource-creation-starts|run#17|AssertionError|assert len(done) == 1, f"hook rows for the queue: {[(e.get('HookStatus'), e['Timestamp']) for e in hooked]!r}"
Issue-Key: cloudformation.set-type-configuration-disabled-lambda-hook-skips-named-stacks-until-reenabled|run#24|AssertionError|assert on_rows == want_row, f"the enabled hook's rows on a named stack were {on_rows!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation: 7 net-new causes — no managed-control validation findings, wrong stack-alias refusals, wildcard-ARN denials, type activation and hook rows

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Seven distinct net-new root causes in the CloudFormation emulator, grounded in 15 failing behavioral checks under the `cloudformation` heading. A fixer must close all seven before submitting.

Cause 1 of 7: CloudFormation emits no managed-control validation findings.
AWS: a change set / stack operation that trips a registered managed control records a validation finding naming (LogicalResourceId, ResourceType, control id, status, failure mode, property path). Removing a non-empty S3 bucket records ('Store','AWS::S3::Bucket','BUCKET_EMPTINESS_VALIDATION','FAILED','WARN','/Resources/Store'); removing an in-use DynamoDB table records a 'DYNAMODB_TABLE_IN_USE_REMOVED | AWS::Controls::DynamoDBTableInUseRemoved' finding. Recorded behavior only — the Smithy model carries the validation record shapes but not the control catalogue.
Emulator: the findings list is empty in every case ('validations seen: []', 'got 0', 'got []'); the change set still settles AVAILABLE and the update still runs.
Why: a client relying on pre-deployment warnings sees a clean change set and executes a destructive removal AWS would have flagged.
Fix: the change-set / stack-operation validation stage that runs managed controls and records their findings.
Traces: cloudformation.change-set-removing-a-non-empty-bucket-warns-and-stays-available; cloudformation.describe-events-change-set-reports-in-use-table-removal-finding; cloudformation.update-stack-in-use-table-warn-finding-names-a-registered-managed-control

Cause 2 of 7: stack-alias refusals carry the wrong error message, and a second alias is refused with the wrong class.
AWS: Smithy SetAlias errors [AlreadyExistsException (400), LimitExceededException (400)]; SetAlias.AliasName @length 1..128. Claiming an alias already held by another stack is refused AlreadyExistsException whose fixed text reads "AliasName <aliasName> already exists. AliasName must be unique across all stacks within the same account." with <aliasName> taken from the request. CreateStack whose StackName is a name held as an alias is refused AlreadyExistsException "Alias <aliasName> already exists".
Emulator: SetAlias answers AlreadyExistsException "Alias [<aliasName>] already exists" — bracketed and without the uniqueness sentence; CreateStack under a held alias answers AlreadyExistsException "Stack [<stackName>] already exists" (it reports a stack collision, not an alias collision); a second SetAlias on a stack that already has one answers LimitExceededException "Limit for aliases exceeded: no more than 1 alias can be set on a stack", which is not AWS's wording for that refusal.
Why: a client that matches on the error message cannot tell an alias collision from a stack-name collision, and a retry loop keyed on AWS's text never matches.
Fix: the SetAlias handler's alias-uniqueness and per-stack-limit validation plus the CreateStack name/alias pre-flight, and the error serializer that renders their messages.
Traces: cloudformation.create-stack-rejects-a-name-held-as-an-alias; cloudformation.set-alias-rejects-an-alias-active-on-another-stack; cloudformation.stack-alias-naming-another-live-stack-rejected; cloudformation.set-alias-on-a-stack-that-already-has-one-rejected

Cause 3 of 7: an AccessDenied for a CloudFormation registry or change-set action names a wildcard ARN instead of the resource acted on.
AWS: the denial names the resource actually acted on, e.g. "User: <assumed-role arn> is not authorized to perform: cloudformation:DeregisterType on resource: arn:aws:cloudformation:<region>:<account>:type/resource/<TypeName> because no identity-based policy allows the cloudformation:DeregisterType action" — the fixed text is AWS's standard not-authorized sentence; the principal ARN, the action and the resource ARN are values taken from the request and state.
Emulator: every such denial names resource "arn:aws:cloudformation:<region>:<account>:*" — a service-level wildcard — for DeregisterType, DeleteChangeSet and SetTypeConfiguration alike.
Why: a caller debugging a policy cannot tell which resource was denied, and a client that parses the resource out of the message gets a wildcard.
Fix: the authorization layer that composes the denial message (it must substitute the target resource ARN, not the service wildcard).
Related open issue: 20261217T010516Z-cloudformation-settypeconfiguration-denial-names-a-wildcard-cloudformation-arn-instead.md reports the same symptom for one SetTypeConfiguration check; it does not carry these three replay keys.
Traces: cloudformation.deregister-type-without-deregister-permission-denied; cloudformation.disable-validation-needs-only-create-change-set-permission; cloudformation.set-type-configuration-grant-scoped-to-another-type-arn-denied

Cause 4 of 7: ActivateType of a public extension leaves nothing in the type registry.
AWS: Smithy ActivateType output Arn is a PrivateTypeArn (pattern ^arn:aws...:cloudformation:<region>:<account>:type/.+$); after activation ListTypes(Visibility=PRIVATE) and DescribeType report the activated type under its TypeNameAlias, and DeactivateType/stack delete deprecates it.
Emulator: after the stack activates the extension, the live private types named '<Namespace>::<Name>::<Alias>' list is empty, and the stack publishes an ActivationArn of the form arn:aws:cloudformation:<region>:<account>:type-activation/<LogicalId>-<suffix> — not a type ARN at all.
Why: nothing downstream can describe, configure or deprecate the activated extension, and Fn::GetAtt of the activation ARN yields a value no API accepts.
Fix: the ActivateType handler and the type-registry state it writes.
Traces: cloudformation.deploy-type-activation-of-a-public-extension-reads-back-then-deprecates-on-delete

Cause 5 of 7: the type registry does not know AWS::Hooks::LambdaHook.
AWS: DescribeType for the AWS-managed Lambda hook type resolves, and ListTypes summarizes it once activated.
Emulator: DescribeType answers 404 TypeNotFoundException "The type 'AWS::Hooks::LambdaHook' cannot be found." — fixed text "The type '<TypeName>' cannot be found." with the requested type name — so the activated-Lambda-hook flow cannot start.
Why: no client can activate or configure a Lambda hook.
Fix: the built-in/AWS-managed entries seeded into the type registry.
Traces: cloudformation.list-types-summarizes-an-activated-lambda-hook

Cause 6 of 7: ActivateType accepts an unregistered PublisherId.
AWS: Smithy ActivateType.PublisherId @pattern ^[0-9a-zA-Z]{12,40}$ and the operation models CFNRegistryException (400) and TypeNotFoundException (404); a PublisherId that is not a registered publisher is refused, so a stack naming it ends ROLLBACK_COMPLETE before the real publisher id is used.
Emulator: the stack built on the unknown publisher id reaches CREATE_COMPLETE.
Why: a template typo in PublisherId silently deploys instead of failing, and the stack appears to carry an extension that was never activated.
Fix: the ActivateType handler's publisher lookup/validation.
Traces: cloudformation.type-activation-unknown-publisher-id-rejected-then-succeeds-with-the-real-one

Cause 7 of 7: hook invocations are never recorded.
AWS: an activated and configured hook whose TargetStacks match records one hook-invocation row per targeted resource, naming the hook type name, the invocation point, the failure mode and the status, and those rows order against the resource's own events.
Emulator: the hook-row list is empty both for a resource hook that must complete before its resource's creation starts and for a Lambda hook enabled on a named stack (reported as 'hook rows for the queue: []' and "the enabled hook's rows on a named stack were []").
Why: a client cannot observe that a hook ran, so a guard/compliance gate looks inert and nothing proves the hook gated the resource.
Fix: the hook-invocation recorder in the provisioning pipeline and the surface that serves hook rows.
Traces: cloudformation.resource-hook-completes-before-its-resource-creation-starts; cloudformation.set-type-configuration-disabled-lambda-hook-skips-named-stacks-until-reenabled

## Evidence
Cause 1 — expected [('Store','AWS::S3::Bucket','BUCKET_EMPTINESS_VALIDATION','FAILED','WARN','/Resources/Store')], got []; expected one 'DYNAMODB_TABLE_IN_USE_REMOVED | AWS::Controls::DynamoDBTableInUseRemoved' finding, got 0 (validations seen: []) and got [].
Cause 2 — CreateStack under an alias answered ('AlreadyExistsException', 'Stack [<name>] already exists'), expected ('AlreadyExistsException', 'Alias <name> already exists'); SetAlias of a held alias answered ('AlreadyExistsException', 'Alias [<alias>] already exists'), expected ('AlreadyExistsException', 'AliasName <alias> already exists. AliasName must be unique across all stacks within the same account.'); SetAlias naming another live stack answered ('AlreadyExistsException', 'Alias [<alias>] already exists'); a second SetAlias answered 'LimitExceededException' 'Limit for aliases exceeded: no more than 1 alias can be set on a stack'.
Cause 3 — 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: cloudformation:DeregisterType on resource: arn:aws:cloudformation:<region>:<account>:* because no identity-based policy allows the cloudformation:DeregisterType action' (same wildcard for DeleteChangeSet and SetTypeConfiguration).
Cause 4 — live private types named '<Namespace>::<Name>::<Alias>': []; outputs carried ActivationArn 'arn:aws:cloudformation:<region>:<account>:type-activation/<LogicalId>-<suffix>'.
Cause 5 — botocore TypeNotFoundException: An error occurred (TypeNotFoundException) when calling the DescribeType operation: The type 'AWS::Hooks::LambdaHook' cannot be found.
Cause 6 — unknown-publisher stack ended 'CREATE_COMPLETE'.
Cause 7 — 'hook rows for the queue: []'; "the enabled hook's rows on a named stack were []".

## Steps to Reproduce
Replay the behavioral suite and re-run the 15 check ids listed in trace_ids against the emulator. Each check drives the flow from the public API only: create a change set that removes a non-empty bucket / in-use table and read its validation findings; SetAlias twice on one stack, SetAlias an alias held by another stack, and CreateStack with a name held as an alias; call DeregisterType / DeleteChangeSet / SetTypeConfiguration under a session whose policy does not allow them and read the AccessDenied message; deploy a stack that activates a public extension and then list PRIVATE types; DescribeType('AWS::Hooks::LambdaHook'); ActivateType with an unregistered PublisherId; and deploy a stack whose resources are gated by an activated hook and read the hook rows.
