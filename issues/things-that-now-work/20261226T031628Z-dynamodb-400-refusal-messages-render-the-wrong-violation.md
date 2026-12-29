Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-create-table-secondary-index-name-length-limits
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-create-table-secondary-index-name-length-limits dynamodb-create-table-throughput-bounds-precedence dynamodb-create-table-vector-search-schema-attribute-name-length dynamodb-create-table-violations-listed-and-table-class-checked-first dynamodb-enum-violations-name-the-allowed-values dynamodb-delete-item-expected-value-json-type-matrix-rejected dynamodb-delete-item-return-values-and-consumed-capacity-enum-errors-aggregate dynamodb-deleteitem-multi-error-aggregation dynamodb-return-options-enum-errors-aggregate-in-fixed-order dynamodb-single-item-write-constraint-violations-listed-with-table-name dynamodb-single-item-write-violations-listed-without-key-or-item dynamodb-malformed-table-names-listed-with-other-violations dynamodb-single-item-write-violations-listed-with-key-or-item dynamodb-partiql-backtick-ion-literals-rejected-by-type dynamodb-partiql-double-quoted-words-in-collections dynamodb-partiql-double-quoted-words-in-value-positions dynamodb-partiql-index-qualifier dynamodb-partiql-insert-nested-values-and-key-refusals dynamodb-partiql-insert-value-forms-other-than-one-struct dynamodb-partiql-insert-value-key-rules-and-existing-keys dynamodb-partiql-null-key-value-refusals dynamodb-partiql-number-literal-range-refusals-report-the-value-path dynamodb-partiql-quoted-and-unquoted-words-in-nested-values dynamodb-partiql-repeated-keys-in-nested-values dynamodb-partiql-repeated-struct-key-refusals dynamodb-partiql-select-limit-and-next-token-pages dynamodb-partiql-select-limit-values-and-malformed-next-token dynamodb-partiql-select-next-token-forms dynamodb-partiql-select-paging-limit-and-next-token dynamodb-partiql-statement-refusals-and-their-messages dynamodb-partiql-statement-validation-messages dynamodb-partiql-update-document-paths-and-returning-keywords
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|CreateTable|4xx->4xx|$.message
Issue-Key: dynamodb|DeleteItem|4xx->4xx|$.message
Issue-Key: dynamodb|PutItem|4xx->4xx|$.message
Issue-Key: dynamodb|ExecuteStatement|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# dynamodb: 400 refusal messages render the wrong violation set, prefix and key path (4 causes)

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Four net-new wire causes with one shared fault: the emulator refuses the request with the right HTTP status (400) and, where applicable, the right __type, but the MESSAGE it renders is not the message AWS renders — it reports a different violation set, drops the counted prefix, or names a different key path. An error message is part of the contract, so each of these is a defect in its own right. There are 4 causes to close. Operations affected: CreateTable (cause 1), DeleteItem (cause 2), PutItem (cause 3), ExecuteStatement (cause 4).

Related, but NOT carrying these: the open issues 20261225T111653Z-dynamodb-validationexception-refusals-render-the-wrong-violation-set.md and 20261225T121012Z-dynamodb-5-causes-400-refusals-diverge-in-error.md own OTHER clusters of the same family (GetItem and Query renderings of the malformed-table-name probe, among others); this replay reports all four clusters below with an EMPTY owned_by, so neither issue's replay pointer covers them.

Cause 1 of 4: a @length violation on a member of a LIST is rendered per-member instead of per-list, so both the quoted value, the path and the constraint text differ.
  AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810) models Projection.NonKeyAttributes : NonKeyAttributeNameList (@length min 1 max 20) whose member targets NonKeyAttributeName (@length min 1 max 255). When an element exceeds 255 characters AWS answers HTTP 400 ValidationException with the message "1 validation error detected: Value '[<the whole list, bracketed and comma-joined>]' at '<path to the LIST member>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]". Variable parts taken from the request: the rendered list value and the input path (here 'localSecondaryIndexes.1.member.projection.nonKeyAttributes').
  Emulator: same status, but the message quotes only the offending ELEMENT, appends '.<n>.member' to the path, and states a single bound — "... Value '<element>' at 'localSecondaryIndexes.1.member.projection.nonKeyAttributes.1.member' failed to satisfy constraint: Member must have length less than or equal to 255".
  Why: a client (or a test) that matches the path or the composite constraint phrase AWS emits for list-member constraints sees neither, and the path it is given points at an element index that AWS never names.
  Fix: the shared request-validation message renderer — the branch that formats a constraint violation found on a list member must attribute it to the list, render the list value, and emit the composite "Member must satisfy constraint: [...]" form listing both bounds.
  Traces: dynamodb-create-table-secondary-index-name-length-limits#task#6 (cluster of 11, also covers #task#7, #task#8, dynamodb-create-table-throughput-bounds-precedence#task#3, dynamodb-create-table-vector-search-schema-attribute-name-length#task#1 and #task#2, dynamodb-create-table-violations-listed-and-table-class-checked-first#task#2/#4/#5, dynamodb-enum-violations-name-the-allowed-values#task#3/#4).

