Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__bedrock.appsync-bedrock-request-without-operation-rejected appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message
Issue-Key: appsync__bedrock.appsync-bedrock-request-without-operation-rejected|run#25|AssertionError|assert status == 200 and not answer.get("errors"), f"the control query failed: {answer!r}"
Issue-Key: appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message|_model_body#28|AssertionError|raise AssertionError(f"the resolver returned no model body: {status} {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 2745572779866e0963309a8e877b7d114e282767

# appsync__bedrock: REOPENS — an AMAZON_BEDROCK_RUNTIME resolver now runs but every InvokeModel is denied, because the inference-profile modelId is authorized as a bogus foundation-model ARN (2 causes)

> _Note: this issue was identified against the code base at commit `2745572779866e0963309a8e877b7d114e282767`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeModel

## Description
REOPENS 20261216T195316Z-appsync-bedrock-appsync-resolvers-bound-to-an-amazon-bedrock-runtime.md: its fix left the call refused. That issue was filed for exactly these two checks (its Issue-Trace-Ids are both of them). The resolver is now dispatched to the Bedrock Runtime emulator instead of answering "This endpoint does not call the AMAZON_BEDROCK_RUNTIME data source <name>.", but the field still never resolves: the call is now refused with an AccessDeniedException, so neither the positive control nor the missing-`operation` refusal that issue describes can be reached. This is not a new defect, it is the same path still unusable.

Cause 1 of 2 — bedrock:InvokeModel for an inference-profile modelId is authorized against a foundation-model ARN synthesised from the profile id.
AWS: Smithy (bedrock-runtime) InvokeModel.modelId is @required, length 1..2048, and its pattern explicitly admits BOTH a bare model/profile id (`([a-zA-Z0-9-:.]+)`) and an `arn:aws:bedrock:<region>:<account>:(inference-profile|application-inference-profile)/<id>` ARN; InvokeModel models AccessDeniedException (403). When modelId names a system-defined (cross-region) inference profile such as `us.amazon.nova-micro-v1:0`, AWS authorizes bedrock:InvokeModel against the inference profile's own ARN (ListInferenceProfiles' `inferenceProfileArn`) AND against the foundation-model ARNs the profile routes to (its `models[].modelArn`). An identity-based policy that allows bedrock:InvokeModel on exactly that set — the profile ARN plus every routed modelArn — is sufficient, and AWS serves the invocation. AWS never evaluates a `:foundation-model/<inference-profile-id>` resource, because the geography-prefixed profile id (`us.` + `amazon.nova-micro-v1:0`) is not the name of any foundation model in the catalog.
Emulator: with the AppSync data-source role carrying precisely that policy (Allow bedrock:InvokeModel on [profile.inferenceProfileArn, *profile.models[].modelArn]), the resolver's InvokeModel is refused with AccessDeniedException naming resource `arn:aws:bedrock:<region>::foundation-model/us.amazon.nova-micro-v1:0` — i.e. the emulator builds the authorization resource by concatenating `foundation-model/` with the modelId verbatim, keeping the `us.` geography prefix and never resolving the profile to the inference-profile ARN or to its routed model ARNs. No policy that AWS accepts can satisfy that resource, so every inference-profile invocation is denied. The message's fixed text is AWS's implicit-deny sentence "User: <principal-arn> is not authorized to perform: <action> on resource: <resource-arn> because no identity-based policy allows the <action> action"; its variable parts are the assumed-role principal ARN, the action and the resource ARN — and it is the RESOURCE ARN the emulator fills wrongly (the synthesised foundation-model ARN instead of the profile ARN / routed model ARN actually being authorized).
Why: a client that wires a GraphQL field to Bedrock through an AMAZON_BEDROCK_RUNTIME data source and grants the data-source role exactly the permissions AWS documents gets a null field and a 403-class error on every call. There is no policy it can write to make the call succeed, because the resource the emulator demands is not a resource AWS's own ListInferenceProfiles output ever names. Both the success path and every downstream behaviour (guardrail intervention, the missing-`operation` field refusal) stay unreachable.
Fix: the bedrock-runtime InvokeModel authorization step — the resolution of modelId to the IAM resource ARN(s) it is authorized against. It must treat a system-defined/application inference-profile id as an inference-profile ARN and expand it to the foundation-model ARNs the profile routes to, rather than string-concatenating `foundation-model/` onto the supplied id. Note the open issue 20261107T202503Z-bedrock-runtime-data-plane-applies-no-authorization-gate.md covers the opposite direction (no gate at all) and does not cover this over-denial.
Traces: appsync__bedrock.appsync-bedrock-request-without-operation-rejected, appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message

