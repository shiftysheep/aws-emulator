Issue-Source: trace-sweep-divergence
Issue-Trace: elasticmapreduce-release-label-and-instance-type-catalog
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticmapreduce-release-label-and-instance-type-catalog emr-describe-persistent-app-ui-id-length-limit emr-list-notebook-executions-id-control-character emr-security-configuration-name-length-bound emr-security-configuration-name-length-edge
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.AvailableOSReleases[*]
Issue-Key: elasticmapreduce|DescribePersistentAppUI|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ListNotebookExecutions|4xx->4xx|$.message
Issue-Key: elasticmapreduce|CreateSecurityConfiguration|4xx->2xx|$.Message
Issue-Key: elasticmapreduce|CreateSecurityConfiguration|4xx->2xx|$.__type
Issue-Key: elasticmapreduce|CreateSecurityConfiguration|4xx->2xx|status
Issue-Related: 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 818fb3512d3ae00163aff54e55947e54f2133505

# EMR DescribeReleaseLabel OS-release catalog, identifier echo in refusals, and the unenforced CreateSecurityConfiguration name bound (4 causes)

> _Note: this issue was identified against the code base at commit `818fb3512d3ae00163aff54e55947e54f2133505`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReleaseLabel

## Description
This issue bundles 4 NET-NEW root causes in the EMR crate (service token `elasticmapreduce`) found by replaying wire corpus simparity-wire-aws-v1. They share one shape of fault: the response the emulator composes for an EMR request is not the response AWS composes for it -- a catalog the handler serves from its own stale seed data, a refusal that echoes an identifier the request never sent, a refusal whose exception type and sentence are the generic framework ones instead of EMR's, and a request-value bound that is not enforced at all (400 answered as 200). The HTTP status, the error code/type and the error message are each requirements; every sentence below is given as fixed text plus variable parts taken from the request or from emulator state, never as one recording's literal values.

Related open issues that do NOT cover these: 20261217T001156Z-elasticmapreduce-emr-security-configuration-persistent-app-ui-and-release.md bundles the security-configuration / persistent-app-UI / release-catalog faults on OTHER steps (DescribeSecurityConfiguration, DeleteSecurityConfiguration, CreatePersistentAppUI, DescribeReleaseLabel `Applications`), and 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md bundles the generic-constraint-sentence refusals on other operations. Neither carries a replay key for any of the four steps below. The two issues about the `AvailableOSReleases` catalog (20261206T224338Z-... and 20261213T031357Z-...) are both RESOLVED, so neither covers Cause 1, which still reproduces.

Cause 1 of 4: DescribeReleaseLabel serves a stale, short AvailableOSReleases catalog for a release label.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeReleaseLabel(ReleaseLabel, NextToken, MaxResults @range 1..100) -> output {ReleaseLabel, Applications: SimplifiedApplicationList, NextToken, AvailableOSReleases: OSReleaseList of OSRelease{Label}}; errors InvalidRequestException (400), InternalServerException (500). The catalog content itself is recorded behavior only: for the requested release label AWS returns the Amazon Linux OS release labels available to that EMR release, newest first, as a dense descending list.
Emulator: for the same release label it returns a list whose entries from index 15 onward are all older labels than the recorded ones and whose membership is shifted -- every recorded label from the most recent generation is absent and the tail of the list is padded with releases a year or more older, so the list is both stale and shorter in its recent span.
Why: callers pick an `OsReleaseLabel` for RunJobFlow from this catalog; a client that selects the newest label the emulator advertises asks real EMR for an OS release that is no longer the newest (or asks the emulator for one real EMR would have offered and gets told it does not exist), so AMI/OS pinning logic built on this list resolves the wrong image generation.
Fix: the EMR crate's release-label catalog seed data and the DescribeReleaseLabel handler that projects `AvailableOSReleases` from it.
Traces: elasticmapreduce-release-label-and-instance-type-catalog#task#2.

