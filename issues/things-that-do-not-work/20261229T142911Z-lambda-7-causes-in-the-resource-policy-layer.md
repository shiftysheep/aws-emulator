Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.add-permission-grown-policy-over-20480-characters-put-back-verbatim-rejected lambda.get-resource-policy-reads-add-permission-statements-and-they-keep-granting lambda.remove-permission-drops-one-statement-of-a-put-resource-policy-document lambda.create-layer-existing-name-conflict-rejected lambda.delete-layer-removes-adopted-and-later-versions lambda.layer-name-with-only-versions-get-and-delete-layer-not-found-rejected lambda.layer-resource-description-kept-cleared-and-layer-deleted-round-trip lambda.tag-resource-on-a-runtime-replaces-an-existing-key-and-keeps-the-rest
Issue-Key: lambda|AddPermission|PolicyLengthExceededException
Issue-Key: lambda|GetFunction|AccessDeniedException
Issue-Key: lambda|RemovePermission|ResourceNotFoundException
Issue-Key: lambda.create-layer-existing-name-conflict-rejected|run#14|AssertionError|assert got == want, f"a second CreateLayer for {name} gave {got!r}, expected {want!r}"
Issue-Key: lambda.delete-layer-removes-adopted-and-later-versions|run#24|AssertionError|assert got == gone_layer, f"GetLayer on the deleted layer gave {got!r}, expected {gone_layer!r}"
Issue-Key: lambda.layer-name-with-only-versions-get-and-delete-layer-not-found-rejected|run#12|AssertionError|assert got == missing, f"GetLayer on a name with only versions gave {got!r}, expected {missing!r}"
Issue-Key: lambda.layer-resource-description-kept-cleared-and-layer-deleted-round-trip|run#25|KeyError|assert cleared["Description"] == "", f"an empty-string update left {cleared['Description']!r}"
Issue-Key: lambda|ListTags|ValidationException
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda: 7 causes in the resource-policy, layer-resource and tagging surfaces — grants added by AddPermission do not authorize, PutResourcePolicy statements are invisible to RemovePermission, three layer refusal/response shapes diverge, and ListTags refuses a runtime ARN TagResource accepted

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddPermission

## Description
Seven net-new root causes under ### lambda. Each is numbered with its own failing check ids.

Cause 1 of 7: AddPermission's policy-size accounting refuses a grant AWS accepts.
AWS: Smithy: AddPermission declares PolicyLengthExceededException (client, HTTP 400); AWS's message is 'The final policy size (<bytes>) is bigger than the limit (20480).' — fixed text with the computed size and the 20480 limit as variable/constant parts. AWS computes that size from the policy document it will store, so statements added up to the limit are accepted and only the statement that crosses 20480 is refused.
Emulator: growing the policy with successive AddPermission calls is refused with PolicyLengthExceededException at a final size of 20962 while the check is still below AWS's admission point, so the emulator's serialised policy is larger than AWS's for the same statements (different whitespace/serialisation accounting).
Why: a client that packs a function policy up to the documented limit is refused early and cannot reproduce AWS's capacity; the refusal arrives for a grant AWS would store.
Fix: the policy-size computation in the Lambda AddPermission handler/state — measure the stored policy document the way AWS does before comparing against 20480.
Traces: lambda.add-permission-grown-policy-over-20480-characters-put-back-verbatim-rejected.

Cause 2 of 7: statements written by AddPermission do not actually grant the action they name.
AWS: a resource-policy statement added by AddPermission that allows an IAM principal to call lambda:GetFunction on the function makes that principal's GetFunction succeed, and GetResourcePolicy reads the same statements back.
Emulator: the granted principal's GetFunction is refused 403 AccessDeniedException with 'User: <assumed-role-arn> is not authorized to perform: lambda:GetFunction on resource: <function-arn> because no identity-based policy allows the lambda:GetFunction action' — the function's resource policy is never consulted in the authorization decision (the message even asserts only identity-based policy was evaluated).
Why: cross-principal access granted through a function policy never works; a client that follows AWS's documented resource-policy model is locked out of its own function.
Fix: the Lambda authorizer — evaluate the function's resource policy (statements from AddPermission and PutResourcePolicy) alongside identity policy, and word the denial accordingly.
Traces: lambda.get-resource-policy-reads-add-permission-statements-and-they-keep-granting.

Cause 3 of 7: RemovePermission cannot see statements written by PutResourcePolicy.
AWS: PutResourcePolicy and AddPermission write into ONE resource policy document; RemovePermission with a StatementId present in that document removes exactly that statement and leaves the rest. Its ResourceNotFoundException is reserved for a statement id that is genuinely absent.
Emulator: RemovePermission for a statement id that a preceding PutResourcePolicy document contains is refused ResourceNotFoundException: 'Statement <sid> is not found in resource policy.' — the two writers keep separate state.
Why: a client that installs a policy document and then prunes a single statement cannot do so; the policy can only be rewritten wholesale.
Fix: unify the resource-policy state behind PutResourcePolicy/GetResourcePolicy/AddPermission/RemovePermission in the Lambda policy handler.
Traces: lambda.remove-permission-drops-one-statement-of-a-put-resource-policy-document.

