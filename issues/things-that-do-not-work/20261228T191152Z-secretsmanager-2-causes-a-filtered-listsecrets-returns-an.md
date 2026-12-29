Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum secretsmanager-tag-name-rotation-rule-and-principal-edge-values
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|ListSecrets|2xx->2xx|$.SecretList[*]
Issue-Key: secretsmanager|ValidateResourcePolicy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 76820772104f88d191c24f11fb6729f3203bf421

# secretsmanager: 2 causes — a filtered ListSecrets returns an empty SecretList, and a malformed policy principal is refused as unsupported instead of as a syntax error

> _Note: this issue was identified against the code base at commit `76820772104f88d191c24f11fb6729f3203bf421`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSecrets

## Description
Two net-new Secrets Manager wire divergences, both in how a request's own text is interpreted (the ListSecrets filter matcher, and the resource-policy principal classifier). Both are emulator defects; the recorded fixtures are only examples. 2 causes, each with its own fixture and step.

Cause 1 of 2: ListSecrets with Filters selects nothing for a secret that satisfies the filter (fixture secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum, step task#4).
AWS: Smithy: ListSecrets.Filters -> FiltersListType (@length 0..10) of Filter{Key: FilterNameStringType one of description|name|tag-key|tag-value|primary-region|owning-service|all, Values: FilterValuesStringList @length 1..10}. Filter$Key documents 'all: Breaks the filter value string into words and then searches all attributes for matches. Not case-sensitive.', 'description: Prefix match, not case-sensitive', and prefix, case-sensitive matching for name/tag-key/tag-value/primary-region/owning-service; Filter$Values documents the leading '!' negation prefix. Recorded behavior: ListSecrets answers 200 with SecretList containing the probe secret — the entry carries ARN, Name, Description, CreatedDate, LastChangedDate and SecretVersionsToStages for the secret the filter names (in the recording the probe secret named '...credsDatabase892' with Description 'db=prod1 #ops').
Emulator: answers 200 but with SecretList empty, so $.SecretList[0] is missing where the recording has the matching secret. The same divergence is produced by the following step of the same fixture, which repeats the lookup with another filter token from the enum.
Why: a client that locates a secret by filter (console-style search, 'all' token search, tag or description search, or a partial-identifier lookup) is told the secret does not exist. It is served 200 with an empty page rather than an error, so the client cannot tell a wrong match from an account that genuinely holds no such secret, and any create-if-absent flow built on the search will duplicate or skip the secret.
Fix: the filter matcher that ListSecrets (and BatchGetSecretValue, which shares it) selects with — crate::state::matches_filter / matches_filter_value / matches_text / searchable_attributes — plus its use in the ListSecrets handler. Hypothesis (neither the model nor the recording states the mechanism): matches_text only accepts a search word that is a prefix of the WHOLE attribute or of one of its alphanumeric WORDS, so a token occurring inside a word of an attribute (e.g. inside a name's generated suffix) is not found; and searchable_attributes, the attribute set the 'all' key searches, lists only name, region, description, owning-service and tag keys/values — the secret's ARN is not among them, so an 'all' token drawn from the identifier does not match. AWS searches 'all attributes' for the words of the value.
Traces: secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum#task#4 (and #task#5, the same cluster). Code: services/service-com-amazonaws-secretsmanager-secretsmanager/src/ops/list_secrets.rs lines 196-215 (the filter pass) and services/service-com-amazonaws-secretsmanager-secretsmanager/src/state.rs lines 1636-1774 (matches_filter, matches_filter_value, matches_text, words, searchable_attributes).

Cause 2 of 2: ValidateResourcePolicy reports an unsupported principal where AWS reports a syntax error (fixture secretsmanager-tag-name-rotation-rule-and-principal-edge-values, step task#18).
AWS: Smithy: ValidateResourcePolicy models MalformedPolicyDocumentException (HTTP 400, 'The resource policy has syntax errors.') and documents that the operation 'Checks for correct syntax in a policy'. Recorded behavior: for a resource policy whose Principal element carries an identifier that reads as no principal at all (a bare name, a half-written ARN, a number that is no account id — the principal edge values this fixture walks), the call is refused HTTP 400 with the message 'This resource policy contains a syntax error.' The whole message is fixed text for this error class: it names no part of the document, no secret and no principal, so there is no variable part to fill from the request.
Emulator: refuses with HTTP 400 but the message 'This resource policy contains an unsupported principal.' — i.e. it classifies a principal identifier that does not parse as a principal under the UNSUPPORTED-principal sentence rather than under the syntax-error sentence. (The emulator's own documentation of the weaker predicate already states the intended split: 'an identifier that is no principal at all (names_an_unusable_policy_principal) is a syntax failure', while the handler answers the unsupported sentence for it.)
Why: a caller using ValidateResourcePolicy as a pre-flight guard, or matching on the refusal text to tell a mistyped/truncated ARN from a principal in an account it may not grant to, is told the wrong thing: it reports 'name a different principal' where AWS reports 'the document does not parse', so remediation and error-message assertions diverge even though the status and error code agree.
Fix: the principal classification in the ValidateResourcePolicy handler — the branch that answers VALIDATE_UNSUPPORTED_PRINCIPAL_MESSAGE for names_an_unusable_policy_principal must answer the syntax-error sentence (VALIDATE_SYNTAX_ERROR_MESSAGE / MALFORMED_POLICY_MESSAGE) instead, leaving the unsupported sentence to names_unsupported_policy_principal (a well-formed principal of an account this emulator does not serve).
Traces: secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#18. Code: services/service-com-amazonaws-secretsmanager-secretsmanager/src/ops/validate_resource_policy.rs lines 219-230 and services/service-com-amazonaws-secretsmanager-secretsmanager/src/state.rs lines 1796 (VALIDATE_SYNTAX_ERROR_MESSAGE), 2258-2304 (VALIDATE_UNSUPPORTED_PRINCIPAL_MESSAGE, names_unsupported_policy_principal, names_an_unusable_policy_principal).

No open issue covers either cause: the existing open secretsmanager issues are about rotation never running, CloudFormation SecretTargetAttachment stacks, RDS/Redshift managed secrets and CDK deploys — none touches ListSecrets filter selection or the ValidateResourcePolicy refusal wording.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 1054 steps, 1051 passed, 3 mismatched, 0 errored, 0 blocked (score 99.7%); emulator_up true, bootstrap_signal false. Both clusters report stub_path empty and owned_by empty, so neither is already filed.

Cause 1 — service=secretsmanager, operation ListSecrets, verdict mismatch, expected_status 200 / actual_status 200, divergence_key 'service=secretsmanager|ListSecrets|status=200->200|keys=$.SecretList[0]'.
  detail: $.SecretList[0]: missing (expected {'ARN': 'arn:aws:secretsmanager:us-west-2:000000000000:secret:sim2real-probe-secretsmanager-rread-795c88becredsDatabase892-CqYzUG', 'CreatedDate': '<shaped-not-asserted>', 'Description': 'db=prod1 #ops', 'LastChangedDate': '<shaped-not-asserted>', 'Name': 'sim2real-probe-secretsmanager-rread-795c88becredsDatabase892', 'SecretVersionsToStages': {'d0c462bf-f37a-4f2c-914c-9f3aad10882a': ['AWSCURRENT']}}, got None)
  Expected: 200 with SecretList holding the secret the filter selects. Actual: 200 with an empty SecretList.
  Cluster members (2): secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum#task#4, secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum#task#5.
  (The ARN, the generated 6-character suffix, the version UUID and the probe name above are one recording's values, not requirements; the requirement is that a secret satisfying the filter appears in SecretList.)

Cause 2 — service=secretsmanager, operation ValidateResourcePolicy, verdict mismatch, expected_status 400 / actual_status 400, divergence_key 'service=secretsmanager|ValidateResourcePolicy|status=400->400|keys=$.Message'.
  detail: $.Message: value_mismatch (expected 'This resource policy contains a syntax error.', got 'This resource policy contains an unsupported principal.')
  Expected: HTTP 400 MalformedPolicyDocumentException, Message 'This resource policy contains a syntax error.' (entirely fixed text). Actual: HTTP 400 with Message 'This resource policy contains an unsupported principal.'
  Cluster members (1): secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#18.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture 'secretsmanager-partial-arn-lookup-all-filter-tokens-and-filter-key-enum', step task#4 (and task#5) — a ListSecrets carrying the fixture's Filters over an account that holds the probe secret. Observe HTTP 200 with SecretList == [] instead of 200 with the matching secret as SecretList[0].
4. Cause 2: replay fixture 'secretsmanager-tag-name-rotation-rule-and-principal-edge-values', step task#18 — a ValidateResourcePolicy whose ResourcePolicy names, under the AWS principal type, an identifier that is no principal of any account (a bare name / half-written ARN / non-account number). Observe HTTP 400 with Message 'This resource policy contains an unsupported principal.' instead of 'This resource policy contains a syntax error.'
