Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected|run#10|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: d1761be237fb371a1dd5c6bdab011ef9dd3a1499

# CreateInputSource: over-long EKS labelSelector value refused with member-level schema text instead of the union-level ValidationException message

> _Note: this issue was identified against the code base at commit `d1761be237fb371a1dd5c6bdab011ef9dd3a1499`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInputSource

## Description
Behavioral replay of suite simparity-behavioral-aws-v1 against the emulator leaves ONE net-new root cause on resiliencehubv2 that is not already owned by an open issue or blocked by an unimplemented operation.

Cause 1 of 1: CreateInputSource discloses the EksLabelValue length constraint instead of answering with the union-level ValidationException message for resourceConfiguration.
  AWS: recorded behavior only (the model declares the constraint but not the refusal message). When the selected member of the required `resourceConfiguration` union fails one of its own constraints, AWS does not disclose which member constraint failed: it reports the union as a whole and answers 400 ValidationException with the message `[instance failed to match exactly one schema (matched 0 out of 7)]`. The whole sentence is fixed text apart from the matched/total counts, which AWS derives from its own rendering of the union (the check observes `0 out of 7`); no field name, no limit and no value from the request appear in it. Smithy (services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/smithy-model/com-amazonaws-resiliencehubv2-ngrhservicecore.json): CreateInputSource.resourceConfiguration -> ResourceConfiguration, a union of {resourceTags, cfnStackArn, tfStateFileUrl, eks, designFileS3Url}; EksSource.labelSelector -> EksLabelSelector.matchExpressions, whose requirement values target EksLabelValue @length min 0 max 63 @pattern ^([A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?)?$; ValidationException errorKind client, httpError 400.
  Emulator: answers 400 ValidationException but with its generic JSON-schema validator's per-constraint text for the violated member: `[string "<the value sent>" is too long (length: <actual length>, maximum allowed: 63)]` (observed with a 64-character matchExpressions value). The status is right; the message is the member's own length diagnostic, which AWS never emits for this union.
  Why: a client that matches on the union-level sentence to recognise "the resourceConfiguration you sent is not a valid single member" never sees it, and a client developed against the emulator is trained to parse member-level length diagnostics AWS withholds. The emulator also echoes the rejected label value and the exact modeled maximum, internal schema detail AWS deliberately hides; EksLabelSelector.matchExpressions is marked @sensitive in the model, so echoing the value back in an error message leaks a value the model says must not be exposed.
  Fix: the CreateInputSource handler's input validation / the shared validation-error renderer for the ResourceConfiguration union branch — a constraint violation anywhere inside the chosen union member must produce the union-level verdict, not the member's constraint diagnostics. The 63-character boundary itself is correct: in the same check a 63-character value passes validation and is refused further on by the EKS cluster access check with 403 AccessDeniedException and `The invoker role does not have access to the EKS cluster: <clusterArn from the request>`, which the emulator now answers correctly, and neither request may leave an input source behind.
  Traces: resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected.

Relation to open issues: the open behavioral issue `20261230T004530Z-resiliencehubv2-refusal-fidelity-union-level-validationexception-wording-body.md` reports the same renderer family on OTHER members of this union (an uppercase eks.namespaces entry and an 11-value resourceTags entry) and, from this same check, the then-missing EKS cluster access check. It does not carry the replay key failing here (that check now progresses past the access check and fails on the 64-character label value's wording), so this label-value cause is filed with the behavioral check that evidences it. The open wire-sweep issue `20261229T125725Z-resiliencehubv2-validationexception-messages-emit-raw-json-schema-text.md` reports the same renderer on further members from wire fixtures. A fix to the union renderer plausibly closes all of them together.

## Evidence
Suite simparity-behavioral-aws-v1, resiliencehubv2 37/42 (5 failed; 3 of the 5 are OWNED by 20261230T004530Z-resiliencehubv2-refusal-fidelity-union-level-validationexception-wording-body.md and 1, import-policy-repeated-with-same-client-token-rejected-on-name, is ALREADY FILED against unimplemented ImportPolicy — none of those four are part of this issue).

Cause 1 — [mismatch] resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected.
Request: POST /v2/create-input-source with serviceArn=<a service whose invoker role has no permissions> and resourceConfiguration={'eks': {'clusterArn': <an EKS cluster ARN in this region/account>, 'namespaces': ['storefront'], 'labelSelector': {'matchExpressions': [{'key': 'tier', 'operator': 'IN', 'values': ['a'*64]}]}}}.
  expected (code, message): ('ValidationException', '[instance failed to match exactly one schema (matched 0 out of 7)]')
  actual   (code, message): ('ValidationException', '[string "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" is too long (length: 64, maximum allowed: 63)]')
  HTTP status matched (400); only the message diverged. Failing assertion: check_resiliencehubv2_input_source_eks_label_value_over_63_characters_rejected.py line 125, `assert (code, message) == ("ValidationException", expected)`.
In the expected message, every character is fixed text except the two counts (`0 out of 7`), which come from AWS's own union rendering and not from the request. In the emulator's message, `[string "` / `" is too long (length: ` / `, maximum allowed: 63)]` is the validator's fixed frame, while the quoted value and the length are taken from the request value and the 63 from the EksLabelValue model constraint — none of which AWS emits here.

The sibling boundary case in the same check passed: a 63-character matchExpressions value was refused with 403 AccessDeniedException and 'The invoker role does not have access to the EKS cluster: <clusterArn>', so only the over-limit refusal wording diverges.

Model references used: ResourceConfiguration (union: resourceTags, cfnStackArn, tfStateFileUrl, eks, designFileS3Url); EksSource.clusterArn (required), EksSource.namespaces -> EksNamespaceList @length 1..10 (required), EksSource.labelSelector -> EksLabelSelector.matchExpressions @length max 20 @sensitive; EksLabelValue @length 0..63 @pattern ^([A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?)?$; ValidationException httpError 400; CreateInputSource POST /v2/create-input-source.
Handler location: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/ops/create_input_source.rs (validation/error rendering), state in src/state.rs.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite() for suite simparity-behavioral-aws-v1 and watch the resiliencehubv2 section.
2. Replay check resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected: create an IAM role trusted by resiliencehub.amazonaws.com with no permissions, CreateService with permissionModel={'invokerRoleName': <that role>}, then POST /v2/create-input-source with resourceConfiguration.eks.clusterArn naming a cluster the invoker role cannot reach, namespaces=['storefront'] and labelSelector.matchExpressions=[{'key':'tier','operator':'IN','values':['a'*63]}]. Expect 403 AccessDeniedException with 'The invoker role does not have access to the EKS cluster: <clusterArn>' (the emulator already answers this).
3. Repeat step 2 with the value at 64 characters ('a'*64). Expect 400 ValidationException with the fixed union-level sentence '[instance failed to match exactly one schema (matched 0 out of 7)]'; the emulator instead returns '[string "aaa…" is too long (length: 64, maximum allowed: 63)]', echoing the sensitive value and the modeled maximum.
4. Confirm ListInputSources for that service, paged to the end, is empty: neither request may create an input source.