Cause 2 of 4: the "One or more parameter values were invalid" refusal is emitted WITHOUT the counted "N validation error(s) detected: " prefix.
  AWS: Smithy documents ExpectedAttributeValue as returning a ValidationException when Exists/Value are combined illegally ("DynamoDB returns a ValidationException if: Exists is true but there is no Value to check"). The recorded 400 message is "1 validation error detected: One or more parameter values were invalid: Value must be provided when Exists is null for Attribute: <attributeName>". Fixed text: the "<N> validation error detected: " prefix and "One or more parameter values were invalid: Value must be provided when Exists is null for Attribute: "; variable part: the attribute name, taken from the Expected map key in the request.
  Emulator: same status and __type, but the message starts at "One or more parameter values were invalid: ..." — the counted prefix is missing.
  Why: clients and SDK test suites discriminate validation refusals by that prefix (and by the count it carries); without it the refusal does not parse as a counted validation error.
  Fix: the single-item write validation path (DeleteItem/PutItem/UpdateItem Expected handling) must route this refusal through the same counted-prefix renderer as the constraint violations.
  Traces: dynamodb-delete-item-expected-value-json-type-matrix-rejected#task#6 (cluster of 7, also covers dynamodb-delete-item-return-values-and-consumed-capacity-enum-errors-aggregate#task#4, dynamodb-deleteitem-multi-error-aggregation#task#8, dynamodb-return-options-enum-errors-aggregate-in-fixed-order#task#6, dynamodb-single-item-write-constraint-violations-listed-with-table-name#task#4, dynamodb-single-item-write-violations-listed-without-key-or-item#task#3 and #task#6).

Cause 3 of 4: a tableName that violates BOTH @length and @pattern is reported twice and the violations are ordered by the wrong member.
  AWS: Smithy models TableName as a string with @length min 3 max 255 and @pattern ^[a-zA-Z0-9_.-]+$, and ReturnConsumedCapacity as @enum [INDEXES, TOTAL, NONE]. For a PutItem carrying a too-short, non-matching table name and a bogus ReturnConsumedCapacity, AWS answers 400 with TWO violations, the length one only (the pattern violation on the same value is suppressed), ordered with tableName before returnConsumedCapacity: "2 validation errors detected: Value '<tableName>' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value '<value>' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]". Fixed text: the "N validation errors detected: " prefix, the "Value '...' at '...' failed to satisfy constraint: " frame, "Member must have length greater than or equal to 3", "Member must satisfy enum value set: [INDEXES, TOTAL, NONE]" and the "; " separator; variable parts: the two offending values from the request.
  Emulator: same status, but it reports THREE violations — it adds the @pattern violation for the same tableName value that already failed @length — and it lists returnConsumedCapacity FIRST, so both the count in the prefix and the order of the clauses differ.
  Why: the count in the prefix is the first thing a client reads, and callers that assert on "2 validation errors detected" or on the first clause naming the first offending input member get a different answer from the emulator than from AWS.
  Fix: the shared constraint-violation collector for the write handlers — at most one violation per input member per value (length wins over pattern on the same string) and emission ordered by the input member's position, not by check order.
  Traces: dynamodb-malformed-table-names-listed-with-other-violations#task#7 (cluster of 6, also covers dynamodb-return-options-enum-errors-aggregate-in-fixed-order#task#4, dynamodb-single-item-write-constraint-violations-listed-with-table-name#task#1, dynamodb-single-item-write-violations-listed-with-key-or-item#task#1, dynamodb-single-item-write-violations-listed-without-key-or-item#task#1 and #task#4).

