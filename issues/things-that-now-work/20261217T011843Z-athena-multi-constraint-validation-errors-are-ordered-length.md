Issue-Source: trace-sweep-divergence
Issue-Trace: athena-create-notebook-name-and-token-length-edges
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-create-notebook-name-and-token-length-edges athena-delete-notebook-id-length-edge delete-notebook-id-length-bounds athena-export-notebook-id-length-edge athena-list-notebook-sessions-id-length-and-max-results-edges athena-update-notebook-metadata-id-and-token-length-edges get-notebook-metadata-id-one-past-max-length update-notebook-id-one-past-max-length
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|CreateNotebook|4xx->4xx|$.Message
Issue-Key: athena|DeleteNotebook|4xx->4xx|$.Message
Issue-Key: athena|ExportNotebook|4xx->4xx|$.Message
Issue-Key: athena|ListNotebookSessions|4xx->4xx|$.Message
Issue-Key: athena|UpdateNotebookMetadata|4xx->4xx|$.Message
Issue-Key: athena|GetNotebookMetadata|4xx->4xx|$.Message
Issue-Key: athena|UpdateNotebook|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# athena: multi-constraint validation errors are ordered length-before-pattern on notebook ids and client tokens

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotebook

## Description
Seven net-new causes, one per operation, all of the same shape: when a single member violates BOTH its @pattern and its @length, AWS's aggregated validation message lists the pattern failure FIRST and the length failure second; the emulator emits the two clauses in the opposite order. The status (400), the exception type and the clause texts are right — only the order of the semicolon-separated clauses is wrong, and a client that matches the message (or compares it to AWS's) sees a different string.

The shared requirement: for a member that fails N constraints, AWS renders "<N> validation errors detected: " followed by the clauses joined by "; ", pattern-before-length. Fixed text per clause: "Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" and "Value at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". The member name, the pattern and the limit come from the model; the count comes from how many constraints the request violated.

Cause 1 of 7: CreateNotebook.ClientRequestToken.
AWS (Smithy: ImportNotebook/CreateNotebook ClientRequestToken @length min 1 max 36, @pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$; error InvalidRequestException, HTTP 400): a 37-character non-UUID token is refused 400 with "2 validation errors detected: Value at 'clientRequestToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}; Value at 'clientRequestToken' failed to satisfy constraint: Member must have length less than or equal to 36".
Emulator: same two clauses, length clause first.
Why: the message is a documented part of the error contract; a client comparing or parsing it positionally reads a different first failure.
Fix: the constraint-message renderer used by the notebook operations' input validation — the clause ordering must follow AWS's (pattern before length), not the order the validators happen to run in.
Traces: athena-create-notebook-name-and-token-length-edges#task#6

Cause 2 of 7: DeleteNotebook.NotebookId (same inversion, member 'notebookId', @pattern [a-f0-9]{8}-... and @length max 36).
AWS: 400 with the pattern clause first, length clause second.
Emulator: length clause first.
Fix: the same renderer, reached from DeleteNotebook's validation.
Traces: athena-delete-notebook-id-length-edge#task#1, delete-notebook-id-length-bounds#task#6, delete-notebook-id-length-bounds#task#7

Cause 3 of 7: ExportNotebook.NotebookId — identical inversion.
Traces: athena-export-notebook-id-length-edge#task#1

Cause 4 of 7: ListNotebookSessions.NotebookId — identical inversion.
Traces: athena-list-notebook-sessions-id-length-and-max-results-edges#task#2

Cause 5 of 7: UpdateNotebookMetadata.NotebookId — identical inversion.
Traces: athena-update-notebook-metadata-id-and-token-length-edges#task#2, athena-update-notebook-metadata-id-and-token-length-edges#task#3

Cause 6 of 7: GetNotebookMetadata.NotebookId — identical inversion.
Traces: get-notebook-metadata-id-one-past-max-length#task#1

Cause 7 of 7: UpdateNotebook.NotebookId — identical inversion.
Traces: update-notebook-id-one-past-max-length#task#1

The open behavioral issue 20261216T203440Z-athena-refusal-and-query-failure-messages-are-emulator covers other message defects (CodeBlock, MaxResults, CTAS) but says nothing about multi-clause ordering and does not carry any of these replay keys.

## Evidence
Every cause is a $.Message value_mismatch at HTTP 400 with the two clauses transposed. Representative (CreateNotebook, athena-create-notebook-name-and-token-length-edges#task#6): expected "2 validation errors detected: Value at 'clientRequestToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}; Value at 'clientRequestToken' failed to satisfy constraint: Member must have length less than or equal to 36" | got "2 validation errors detected: Value at 'clientRequestToken' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'clientRequestToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}". The notebookId causes (DeleteNotebook, ExportNotebook, ListNotebookSessions, UpdateNotebookMetadata, GetNotebookMetadata, UpdateNotebook) show the identical transposition with member 'notebookId'.

## Steps to Reproduce
1. CreateNotebook(WorkGroup=<spark workgroup>, Name=<valid>, Type='IPYNB', ClientRequestToken=<37 characters that are not a UUID>) and read $.Message from the 400.
2. Call DeleteNotebook / ExportNotebook / GetNotebookMetadata / UpdateNotebook / UpdateNotebookMetadata / ListNotebookSessions with NotebookId=<37 characters that are not a UUID> and read $.Message from each 400.
3. Compare the order of the two semicolon-separated clauses against the recorded responses: AWS puts the regular-expression clause first.
