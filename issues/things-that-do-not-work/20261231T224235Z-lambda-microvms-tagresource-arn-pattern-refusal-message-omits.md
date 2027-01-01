Issue-Source: trace-sweep-divergence
Issue-Trace: lambdamicrovms-tag-resource-arn-grammar
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdamicrovms-tag-resource-arn-grammar lambdamicrovms-tag-resource-identifier-length-edge
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|TagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: edcf8e6c84c95973629e17fa23e50107e6d39f0b

# lambda-microvms TagResource ARN-pattern refusal message omits the runtime/ alternative

> _Note: this issue was identified against the code base at commit `edcf8e6c84c95973629e17fa23e50107e6d39f0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
One net-new root cause in the lambdamicrovms service, grounded in the wire replay of simparity-wire-aws-v1. It is NOT carried by any open issue: the replay reports owned_by=[] for this cluster, and the nearest open lambda-microvms tagging issue, 20261230T052431Z-lambda-microvms-tag-constraint-refusals-use-the-wrong.md, is about the tag KEY/VALUE constraint refusals (wrong error code InvalidParameterValueException vs ValidationException and the map/list clause shape) on TagResource/UntagResource; this cause is about the ARN-grammar clause for the `resource` PATH LABEL, whose error code and status already match and whose only divergence is the regular-expression text echoed in the message.

Cause 1 of 1: TagResource's refusal of a `resource` path label that does not match the taggable-ARN grammar echoes a regular-expression pattern that is missing the `runtime/...` alternative, so the constraint clause names a narrower grammar than the one AWS enforces.

AWS: Smithy com.amazonaws.lambdamicrovms#TagResource, POST /2017-03-31/tags/{Resource}, success code 204; modeled client errors include ValidationException (@httpError 400) and InvalidParameterValueException (@httpError 400). Input member Resource is @required, @httpLabel, targets TaggableResource with @length min 1 max 10000 and an @pattern ARN grammar. When the supplied label does not satisfy that grammar, AWS refuses with HTTP 400 and a constraint-walk message whose FIXED text is: the error-count prefix "1 validation error detected: Value ", the member clause " at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: ", and then the pattern itself, which AWS renders with these alternatives for the ARN's resource segment: function:, layer:, code-signing-config:csc-, event-source-mapping:, (capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}, and runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]. The only VARIABLE part of the message is the rejected value quoted after "Value ", taken verbatim from the request's path label; any one recording's ARN or identifier (and the error count, which is the number of failing members) is a filler of that template, not part of it.

Emulator: answers the right status (400) and the right error code, but renders the pattern clause as "...:(function:[a-zA-Z0-9-_]+(:($LATEST|[a-zA-Z0-9-_]+))?|layer:([a-zA-Z0-9-_]+)|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64})" — i.e. the trailing "|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]" alternative is absent from the echoed grammar, and the closing parenthesis arrives one alternative early. Everything before that point is byte-identical to the expected message. The rendered pattern is also not the on-disk model's pattern (TaggableResource's @pattern in services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/ uses `(capacity-provider|network-connector|microvm-image):[a-zA-Z0-9-_]+`, with a `+` quantifier and a microvm-image alternative), so the clause is a hand-written constant rather than a rendering of the member's constraint, which is why it has drifted.

Why: the constraint clause is the only machine-readable statement of which ARN forms the operation accepts. A client (or an SDK/CLI user, or a test that asserts on the refusal) that reads this message to discover the accepted resource grammar concludes that Lambda runtime ARNs (runtime/<name>) are not taggable at all, and any assertion or snapshot comparing the refusal text against AWS fails on a message that is otherwise correct. Because the status and error code already match, the defect is invisible to code that only inspects the error code and only bites the clients that parse or compare the sentence.

Fix: the lambdamicrovms service crate's TagResource input validation / constraint-message renderer — the `resource` path-label pattern clause must be emitted from the member's modeled @pattern (including every alternative AWS lists, i.e. with the runtime/ branch) instead of from a hard-coded, stale copy of the grammar, so the clause cannot drift from the constraint it describes. The same renderer feeds the sibling identifier-length fixture in this cluster, so one fix closes both.

Traces: lambdamicrovms-tag-resource-arn-grammar#task#2 (representative), lambdamicrovms-tag-resource-identifier-length-edge#task#1 and lambdamicrovms-tag-resource-identifier-length-edge#task#2 (same divergence key service=lambda-microvms|TagResource|status=400->400|keys=$.message).

## Evidence
Wire replay of simparity-wire-aws-v1 against this checkout: 279 steps, 263 passed, 16 mismatched, score 94.3%, emulator_up=true (health 200, data listener accepting). 12 of the 16 mismatched steps are owned by existing open issues; this cluster is the only one with owned_by=[] and stub_path="".

Divergence cluster (fixture lambdamicrovms-tag-resource-arn-grammar, step task#2, operation TagResource, service lambda-microvms, verdict mismatch, affected_count 3):
  expected_status 400, actual_status 400 — status agrees.
  detail: $.message: value_mismatch.

  Expected (recorded AWS): "1 validation error detected: Value '<resource>' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:(function:[a-zA-Z0-9-_]+(:(\\$LATEST|[a-zA-Z0-9-_]+))?|layer:([a-zA-Z0-9-_]+)|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9])"

  Actual (emulator): the identical sentence up to "...|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64})" — the "|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]" alternative is missing and the group closes early.

  Fixed vs variable: everything from "1 validation error detected: Value " through the end of the pattern is fixed text; only the quoted value after "Value " comes from the request. In this recording that filler was the ARN 'arn:aws:lambda:us-west-2:000000000000:microvm:sim2real-probe-mvmarn-a9a2688b' (resource segment 'microvm:', which the grammar does not admit, hence the refusal) — the account id, region and the generated 'sim2real-probe-mvmarn-<hex>' suffix are per-run values and are not part of the requirement.

Same-cluster members (same divergence key, same renderer): lambdamicrovms-tag-resource-identifier-length-edge#task#1, lambdamicrovms-tag-resource-identifier-length-edge#task#2.

Model evidence: smithy_query on services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json — TagResource.Resource -> TaggableResource, @httpLabel, @required, @length {1,10000}, @pattern "^arn:(aws[a-zA-Z-]*):lambda:...:(function:...|layer:...|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:...|(capacity-provider|network-connector|microvm-image):[a-zA-Z0-9-_]+)$"; errors include ValidationException (400) and InvalidParameterValueException (400); http POST /2017-03-31/tags/{Resource}, code 204. Note the on-disk pattern matches neither the expected nor the actual message text, confirming the clause is a hard-coded constant rather than a rendering of the constraint.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a lambda-microvms client at its data listener.
2. Call TagResource with a `Resource` path label that does not satisfy the taggable-ARN grammar — e.g. a Lambda ARN whose resource segment is 'microvm:<name>' (the grammar admits 'microvm-image:', not 'microvm:') — and any valid Tags map, as fixture lambdamicrovms-tag-resource-arn-grammar step task#2 does.
3. Observe HTTP 400 with the constraint-walk message. Compare its pattern clause against the recorded AWS message: the emulator's clause ends at "|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64})" whereas AWS continues "|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9])". Status and error code agree; only the echoed grammar differs.
4. Repeat with an out-of-range identifier length (fixtures lambdamicrovms-tag-resource-identifier-length-edge, steps task#1 and task#2) to see the same truncated clause from the same renderer.
5. Or re-replay the wire fixtures named under Traces.
