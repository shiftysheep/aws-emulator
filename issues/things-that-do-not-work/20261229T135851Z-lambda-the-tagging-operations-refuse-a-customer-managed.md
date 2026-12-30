Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.tag-resource-on-a-runtime-replaces-an-existing-key-and-keeps-the-rest
Issue-Key: lambda|ListTags|ValidationException
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda: the tagging operations refuse a customer-managed runtime ARN — ListTags/TagResource/UntagResource answer 400 ValidationException because the Resource pattern has no `runtime/` alternative

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTags

## Description
Cause 1 of 1: the Resource member of lambda's tagging operations is gated by a pattern that enumerates taggable resource types and omits customer-managed runtimes, so every tagging call against a runtime ARN is refused before it reaches any state. Failing check: lambda.tag-resource-on-a-runtime-replaces-an-existing-key-and-keeps-the-rest.

AWS: a customer-managed runtime is a taggable Lambda resource. lambda-core CreateRuntime takes a Tags map and mints the runtime's ARN in the form arn:<partition>:lambda:<region>:<account>:runtime/<name> (Smithy, lambdacore: CreateRuntime output Arn target RuntimeArn @pattern ^arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9](/(version|alias)/[^/]{1,128})?$ — note the `runtime/` segment with a SLASH, not a colon). Recorded behavior (https://docs.aws.amazon.com/lambda/latest/dg/cmr-create.html): lambda ListTags(Resource=<that runtime ARN>) answers 200 with the tags CreateRuntime recorded; TagResource(Resource=<runtime ARN>, Tags={...}) answers 204 and adds new keys, replaces the value of a key the runtime already carries and leaves every other key alone; UntagResource(Resource=<runtime ARN>, TagKeys=[...]) removes only the keys it names; none of the three alters the runtime itself (GetRuntime still reads the same Arn and Description).

Emulator: ListTags on the runtime ARN answers HTTP 400 ValidationException with message "1 validation error detected: Value '<resource ARN>' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — fixed text "1 validation error detected: Value '" + the request's Resource value + "' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: " + the pattern; the pattern it reports is the checked-in lambda TaggableResource @pattern, whose resource-type alternation is exactly (function:...|layer:...|code-signing-config:csc-...|event-source-mapping:<uuid>|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}) and contains no `runtime/` alternative. TagResource and UntagResource share that member and that pattern (Smithy, lambda: ListTags/TagResource input Resource target TaggableResource, httpLabel, required, @length 1-10000, @pattern as above), so the whole tagging surface is closed to runtimes; the modeled refusal for a bad Resource on these operations is InvalidParameterValueException (400), not a serialization-level ValidationException. Hypothesis: the checked-in TaggableResource pattern predates customer-managed runtimes and was never extended with the runtime resource type.

Why: a client cannot read, add, replace or remove tags on a customer-managed runtime at all — tag-based cost allocation, attribute-based access control and any tag-driven inventory over runtimes are unusable, and the failure arrives as a client-side request-validation error that looks like the caller passed a malformed ARN rather than as anything about runtimes. A runtime created WITH tags is also unreadable: the tags exist in lambda-core but nothing can list them.

Fix: the lambda tagging surface's Resource validation (the TaggableResource constraint used by ListTags/TagResource/UntagResource) must admit the runtime resource type in the ARN form lambda-core mints, arn:<partition>:lambda:<region>:<account>:runtime/<name> (optionally with the modeled /version/<v> or /alias/<a> suffix), and the three handlers must then resolve that ARN to the lambda-core runtime's tag map so reads and writes land on it.

Traces: see trace_ids — the check fails on its first ListTags, before any TagResource/UntagResource assertion is reached.

## Evidence
Expected (AWS): after core.CreateRuntime(Name=<rt>, Description="tag bookkeeping", Tags={"sim2real": <check>, "team": "build"}) returning Arn=arn:<partition>:lambda:<region>:<account>:runtime/<rt>, lambda ListTags(Resource=<Arn>) -> 200 {"Tags": {"sim2real": <check>, "team": "build"}}; TagResource(Resource=<Arn>, Tags={"team": "platform", "costcenter": "1234"}) -> 204 and ListTags then reads {"sim2real": <check>, "team": "platform", "costcenter": "1234"}; UntagResource(Resource=<Arn>, TagKeys=["costcenter"]) -> 204 and ListTags reads {"sim2real": <check>, "team": "platform"}; GetRuntime(RuntimeName=<rt>) still reads (Arn, Description) == (<Arn>, "tag bookkeeping").

Actual (emulator): botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the ListTags operation: 1 validation error detected: Value 'arn:aws:lambda:<region>:<account>:runtime/<rt>' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:(function:[a-zA-Z0-9-_]+(:(\$LATEST|[a-zA-Z0-9-_]+))?|layer:([a-zA-Z0-9-_]+)|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}) — the ARN value and the account/region in it are per-run; the requirement is that the call is refused at all.

Model citation: lambda Smithy — ListTags (GET /2017-03-31/tags/{Resource}, 200) and TagResource (POST /2017-03-31/tags/{Resource}, 204), input Resource target TaggableResource, required, httpLabel, @length 1-10000, @pattern with resource-type alternation (function|layer|code-signing-config|event-source-mapping|capacity-provider|network-connector) and NO runtime alternative; modeled errors InvalidParameterValueException 400 / ResourceNotFoundException 404 / TooManyRequestsException 429 / ServiceException 500. lambda-core Smithy — CreateRuntime input Tags (TagMap), output Arn @pattern ^arn:...:runtime/<name>(/(version|alias)/...)?$.

## Steps to Reproduce
1. Boot the emulator.
2. Call lambda-core CreateRuntime(Name=<lowercase name>, Description="tag bookkeeping", Tags={"sim2real": "x", "team": "build"}) and take the returned Arn (arn:<partition>:lambda:<region>:<account>:runtime/<name>).
3. Call lambda ListTags(Resource=<that Arn>). Observe HTTP 400 ValidationException "1 validation error detected: Value '<arn>' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." instead of 200 with the two create-time tags.
4. Call lambda TagResource(Resource=<that Arn>, Tags={"team": "platform", "costcenter": "1234"}) and lambda UntagResource(Resource=<that Arn>, TagKeys=["costcenter"]): both share the same Resource constraint and are refused the same way, where AWS answers 204 and leaves the untouched keys in place.
