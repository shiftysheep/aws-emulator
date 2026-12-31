Issue-Source: trace-sweep-divergence
Issue-Trace: create-saml-provider-private-key-charset-cells
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-saml-provider-private-key-charset-cells saml-provider-assertion-encryption-mode-outside-enum-refused delegation-request-parameter-value-pattern-refused iam-delegation-requests-owner-id-character-pattern iam-list-entities-for-policy-entity-filter-allowed-values iam-simulate-custom-policy-scp-document-length simulate-custom-policy-boundary-document-character-range simulate-custom-policy-context-key-type-outside-enum-refused simulate-principal-policy-resource-policy-length-bounds
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreateSAMLProvider|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreateDelegationRequest|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListDelegationRequests|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|ListEntitiesForPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|SimulateCustomPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|SimulatePrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IAM constraint-violation messages render pattern, enum and nullability constraints unlike AWS

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSAMLProvider

## Description
Six net-new causes, all one fault class: the emulator's shared "N validation error detected: ..." renderer builds the per-constraint clause differently from AWS. Status (400) and error code (ValidationError / InvalidInput) agree in every one of these; only $.ErrorResponse.Error.Message diverges, so the whole bundle lives in the query-protocol constraint-violation message builder.

Cause 1 of 6 — CreateSAMLProvider, the AddPrivateKey character-class pattern is echoed in the wrong form.
AWS: Smithy: CreateSAMLProvider.AddPrivateKey targets privateKeyType with @pattern "^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$" and @length min 1 / max 16384; error InvalidInputException (awsQueryError InvalidInput, 400) and the recorded refusal is 400 ValidationError. The recorded AWS message is "1 validation error detected: Value at 'addPrivateKey' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u007E\\u0080-\\u00FF]+". Two things are requirements here: AWS renders the pattern UNANCHORED (no leading ^, no trailing $) and it renders its own service-side class, which splits the printable/high range as \\u0020-\\u007E\\u0080-\\u00FF rather than the model's collapsed \\u0020-\\u00FF. Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the member name (addPrivateKey, lower-camel first letter, taken from the request member) and the pattern text for that member.
Emulator: emits the same sentence but with the pattern as "^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$" — anchors included and the character class taken verbatim from the Smithy trait.
Why: a client or test that asserts on the refusal text (and AWS's own docs/console surface it verbatim) sees a pattern it never gets from AWS; worse, the anchors make the emulator's text structurally different from every AWS constraint message, so any generic parser of these refusals breaks on all of them at once.
Fix: the shared constraint-violation message renderer used by the query-protocol input validation layer — strip the @pattern anchors before formatting, and carry the service's own documented character class per member rather than reusing the model trait.
Traces: create-saml-provider-private-key-charset-cells#task#1 (also covers saml-provider-assertion-encryption-mode-outside-enum-refused#task#1 and #task#2).

Cause 2 of 6 — CreateDelegationRequest, a "Member must not be null" clause is appended where AWS emits none.
AWS: recorded behavior only for the message text (the model constrains the nested Permissions parameter values list members by pattern). AWS answers 400 ValidationError with "1 validation error detected: Value at 'permissions.parameters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: [ -~]+]" — the bracketed list contains ONLY the constraints the submitted member actually violated. Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy constraint: [", "]". Variable parts: the dotted member path (including the 1-based list index) and the violated-constraint clauses.
Emulator: appends ", Member must not be null" inside the bracket, producing "[Member must satisfy regular expression pattern: [ -~]+, Member must not be null]" for a member that was present and non-null.
Why: the client is told the value was null when it was supplied, which misdirects the caller to the wrong field problem entirely.
Fix: the nested-member validation walker — only emit the nullability clause when the member is actually absent, not unconditionally for every @required-ish nested member.
Traces: delegation-request-parameter-value-pattern-refused#task#1.

Cause 3 of 6 — ListDelegationRequests, the OwnerId pattern is echoed anchored.
AWS: recorded behavior only for the rendering. AWS answers 400 ValidationError "1 validation error detected: Value at 'ownerId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9:/+=,.@_-]+$" — here AWS DOES keep the anchors.
Emulator: emits the same sentence with "[a-zA-Z0-9:/+=,.@_-]+", anchors stripped.
Why: taken together with cause 1 this shows the renderer normalises anchors in one direction for every member, where AWS reproduces the service's own per-member pattern string as-is (anchored for ownerId, unanchored for addPrivateKey). A client cannot recompile the advertised pattern and get the same accept/reject set.
Fix: same renderer as cause 1 — the pattern string must be a per-member literal the service owns, not a transformation of the model trait.
Traces: iam-delegation-requests-owner-id-character-pattern#task#4 (also #task#5).

Cause 4 of 6 — ListEntitiesForPolicy, the enum value set is listed in the wrong order.
AWS: Smithy: ListEntitiesForPolicy.EntityFilter targets EntityType, values [User, Role, Group, LocalManagedPolicy, AWSManagedPolicy]; error InvalidInputException (InvalidInput, 400). The recorded AWS refusal is 400 ValidationError "1 validation error detected: Value at 'entityFilter' failed to satisfy constraint: Member must satisfy enum value set: [LocalManagedPolicy, User, AWSManagedPolicy, Role, Group]". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable part: the member name and the service's own ordering of the value set — which is NOT the model's declaration order.
Emulator: lists the model's declaration order, "[User, Role, Group, LocalManagedPolicy, AWSManagedPolicy]".
Why: an exact-match assertion on the refusal text fails; a caller reading the list to learn the allowed values gets the right set but never the string AWS returns.
Fix: the enum-violation branch of the same renderer — record the service's advertised value-set ordering for EntityType instead of iterating the model enum.
Traces: iam-list-entities-for-policy-entity-filter-allowed-values#task#2.

Cause 5 of 6 — SimulateCustomPolicy, the SCP-document constraint list again gains a spurious "Member must not be null" and renders the character class collapsed.
AWS: Smithy: SimulateCustomPolicy.OrderedOrganizationPolicyInputList (length 0..7) whose members carry ServiceControlPolicyInputList; error InvalidInputException (InvalidInput, 400). Recorded AWS message: "1 validation error detected: Value at 'orderedOrganizationPolicyInputList.1.member.serviceControlPolicyInputList' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 131072, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u007E\\u00A1-\\u00FF]+]". Note the class AWS advertises for a policy document here is \\u0020-\\u007E\\u00A1-\\u00FF (the \\u007F-\\u00A0 band excluded).
Emulator: renders the class as \\u0020-\\u00FF and appends ", Member must not be null" to the bracketed list.
Why: same two client-visible defects as causes 1 and 2, on a different operation — the advertised accepted character range is wider than AWS's and the caller is told a supplied member was null.
Fix: same renderer; the per-member pattern literal for policy-document-typed members and the nullability-clause guard.
Traces: iam-simulate-custom-policy-scp-document-length#task#1 (also #task#2, simulate-custom-policy-boundary-document-character-range#task#2, simulate-custom-policy-context-key-type-outside-enum-refused#task#1).

Cause 6 of 6 — SimulatePrincipalPolicy, the over-length ResourcePolicy refusal message does not reproduce AWS's value-echoing form.
AWS: Smithy: SimulatePrincipalPolicy.ResourcePolicy targets policyDocumentType, @length 1..131072, @pattern "^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$"; error InvalidInputException (InvalidInput, 400). For this violation AWS uses the value-echoing variant of the constraint message: fixed text "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: ", with the submitted document echoed verbatim (the recording shows the JSON policy followed by its trailing newline padding), the member name, and the violated constraint as the variable parts.
Emulator: answers 400 with the right error code but a message that differs at $.ErrorResponse.Error.Message (the replay report truncates the compared text; re-replay the step to see the full pair).
Why: AWS's refusal echoes the offending value, which is what a caller uses to identify WHICH of several policy inputs was rejected; a message that omits or reshapes the echo makes a multi-policy simulation refusal unattributable.
Fix: the same renderer — select the value-echoing form ("Value '<value>' at '<member>'") for the members AWS echoes, rather than always using the value-less form.
Traces: simulate-principal-policy-resource-policy-length-bounds#task#4 (also #task#5).

## Evidence
Cause 1 — expected "...pattern: [\\u0009\\u000A\\u000D\\u0020-\\u007E\\u0080-\\u00FF]+", actual "...pattern: ^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$" (400 vs 400).
Cause 2 — expected "[Member must satisfy regular expression pattern: [ -~]+]", actual "[Member must satisfy regular expression pattern: [ -~]+, Member must not be null]".
Cause 3 — expected "pattern: ^[a-zA-Z0-9:/+=,.@_-]+$", actual "pattern: [a-zA-Z0-9:/+=,.@_-]+".
Cause 4 — expected "enum value set: [LocalManagedPolicy, User, AWSManagedPolicy, Role, Group]", actual "enum value set: [User, Role, Group, LocalManagedPolicy, AWSManagedPolicy]".
Cause 5 — expected "[... , Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u007E\\u00A1-\\u00FF]+]", actual "[... , Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+, Member must not be null]".
Cause 6 — expected message begins "1 validation error detected: Value '{\"Version\":\"2012-10-17\",\"Statement\":[{\"Sid\":\"RefuseSourceUser\",...}]}...' ..."; actual message differs at $.ErrorResponse.Error.Message with status 400 and code matching.
In all six the HTTP status and the Error.Code match AWS; only Error.Message diverges, which localises the fault to the message renderer and not to the validation decision.

## Steps to Reproduce
1. Replay fixture create-saml-provider-private-key-charset-cells and compare step task#1's $.ErrorResponse.Error.Message.
2. Replay delegation-request-parameter-value-pattern-refused step task#1.
3. Replay iam-delegation-requests-owner-id-character-pattern step task#4.
4. Replay iam-list-entities-for-policy-entity-filter-allowed-values step task#2.
5. Replay iam-simulate-custom-policy-scp-document-length step task#1.
6. Replay simulate-principal-policy-resource-policy-length-bounds step task#4.
Each submits a member that violates a pattern/enum/length constraint and compares the rendered refusal message.
