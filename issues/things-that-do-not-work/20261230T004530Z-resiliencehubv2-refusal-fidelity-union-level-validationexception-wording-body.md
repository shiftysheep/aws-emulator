Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resiliencehubv2.eks-input-source-namespace-and-label-key-grammar resiliencehubv2.input-source-tag-with-eleven-values-rejected resiliencehubv2.create-policy-kms-key-id-at-length-limit-reaches-the-key-lookup resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2.eks-input-source-namespace-and-label-key-grammar|run#28|AssertionError|assert bad_ns == ("ValidationException", _NO_UNION_MEMBER), f"uppercase namespace: {bad_ns!r}"
Issue-Key: resiliencehubv2.input-source-tag-with-eleven-values-rejected|run#13|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: resiliencehubv2.create-policy-kms-key-id-at-length-limit-reaches-the-key-lookup|run#6|AssertionError|assert (code, message) == ("ValidationException", _FORMAT_REFUSAL), (
Issue-Key: resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected|_refusal#6|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: 298d1becf31097dade00e6767aead59d8b05b89d

# resiliencehubv2 refusal fidelity: union-level ValidationException wording, body-format wording on CreatePolicy, and a missing EKS cluster access check on CreateInputSource

> _Note: this issue was identified against the code base at commit `298d1becf31097dade00e6767aead59d8b05b89d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInputSource

## Description
Behavioral replay of suite simparity-behavioral-aws-v1 against the emulator leaves three net-new root causes on resiliencehubv2, all about how the service refuses (or fails to refuse) a request. Three causes, numbered below; the highest severity is HIGH (cause 3, where the emulator creates a resource AWS never creates).

Cause 1 of 3: CreateInputSource leaks member-level schema diagnostics instead of the union-level ValidationException message.
  AWS: recorded behavior only (the model declares the constraints but not the message). When the selected member of the required `resourceConfiguration` union fails any of its own constraints, AWS does not disclose which member constraint failed: it reports the union as a whole and answers 400 ValidationException with message `[instance failed to match exactly one schema (matched 0 out of 7)]`. The whole string is fixed text apart from the matched/total counts, which AWS derives from its own rendering of the union (the checks observe 0 out of 7; the on-disk model declares 5 members). Smithy: CreateInputSource.resourceConfiguration -> ResourceConfiguration (union of resourceTags, cfnStackArn, tfStateFileUrl, eks, designFileS3Url), ValidationException errorKind client httpError 400; the violated constraints here are EksNamespace @length 1..63 @pattern ^[a-z0-9]([-a-z0-9]*[a-z0-9])?$ and ResourceTag.values -> TagValueList @length 0..10.
  Emulator: answers 400 ValidationException but with its generic JSON-schema validator's per-constraint text. For an uppercase namespace ('Storefront') it returns `[ECMA 262 regex "^[a-z0-9]([-a-z0-9]*[a-z0-9])?$" does not match input string "Storefront"]`; for an 11th value on one resource tag it returns `[array is too long: must have at most 10 elements but instance has 11 elements]`. Both quote the member's own constraint, which AWS never emits for this union.
  Why: a client that matches on the union-level sentence to recognise "the resourceConfiguration you sent is not a valid single member" never sees it, and a client developed against the emulator is trained on member paths and regex echoes AWS withholds; the emulator also discloses internal schema details (the exact pattern, the element count) that AWS deliberately hides.
  Fix: the CreateInputSource handler's input validation / the shared validation-error renderer for the ResourceConfiguration union branch — the union must produce a union-level verdict, not the chosen member's constraint diagnostics.
  Traces: resiliencehubv2.eks-input-source-namespace-and-label-key-grammar (uppercase namespace; the check aborts on this first assertion, so the uppercase label-key prefix it goes on to assert — Coral message `1 validation error detected: Value at 'resourceConfiguration.eks.labelSelector.matchLabels' failed to satisfy constraint: Map keys must satisfy constraint: [...]` — was not reached and is not evidenced here), resiliencehubv2.input-source-tag-with-eleven-values-rejected (11 values on one tag).

Cause 2 of 3: CreatePolicy refuses an over-long kmsKeyId with schema text, and measures its own truncated rendering instead of the request value.
  AWS: recorded behavior only. A `kmsKeyId` outside its modeled length yields 400 ValidationException whose message is the fixed body-level sentence `The request body has one or more fields that are not valid. Check the field formats in the API reference.` — entirely fixed text: it names no field, no length, no limit and no value. Smithy: CreatePolicy.kmsKeyId -> KmsKeyId @length min 1 max 2048; ValidationException httpError 400. (A kmsKeyId of exactly the maximum length passes the format check and is refused further on by the key lookup, with a message of the form `KMS RequestId: <id> - Invalid keyId '<the kmsKeyId sent>'` — fixed text `KMS RequestId: ` and ` - Invalid keyId '`, the request id supplied by the key service and the key id taken from the request.)
  Emulator: answers 400 ValidationException with `[string "qqq…" is too long (length: 272, maximum allowed: 2048)]` for a request value one character over the maximum. Two things are wrong: the sentence is the validator's constraint form rather than AWS's body-level sentence, and the reported length is the length of the emulator's own elided display string (value truncated to a prefix plus a `… [<n> bytes]` marker), not of the request value — so it reports a length BELOW the maximum it claims was exceeded, which is self-contradictory.
  Why: a client asserting on AWS's documented body-format sentence never matches; one that reads the reported length to decide how much to trim is handed a number smaller than the limit it just broke and either loops or trims nothing; and the elided echo hides which part of the value was rejected.
  Fix: the CreatePolicy handler's validation / the shared validation-error renderer — emit the body-format sentence for body field-format failures, and where a length is rendered at all, measure the request value, not the display form.
  Traces: resiliencehubv2.create-policy-kms-key-id-at-length-limit-reaches-the-key-lookup.

