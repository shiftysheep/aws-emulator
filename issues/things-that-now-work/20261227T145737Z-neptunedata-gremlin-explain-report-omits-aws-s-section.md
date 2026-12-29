Issue-Source: trace-sweep-divergence
Issue-Trace: neptunedata-query-languages-live-cluster-round-trip
Issue-Step: task#21
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: neptunedata-query-languages-live-cluster-round-trip
Issue-Shape-Id: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Key: neptunedata|ExecuteGremlinExplainQuery|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Trace-Services: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Commit: 4c968defae1b088c31cad64b56580ae5c6f9370a

# neptunedata Gremlin explain report omits AWS's section-terminating blank lines

> _Note: this issue was identified against the code base at commit `4c968defae1b088c31cad64b56580ae5c6f9370a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteGremlinExplainQuery

## Description
ExecuteGremlinExplainQuery answers HTTP 200 with the right status and the right report structure, but the text blob it serves is not byte-identical to the one Neptune serves: the emulator's renderer terminates two of the report's sections with fewer blank lines than Neptune does. The operation's whole response IS that blob (Smithy: ExecuteGremlinExplainQuery output member `output` -> ReportAsText, @httpPayload, @mediaType "text/plain"; POST /gremlin/explain, success 200), so every byte of it is the response contract. Two independent causes, both in the shared plan/report renderer.

Cause 1 of 2 - a plan section whose plan left no steps behind drops its "not converted" trailer line, losing one blank line (fixture neptunedata-query-languages-live-cluster-round-trip, step task#21).
AWS: recorded behavior only - the model describes `output` solely as "A text blob containing the Gremlin explain result". The recording shows Neptune terminating EVERY plan section the same way: the plan body's closing `]` line, then the `+ not converted into Neptune steps: <steps>` trailer, then the blank line that separates the section from the next heading. Where nothing was left to the step iterators, the trailer position is still occupied by an EMPTY line, so the recorded `Optimized Traversal` section closes with `]` followed by TWO blank lines before the `Predicates` heading, while the `Converted Traversal` section - which did leave `CountGlobalStep,` behind - closes with the populated trailer and ONE blank line. The fixed text is the banner, the headings and their `=` underlines, the `Neptune steps:`/`[`/`]` framing and the `+ not converted into Neptune steps:` label; the variable parts are the query string, the printed steps, the pattern nodes and the names in the trailer, all taken from the submitted traversal.
Emulator: emits only ONE blank line between the optimized plan's `]` and `Predicates`, because the trailer line is written only when some step was left behind - so a section that converted everything is terminated one line shorter than the same section with a trailer.
Why: the report is consumed as text. A client that splits the report into blank-line-delimited blocks (the layout Neptune's own report is built for - each header line is its own block) gets a different block partition from the emulator than from Neptune, so the `Optimized Traversal` block and the `Predicates` block run together or shift by one, and any byte-for-byte or line-offset comparison of a recorded explain against a live one fails.
Fix: the explain/plan serializer - the plan-section writer in the Gremlin report renderer must always write the trailer position for a plan section, empty when no step was left behind, so a section's termination does not depend on whether anything was left to the step iterators.
Traces: neptunedata-query-languages-live-cluster-round-trip#task#21.

Cause 2 of 2 - the report does not end with the blank line that terminates its last section (same fixture neptunedata-query-languages-live-cluster-round-trip, step task#21).
AWS: recorded behavior only - the recorded blob ends `# of predicates: <n>` followed by a trailing newline AND one further empty line, i.e. the final `Predicates` section is terminated by the same blank line that terminates every earlier section. Fixed text: `Predicates`, its `==========` underline and `# of predicates: `; the variable part is the count of distinct predicates held by the graph being queried.
Emulator: ends the blob at `# of predicates: <n>` with a single trailing newline and no terminating blank line, so the response body is one byte/one line short of the recorded one.
Why: the response differs in length and in its final line from the real service, so a client that compares the blob, hashes it, or reads it as a sequence of blank-line-delimited sections sees a last section that is not terminated like the others.
Fix: the explain report serializer - terminate the final section like the rest instead of returning the string at the last content line.
Traces: neptunedata-query-languages-live-cluster-round-trip#task#21.

Not part of this issue: the `Explain Time:` header differs between the recording and the replay only because it is the per-run clock reading of the instant the explain ran, which is correct behavior and is excluded from both causes above. The two open neptunedata issues (20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused and 20261224T205031Z-neptunedata-four-cluster-backed-data-plane-checks-never) concern data-plane calls that never reach the service at all and do not cover this report-formatting defect.

## Evidence
Replay cluster: service=neptunedata | ExecuteGremlinExplainQuery | status=200->200 | keys=$ | verdict=mismatch | detail "$: value_mismatch". Expected and actual status both 200; the divergence is entirely in the `output` text/plain payload.

Expected (recorded Neptune), tail of the blob:
...
    NeptuneCountGlobalStep {
        JoinGroupNode {
            PatternNode[VL(?1, <~label>, ?2=<sim2real_probe_neptunedata_cabf95a6>, <~>) . project ?1 .]
        }, {path=[Vertex(?1):GraphStep], maxVarId=3}
    }
]
<blank>
<blank>
Predicates
==========
# of predicates: 2
<blank>   <- blob ends here

Actual (emulator) for the same tail: `]` is followed by ONE blank line before `Predicates`, and the blob ends immediately after `# of predicates: <n>` with no terminating blank line.

Source of the two causes in the checkout: services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/state/gremlin_plan/report.rs - `write_plan` (lines 157-180) writes the `+ not converted into Neptune steps:` line only when `not_converted(...)` is non-empty, which for the optimized plan of a terminal count is empty (lines 207-213), so that line is omitted entirely; and `gremlin_explain_report` (lines 125-127) ends at `writeln!(report, "# of predicates: {}", context.predicate_count)` with no following blank line, while every earlier section is followed by one (lines 94, 106, 113, 115, 119, 123). The two header lines, both plan sections and the `Converted Traversal` trailer all match the recording byte for byte.

## Steps to Reproduce
1. Replay fixture neptunedata-query-languages-live-cluster-round-trip against the emulator and stop at step task#21.
2. That step POSTs /gremlin/explain with gremlin=g.V().hasLabel('<label>').count() against the provisioned cluster's data plane, after the preceding steps have populated the graph.
3. Capture the HTTP 200 response body (text/plain) and compare it byte for byte with the recorded body, ignoring the `Explain Time:` line (a per-run clock reading).
4. Observe two differences: between the optimized plan's closing `]` and the `Predicates` heading the emulator emits one blank line where the recording has two; and the emulator's body ends at `# of predicates: <n>` where the recording has one further empty line.