Cause 4 of 4: the PartiQL Ion-literal refusal names the innermost attribute instead of the key's path from the document root.
  AWS: recorded behavior only (the Smithy model states no message text for ExecuteStatement's ValidationException). AWS answers 400 with "Ion Literals are not supported: <IonType> under key <dotted key path from the document root, beginning 'root'> at <line>:<col>:<len>". Fixed text: "Ion Literals are not supported: ", " under key ", " at "; variable parts taken from the statement: the Ion type name, the key path of the offending value, and its source position.
  Emulator: same status, same type name and same position, but the "under key" part is only the innermost map key, with no 'root'-anchored path (Hypothesis: the renderer passes the current key rather than the accumulated path while walking the value).
  Why: the key path is the only thing that tells a caller WHICH value in a nested PartiQL literal was rejected; a bare leaf name is ambiguous whenever the same attribute name appears at more than one depth.
  Fix: the PartiQL value-walker's error rendering in the ExecuteStatement handler — thread and emit the accumulated key path.
  Traces: dynamodb-partiql-backtick-ion-literals-rejected-by-type#task#14 (cluster of 43, also covers dynamodb-partiql-double-quoted-words-in-collections#task#4..#task#8, dynamodb-partiql-double-quoted-words-in-value-positions#task#4 and #task#5, dynamodb-partiql-index-qualifier#task#11, dynamodb-partiql-insert-nested-values-and-key-refusals#task#7, dynamodb-partiql-insert-value-forms-other-than-one-struct#task#6/#7/#9, dynamodb-partiql-insert-value-key-rules-and-existing-keys#task#9, dynamodb-partiql-null-key-value-refusals#task#12, dynamodb-partiql-number-literal-range-refusals-report-the-value-path#task#7, dynamodb-partiql-quoted-and-unquoted-words-in-nested-values#task#4..#task#8, dynamodb-partiql-repeated-keys-in-nested-values#task#4..#task#7).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Every cluster below answered HTTP 400 as AWS did and diverges only on $.message; all four are reported with an EMPTY owned_by and an empty stub_path, i.e. net-new.

Cause 1 — dynamodb-create-table-secondary-index-name-length-limits#task#6 (CreateTable, cluster size 11):
  $.message expected: "1 validation error detected: Value '[mmmm…(256 chars)]' at 'localSecondaryIndexes.1.member.projection.nonKeyAttributes' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]"
  $.message got:      "1 validation error detected: Value 'mmmm…(256 chars)' at 'localSecondaryIndexes.1.member.projection.nonKeyAttributes.1.member' failed to satisfy constraint: Member must have length less than or equal to 255"
  (the 256-character 'm' string and the index 1 are the fixture's own inputs; the requirement is the bracketed list rendering, the list-level path and the composite two-bound constraint text.)

Cause 2 — dynamodb-delete-item-expected-value-json-type-matrix-rejected#task#6 (DeleteItem, cluster size 7):
  $.message expected: "1 validation error detected: One or more parameter values were invalid: Value must be provided when Exists is null for Attribute: guard"
  $.message got:      "One or more parameter values were invalid: Value must be provided when Exists is null for Attribute: guard"
  ('guard' is the fixture's attribute name; the missing fixed text is the "1 validation error detected: " prefix.)

Cause 3 — dynamodb-malformed-table-names-listed-with-other-violations#task#7 (PutItem, cluster size 6):
  $.message expected: "2 validation errors detected: Value 'a;' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]"
  $.message got:      "3 validation errors detected: Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]; Value 'a;' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value 'a;' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+"
  ('a;' and 'Y' are the fixture's inputs; the divergences are the count (2 vs 3), the suppression of the pattern violation on a value that already failed length, and the clause order.)

Cause 4 — dynamodb-partiql-backtick-ion-literals-rejected-by-type#task#14 (ExecuteStatement, cluster size 43):
  $.message expected: "Ion Literals are not supported: INT under key root.x at 1:86:3"
  $.message got:      "Ion Literals are not supported: INT under key m at 1:86:3"
  (INT, the position 1:86:3 and the key names come from the fixture's statement; the requirement is that the key is the path from the document root.)

Model evidence: smithy_query shape NonKeyAttributeNameList -> list @length 1..20, member -> NonKeyAttributeName @length 1..255; shape TableName -> string @length 3..255, @pattern ^[a-zA-Z0-9_.-]+$; shape ReturnValue -> enum [NONE, ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW]; shape ExpectedAttributeValue -> doc "DynamoDB returns a ValidationException if: Exists is true but there is no Value to check".

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters whose divergence_key ends in status=400->400|keys=$.message for CreateTable, DeleteItem, PutItem and ExecuteStatement.
3. Cause 1: CreateTable with a LocalSecondaryIndexes entry whose Projection.NonKeyAttributes contains a 256-character element (fixture dynamodb-create-table-secondary-index-name-length-limits, step task#6) and compare the message's quoted value, path and constraint clause with the recording.
4. Cause 2: DeleteItem with an Expected entry that supplies neither Value nor Exists (fixture dynamodb-delete-item-expected-value-json-type-matrix-rejected, step task#6) and check that the message begins "1 validation error detected: ".
5. Cause 3: PutItem with TableName='a;' and ReturnConsumedCapacity='Y' (fixture dynamodb-malformed-table-names-listed-with-other-violations, step task#7) and check the prefix count is 2, that no regular-expression-pattern clause is emitted for the table name that already failed the length bound, and that the tableName clause precedes the returnConsumedCapacity clause.
6. Cause 4: ExecuteStatement with a backtick Ion INT literal nested under a map attribute (fixture dynamodb-partiql-backtick-ion-literals-rejected-by-type, step task#14) and check the "under key" part is the root-anchored key path.
7. Re-replay the four fixtures/steps above plus their clusters to confirm.