Cause 2 of 4: DescribePersistentAppUI's refusal echoes a rewritten identifier instead of the value the request sent.
AWS: Smithy: DescribePersistentAppUI(PersistentAppUIId required, target XmlStringMaxLen256 @length 0..256 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$) -> InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400 whose `message` is `persistentAppUIId '<value>' is not valid.` -- fixed text `persistentAppUIId '` + the identifier EXACTLY AS SENT + `' is not valid.`
Emulator: the same sentence, but the echoed identifier is not the one sent: the handler replaces the id's prefix with its own persistent-app-UI prefix (`p-`) before interpolating it, so the request's identifier (here one carrying a `j-` cluster-id prefix) is reported back as a different string.
Why: the refusal is supposed to name the exact input that was rejected. A caller validating several identifiers, or matching the message back to the request it sent, is told a value it never submitted was invalid and cannot tell which input to correct.
Fix: DescribePersistentAppUI's validation-message renderer in the EMR crate -- interpolate the raw `PersistentAppUIId` from the request, with no prefix normalization.
Traces: emr-describe-persistent-app-ui-id-length-limit#task#1 (cluster also covers task#2).

Cause 3 of 4: ListNotebookExecutions refuses a control-character EditorId with the framework's exception type and constraint sentence instead of EMR's.
AWS: Smithy: ListNotebookExecutions(EditorId target XmlStringMaxLen256 @length 0..256 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$, Status, From, To, Marker, ExecutionEngineId) -> InvalidRequestException (400), InternalServerError (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `editorId '<value>' is not valid.` -- fixed text `editorId '` + the rejected editor id as sent + `' is not valid.`; EMR does NOT name the constraint or quote the regex here.
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `1 validation error detected: Value '<value>' at 'editorId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*`.
Why: a generated SDK dispatches on `__type`, so it takes the wrong error branch for this refusal, and any client matching the message text never matches; the emulator also leaks the model's regex into a message AWS keeps short.
Fix: ListNotebookExecutions' validation branch and the EMR error serializer -- raise the `ValidationException` type with EMR's `editorId '<value>' is not valid.` sentence on this path.
Traces: emr-list-notebook-executions-id-control-character#task#2.

Cause 4 of 4: CreateSecurityConfiguration accepts a Name past the security-configuration plane's 256-character bound and answers 200 where AWS refuses with 400.
AWS: Smithy: CreateSecurityConfiguration(Name required target XmlString @length 0..10280, SecurityConfiguration required) -> InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400 with `__type` = `InvalidRequestException` and `Message` = `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256` -- on this plane EMR applies an effective 256-char bound, narrower than the shape's 10280; fixed text is the sentence above with the rejected name echoed from the request and `name` as the member name.
Emulator: HTTP 200 with a normal CreateSecurityConfiguration output body and no error at all -- the configuration is created under a name real EMR would never accept.
Why: the create silently succeeds, so every later read, delete and ARN reference in the emulator works against a name AWS rejects; code relying on the 400 to surface a naming-policy violation proceeds, and the same program run against AWS fails at the create.
Fix: CreateSecurityConfiguration's input validation in the EMR crate -- enforce the 256-char bound on `Name` and raise `InvalidRequestException` with that message before any state is written.
Traces: emr-security-configuration-name-length-bound#task#1 (cluster also covers emr-security-configuration-name-length-edge#task#2).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, steps_total 856, steps_passed 791, steps_mismatched 63, steps_errored 2, score_pct 92.4, divergence_count 34). All four clusters below are net-new: empty `stub_path`, empty `owned_by`.

1. elasticmapreduce-release-label-and-instance-type-catalog#task#2 DescribeReleaseLabel, 200->200, divergence_key `service=elasticmapreduce|DescribeReleaseLabel|status=200->200|keys=$.AvailableOSReleases[15],...,$.AvailableOSReleases[45]` -- 18 diverging indices, e.g. `$.AvailableOSReleases[15]: missing (expected {'Label': '2.0.20250623.0'}, got {'Label': '2.0.20250414.0'})`, `$.AvailableOSReleases[19]: missing (expected {'Label': '2.0.20250428.0'}, got {'Label': '2.0.20241031.0'})`, `$.AvailableOSReleases[45]: missing (expected {'Label': '2.0.20240124.0'}, got {'Label': '2.0.20230808.0'})`. The individual label strings are the recording's catalog snapshot; the requirement is that the served list is the OS releases available to the requested EMR release, newest-first and dense.
2. emr-describe-persistent-app-ui-id-length-limit#task#1 DescribePersistentAppUI, 400->400, divergence_key `service=elasticmapreduce|DescribePersistentAppUI|status=400->400|keys=$.message`, affected_count 2 (task#1, task#2): `$.message: value_mismatch (expected "persistentAppUIId 'j-SIM2REALQQQ...Q' is not valid.", got "persistentAppUIId 'p-SIM2REALQQQ...Q' is not valid.")` -- the body of the identifier is identical; only the prefix differs, i.e. the emulator rewrote the request's prefix before echoing it.
3. emr-list-notebook-executions-id-control-character#task#2 ListNotebookExecutions, 400->400, divergence_key `service=elasticmapreduce|ListNotebookExecutions|status=400->400|keys=$.__type,$.message`: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "editorId 'e-KKKKKKKKKKKK\x01KKKKKKKKKKKK' is not valid.", got "1 validation error detected: Value 'e-KKKKKKKKKKKK\x01KKKKKKKKKKKK' at 'editorId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*")`. The editor id is the request's value; the requirement is the sentence form and the `ValidationException` type.
4. emr-security-configuration-name-length-bound#task#1 CreateSecurityConfiguration, expected 400 got 200, divergence_key `service=elasticmapreduce|CreateSecurityConfiguration|status=400->200|keys=$.Message,$.__type,status`, affected_count 2 (also emr-security-configuration-name-length-edge#task#2): `status: expected 400, got 200`, `$.__type: missing (expected 'InvalidRequestException', got None)`, `$.Message: missing (expected "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256", got None)`.

## Resolution

Causes 2, 3 and 4 no longer reproduce in this checkout, and each is pinned by a suite of the EMR
crate: the persistent-application-UI refusal quotes the id the request sent, under the prefix that
value itself carries (`tests/all/persistent_app_ui_id_class.rs`); the editor-id refusal is Amazon
EMR's own member-named sentence under the validation identity
(`tests/all/notebook_editor_id_shape.rs`, `tests/all/notebook_listing_filter_values.rs`); and the
security-configuration plane refuses a `Name` past the width it accepts, on the create as on the
read and the delete (`tests/all/security_configuration_name_width.rs`,
`src/service/narrower_lengths.rs`). Replaying the five recorded fixtures this report names reports
those three causes' keys as fixed.

Cause 1 is catalog data, and this change adds the releases of it the report's evidence names:
Amazon Linux 2 published `2.0.20250623.0` and `2.0.20250428.0` in the stretch between its 2025-07
and 2025-04 releases and `2.0.20240124.0` between its 2024-01-31 and 2024-01-09 ones, none of which
the generation's table in
`services/service-com-amazonaws-emr-elasticmapreduce/src/state/release_catalog.rs` held, so every
slot below each of them named a release built earlier than the one the service reports there. The
new suite `tests/all/amazon_linux_published_release_slots.rs` pins the rule those entries serve: a
release its generation published is offered once, in the slot the number of later-built offered
releases gives it.

What is NOT resolved, so a later reading of this record is not misled: the replayed step still
diverges. Its first divergence moved from `$.AvailableOSReleases[15]` to `[16]`, and the slots that
remain are recorded Amazon Linux release labels this emulator holds no published label for — the
rest of the 2025 Q1/Q2 stretch and a few of the 2024 autumn one. They are not derivable: the model
does not enumerate the catalog, so each one is a release-note label that has to be read from a
published source rather than guessed, and a guessed label would advertise an Amazon Linux release
that does not exist. This is a catalog-data gap, not a defect in the handler, the ordering or the
serializer, which all derive the answer from that table.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All four must pass before this issue is closed:
1. elasticmapreduce-release-label-and-instance-type-catalog#task#2 -- DescribeReleaseLabel for the fixture's release label; assert `AvailableOSReleases` matches the recorded catalog in membership and order (newest Amazon Linux releases first, no stale tail).
2. emr-describe-persistent-app-ui-id-length-limit#task#1 (and task#2) -- DescribePersistentAppUI with an over-long PersistentAppUIId; assert `message` == `persistentAppUIId '<the id exactly as sent>' is not valid.` with no prefix rewriting.
3. emr-list-notebook-executions-id-control-character#task#2 -- ListNotebookExecutions with an EditorId containing a control character; assert HTTP 400, `__type` == `ValidationException` and `message` == `editorId '<value as sent>' is not valid.` (no constraint/regex text).
4. emr-security-configuration-name-length-bound#task#1 (and emr-security-configuration-name-length-edge#task#2) -- CreateSecurityConfiguration with a Name longer than 256 characters; assert HTTP 400, `__type` == `InvalidRequestException` and `Message` == `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 256`, and that no security configuration is created.