Cause 4 of 7: CreateLayer's conflict message words the subject and predicate in the wrong order.
AWS: Smithy: CreateLayer declares ResourceConflictException (client, HTTP 409). AWS's message is 'Layer <layer-arn> already exists' — fixed text 'Layer ' … ' already exists' with the layer ARN (from the request and state) as the only variable part.
Emulator: the 409 ResourceConflictException message is 'Layer already exists: <layer-arn>'.
Why: status and code are right but the sentence differs from AWS's, so message-matching clients and fixtures diverge.
Fix: the CreateLayer conflict message in the Lambda layer handler.
Traces: lambda.create-layer-existing-name-conflict-rejected.

Cause 5 of 7: GetLayer/DeleteLayer not-found uses the generic resource sentence instead of naming the layer.
AWS: Smithy: GetLayer and DeleteLayer declare ResourceNotFoundException (client, HTTP 404). AWS's message is 'Layer not found: <layer-arn>' — fixed text 'Layer not found: ' plus the layer ARN built from the requested name. This holds both for a layer that was deleted and for a name that only ever had versions (no layer resource).
Emulator: the 404 body carries 'The resource you requested does not exist.' for both.
Why: a client cannot tell which layer was missing, and a generic sentence is indistinguishable from any other missing Lambda resource.
Fix: the not-found message for the layer resource reads in the Lambda layer handler.
Traces: lambda.delete-layer-removes-adopted-and-later-versions, lambda.layer-name-with-only-versions-get-and-delete-layer-not-found-rejected.

Cause 6 of 7: GetLayer omits Description after it is cleared.
AWS: Smithy: GetLayerResponse declares Description (@length 0..256). After a description is set and then cleared with an empty string, GetLayer still returns the Description member with the empty string value.
Emulator: the GetLayer response has no Description key at all after the clearing update (KeyError: 'Description'), so the member is dropped rather than emitted empty.
Why: a client that reads back a layer's description to confirm an update gets a missing key instead of '' and cannot distinguish 'cleared' from 'never read'.
Fix: the GetLayer/UpdateLayer response serializer in the Lambda layer handler — emit Description (empty string) rather than omitting it.
Traces: lambda.layer-resource-description-kept-cleared-and-layer-deleted-round-trip.

Cause 7 of 7: ListTags refuses a customer-managed runtime ARN that TagResource had just accepted.
AWS: recorded behavior only for the runtime resource class: a runtime ARN of the form arn:aws:lambda:<region>:<account>:runtime/<name> is taggable — TagResource replaces an existing key and ListTags reads the merged map back. Smithy in this repo models both TagResource.Resource and ListTags.Resource as TaggableResource with a pattern that does NOT include a runtime/ segment, so the two operations must at least agree.
Emulator: TagResource on the runtime ARN is accepted, and the following ListTags on the SAME ARN is refused 400 ValidationException '1 validation error detected: Value <arn> at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: <TaggableResource pattern>'.
Why: tags written on a runtime can never be read back; the pair of operations contradict each other, so a client cannot tell whether its tagging succeeded.
Fix: the Resource-label validation shared by TagResource/ListTags/UntagResource in the Lambda tagging handler — accept the runtime resource class (and apply the same pattern on every operation of the pair). Related: 20261222T090000Z-lambda-listtags-two-clause-resource-refusal-is-worded-differently.md fixed the WORDING of a ListTags Resource refusal; this cause is a valid resource being refused outright.
Traces: lambda.tag-resource-on-a-runtime-replaces-an-existing-key-and-keeps-the-rest.

## Evidence
Cause 1: botocore.errorfactory.PolicyLengthExceededException: An error occurred (PolicyLengthExceededException) when calling the AddPermission operation: The final policy size (20962) is bigger than the limit (20480).
Cause 2: botocore.exceptions.ClientError: An error occurred (AccessDeniedException) when calling the GetFunction operation: User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: lambda:GetFunction on resource: arn:aws:lambda:<region>:<account>:function:<fn> because no identity-based policy allows the lambda:GetFunction action.
Cause 3: botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the RemovePermission operation: Statement <sid> is not found in resource policy.
Cause 4: AssertionError: a second CreateLayer for <name> gave (409, 'ResourceConflictException', 'Layer already exists: <layer-arn>'), expected (409, 'ResourceConflictException', 'Layer <layer-arn> already exists').
Cause 5: AssertionError: GetLayer ... gave (404, 'ResourceNotFoundException', 'The resource you requested does not exist.'), expected (404, 'ResourceNotFoundException', 'Layer not found: <layer-arn>') — same divergence on the deleted-layer and versions-only-name reads.
Cause 6: KeyError: 'Description' while asserting cleared['Description'] == '' on the GetLayer response.
Cause 7: botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the ListTags operation: 1 validation error detected: Value 'arn:aws:lambda:<region>:<account>:runtime/<name>' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*):lambda:...:(function:...|layer:...|code-signing-config:...|event-source-mapping:...|(capacity-provider|network-connector):...) — the preceding TagResource on the same ARN succeeded.

## Steps to Reproduce
Cause 1: repeatedly AddPermission statements to a function until the stored policy nears 20480 bytes; observe the early PolicyLengthExceededException at 20962.
Cause 2: AddPermission granting lambda:GetFunction to a second role, assume that role and call GetFunction.
Cause 3: PutResourcePolicy a document with two statements, then RemovePermission one StatementId from it.
Cause 4: CreateLayer twice with the same name.
Cause 5: DeleteLayer then GetLayer; and GetLayer/DeleteLayer a name that only has layer versions.
Cause 6: CreateLayer with a Description, update it to '', then GetLayer.
Cause 7: TagResource on arn:aws:lambda:<region>:<account>:runtime/<name>, then ListTags on the same ARN.