Cause 3 of 3: CreateInputSource never performs the EKS cluster access check and creates the input source instead of refusing it.
  AWS: recorded behavior only (the model declares the error, not the condition). When `resourceConfiguration.eks.clusterArn` names an EKS cluster the service's invoker role cannot reach, AWS refuses the request with AccessDeniedException and message `The invoker role does not have access to the EKS cluster: <clusterArn>` — fixed text `The invoker role does not have access to the EKS cluster: ` followed by the clusterArn taken verbatim from the request — and creates nothing, so ListInputSources for that service stays empty. Smithy: CreateInputSource errors include AccessDeniedException (errorKind client, httpError 403).
  Emulator: answers HTTP 200 with `serviceArn` and a freshly minted `inputSourceId`, i.e. it persists an input source for a cluster that does not exist and that the invoker role (which holds no policy at all in this check) cannot read. No `message` and no error type are returned.
  Why: a client relying on CreateInputSource failing closed when a cluster is unreachable is told discovery is wired up when it is not; the 403 is how a caller learns to fix the invoker role's trust policy and access entry, and it never arrives. Every later call in the same service then sees state AWS does not have (the phantom source is listed by ListInputSources). It also masks the one validation this check targets: because the request never reaches the access check, the boundary between an accepted and a refused label value cannot be observed at all.
  Fix: the CreateInputSource handler — resolve `eks.clusterArn` against the clusters the service's invoker role can reach in state and raise AccessDeniedException BEFORE writing the input source to state.
  Traces: resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected.

Relation to open issues: the open wire-sweep issue `20261229T125725Z-resiliencehubv2-validationexception-messages-emit-raw-json-schema-text.md` reports the same renderer family on other members (CreateInputSource.eks.clusterArn, CreatePolicy with an EMPTY kmsKeyId, CreateServiceFunction.description truncation, CreateService, CreateTest, ListFailureModeFindings, ListAssertions) and `20261229T125725Z-resiliencehubv2-missing-semantic-validation-accepts-invalid-createinputsource-and.md` reports the missing EKS access check from a wire fixture; neither carries the behavioral check keys replayed here, so causes 1-3 above are filed with the behavioral checks that evidence them. The third open issue (TagResource empty response omits Content-Length) is unrelated.

## Evidence
Suite simparity-behavioral-aws-v1, resiliencehubv2 37/42 (5 failed; 1 of the 5, import-policy-repeated-with-same-client-token-rejected-on-name, is ALREADY FILED against unimplemented ImportPolicy and is not part of this issue).

Cause 1 — resiliencehubv2.eks-input-source-namespace-and-label-key-grammar, CreateInputSource with resourceConfiguration={'eks': {'clusterArn': <live cluster>, 'namespaces': ['Storefront']}}:
  expected (code, message): ('ValidationException', '[instance failed to match exactly one schema (matched 0 out of 7)]')
  actual   (code, message): ('ValidationException', '[ECMA 262 regex "^[a-z0-9]([-a-z0-9]*[a-z0-9])?$" does not match input string "Storefront"]')
  HTTP status matched (400); only the message diverged.