Cause 2 of 2 — a Bedrock Runtime data-source error is surfaced at the field with errorType `BedrockRuntime:<Code>` instead of `Bedrock:<Code>`.
AWS: recorded behavior only. For an AMAZON_BEDROCK_RUNTIME data source, a Bedrock refusal is surfaced in the GraphQL 200 `errors` envelope with errorType `Bedrock:<ErrorCode>` — the replayed check's own retry vocabulary treats `Bedrock:AccessDeniedException` (alongside AppSync's own `Unauthorized`) as the recorded transient denial while the data-source role propagates. The fixed text is the service prefix `Bedrock:`; the variable part is the Bedrock error code.
Emulator: the same denial is surfaced as errorType `BedrockRuntime:AccessDeniedException`.
Why: resolver `response(ctx)` code and clients branch on `ctx.error.type` / `errors[].errorType`; a prefix of `BedrockRuntime:` instead of `Bedrock:` makes every such branch (retry-on-propagation, classify-denial) miss, which is exactly what happens in the replay — the harness stops retrying immediately because the errorType it is handed is not one AWS emits.
Fix: the AppSync field-error serializer for AMAZON_BEDROCK_RUNTIME data-source errors (the errorType prefix it composes from the data-source type).
Traces: appsync__bedrock.appsync-bedrock-request-without-operation-rejected, appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message

## Evidence
Check appsync__bedrock.appsync-bedrock-request-without-operation-rejected (mismatch) — the positive control query, whose resolver request object carries operation 'InvokeModel' and modelId = the Region's system-defined geographic inference profile for amazon.nova-micro-v1:0:
  expected: HTTP 200, data.withOperation = the model's answer, no `errors`.
  actual:   HTTP 200, {'data': {'withOperation': None}, 'errors': [{'path': ['withOperation'], 'message': 'User: arn:aws:sts::<account>:assumed-role/<data-source-role>/APPSYNC_ASSUME_ROLE is not authorized to perform: bedrock:InvokeModel on resource: arn:aws:bedrock:<region>::foundation-model/us.amazon.nova-micro-v1:0 because no identity-based policy allows the bedrock:InvokeModel action', 'errorType': 'BedrockRuntime:AccessDeniedException', ...}]}
  AssertionError: the control query failed: {...}

Check appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message (mismatch) — same shape:
  AssertionError: the resolver returned no model body: 200 {'data': {'ask': None}, 'errors': [{'path': ['ask'], 'message': 'User: arn:aws:sts::<account>:assumed-role/<data-source-role>/APPSYNC_ASSUME_ROLE is not authorized to perform: bedrock:InvokeModel on resource: arn:aws:bedrock:<region>::foundation-model/us.amazon.nova-micro-v1:0 because no identity-based policy allows the bedrock:InvokeModel action', 'errorType': 'BedrockRuntime:AccessDeniedException', ...}]}

The role policy put by both checks before the query is:
  {"Effect":"Allow","Action":"bedrock:InvokeModel","Resource":[<profile.inferenceProfileArn>, *<profile.models[].modelArn>]}
(and, in the guardrail check, Allow bedrock:ApplyGuardrail on the guardrail ARN). The denied resource `…::foundation-model/us.amazon.nova-micro-v1:0` is in neither list and is not a resource ListInferenceProfiles reports: the profile's own ARN is an `inference-profile/` ARN and its routed models are `foundation-model/` ARNs WITHOUT the `us.` geography prefix.

Cause 2: errorType served is 'BedrockRuntime:AccessDeniedException'; the recorded AppSync vocabulary for a Bedrock data-source denial is 'Bedrock:AccessDeniedException' (the check's propagation-retry allowlist is {'Unauthorized', 'Bedrock:AccessDeniedException'}), which is why the replay never retried past the first attempt.

## Steps to Reproduce
1. bedrock ListInferenceProfiles(typeEquals='SYSTEM_DEFINED'); pick the single profile whose inferenceProfileId ends with '.amazon.nova-micro-v1:0' and does not start with 'global.' (the Region's geographic profile, e.g. 'us.amazon.nova-micro-v1:0'). Record its inferenceProfileArn and models[].modelArn.
2. iam CreateRole with a trust policy allowing sts:AssumeRole to Service principal appsync.amazonaws.com.
3. iam PutRolePolicy on that role: Allow bedrock:InvokeModel on [inferenceProfileArn, *models[].modelArn] (and Allow bedrock:ApplyGuardrail on the guardrail ARN for the guardrail variant).
4. appsync CreateGraphqlApi (API_KEY), CreateApiKey, StartSchemaCreation with `type Query { ask(prompt: String!): String } schema { query: Query }`.
5. appsync CreateDataSource type=AMAZON_BEDROCK_RUNTIME with serviceRoleArn = that role.
6. appsync CreateResolver (APPSYNC_JS 1.0.0) whose request() returns { operation: 'InvokeModel', modelId: '<inferenceProfileId>', body: { messages: [{role:'user',content:[{text: ctx.args.prompt}]}], inferenceConfig: { maxTokens: 8 } } } and whose response() does `if (ctx.error) { util.error(ctx.error.message, ctx.error.type); } return JSON.stringify(ctx.result);`.
7. POST the GraphQL query with the x-api-key header.
   AWS: HTTP 200 with the model's body in data.ask and no errors.
   Emulator: HTTP 200 with data.ask = null and errors[0].errorType 'BedrockRuntime:AccessDeniedException', message denying bedrock:InvokeModel on 'arn:aws:bedrock:<region>::foundation-model/<inferenceProfileId>' (cause 1: wrong authorization resource; cause 2: wrong errorType prefix — AWS uses 'Bedrock:AccessDeniedException').
8. Widen the role policy to Resource '*' to confirm the denial is the resource resolution and not the grant.