Cause 1 — resiliencehubv2.input-source-tag-with-eleven-values-rejected, CreateInputSource with resourceConfiguration={'resourceTags': [{'key':'team','values':[<11 values>]}, {'key':'owner','values':[]}]}:
  expected: ('ValidationException', '[instance failed to match exactly one schema (matched 0 out of 7)]')
  actual:   ('ValidationException', '[array is too long: must have at most 10 elements but instance has 11 elements]')
  The 10-value request in the same check is accepted and stored as sent, so only the refusal wording diverges.

Cause 2 — resiliencehubv2.create-policy-kms-key-id-at-length-limit-reaches-the-key-lookup, CreatePolicy with a kmsKeyId one character over the 2048 maximum:
  expected: ('ValidationException', 'The request body has one or more fields that are not valid. Check the field formats in the API reference.')
  actual:   ('ValidationException', '[string "qqqq…… [2049 bytes]" is too long (length: 272, maximum allowed: 2048)]')
  Note the reported length 272 is the length of the emulator's elided rendering, not of the 2049-character request value.

Cause 3 — resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected, CreateInputSource with resourceConfiguration.eks.labelSelector.matchExpressions=[{'key':'tier','operator':'IN','values':[<63-character value>]}] against a cluster ARN the invoker role cannot reach:
  expected: 403 AccessDeniedException, message 'The invoker role does not have access to the EKS cluster: <clusterArn from the request>'
  actual:   HTTP 200 {'serviceArn': 'arn:aws:resiliencehub:<region>:<account>:service/<name>:<id>', 'inputSourceId': '<uuid>'} — the input source was created.

Model references used: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/smithy-model/com-amazonaws-resiliencehubv2-ngrhservicecore.json — ResourceConfiguration (union: resourceTags, cfnStackArn, tfStateFileUrl, eks, designFileS3Url); EksSource.namespaces -> EksNamespaceList @length 1..10, member EksNamespace @length 1..63 @pattern ^[a-z0-9]([-a-z0-9]*[a-z0-9])?$; ResourceTag.values -> TagValueList @length 0..10; EksLabelValue @length 0..63; CreatePolicy.kmsKeyId -> KmsKeyId @length 1..2048; CreateInputSource errors {AccessDeniedException 403, ValidationException 400, ...}, POST /v2/create-input-source; CreatePolicy POST /v2/create-policy.
Handler locations: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/ops/create_input_source.rs and create_policy.rs, with state in src/state.rs.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite() for suite simparity-behavioral-aws-v1 and watch the resiliencehubv2 section.
2. Cause 1a: replay check resiliencehubv2.eks-input-source-namespace-and-label-key-grammar — POST /v2/create-input-source with resourceConfiguration.eks.namespaces=['Storefront'] (an uppercase namespace). Expect 400 ValidationException with message '[instance failed to match exactly one schema (matched 0 out of 7)]'; the emulator returns the ECMA-262 regex text for EksNamespace instead.
3. Cause 1b: replay check resiliencehubv2.input-source-tag-with-eleven-values-rejected — POST /v2/create-input-source with one resourceTags entry carrying 11 values. Expect the same union-level message; the emulator returns 'array is too long: must have at most 10 elements but instance has 11 elements'. The sibling 10-value request in the same check must still be accepted and listed as sent.
4. Cause 2: replay check resiliencehubv2.create-policy-kms-key-id-at-length-limit-reaches-the-key-lookup — POST /v2/create-policy with a kmsKeyId of 2049 characters. Expect 400 ValidationException with the fixed sentence 'The request body has one or more fields that are not valid. Check the field formats in the API reference.'; the emulator returns a bracketed too-long message whose reported length (272) is that of its own truncated echo. Then send a kmsKeyId of exactly 2048 characters and confirm it passes the format check and is refused by the key lookup with a message of the form "KMS RequestId: <id> - Invalid keyId '<the kmsKeyId sent>'", and that neither request leaves a policy visible in ListPolicies.
5. Cause 3: replay check resiliencehubv2.input-source-eks-label-value-over-63-characters-rejected — create a service whose invoker role has no permissions, then POST /v2/create-input-source with resourceConfiguration.eks.clusterArn naming a cluster that role cannot reach and a matchExpressions value of 63 characters. Expect 403 AccessDeniedException with 'The invoker role does not have access to the EKS cluster: <clusterArn>' and ListInputSources empty; the emulator answers 200 and the created inputSourceId is then listed.
