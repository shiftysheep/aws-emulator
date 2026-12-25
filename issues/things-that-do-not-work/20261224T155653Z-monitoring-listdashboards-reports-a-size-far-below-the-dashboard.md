Issue-Source: trace-sweep-divergence
Issue-Trace: monitoring-dashboard-tags-and-not-found-boundary
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: monitoring-dashboard-tags-and-not-found-boundary
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 1de6b5de5af2315fb6b30878f96aba218db6c46c

# ListDashboards reports a Size far below the dashboard document CloudWatch stores

> _Note: this issue was identified against the code base at commit `1de6b5de5af2315fb6b30878f96aba218db6c46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
1 cause: the byte count ListDashboards reports for a dashboard is far smaller than the one AWS reports for the same dashboard body, because the emulator completes the stored document with only one defaulted member.

Cause 1 of 1: DashboardEntry.Size undercounts the stored dashboard document. AWS: Smithy (cloudwatch 2010-08-01) models DashboardEntry.Size as a long documented 'The size of the dashboard, in bytes.' That document is the dashboard the SERVICE holds — the submitted DashboardBody completed with the defaults CloudWatch fills in, at the top level and within each widget, per the Dashboard Body Structure and Syntax reference PutDashboardInput.DashboardBody points at — so for a compact submitted body the stored document is materially larger than the request text (in the recorded run, roughly three times the submitted body). Emulator: 200 with a Size that is the submitted body plus at most one added top-level member: the crate's completion adds only `"periodOverride":"auto"` (src/state/dashboard_document.rs:29 DEFAULTED_MEMBERS, :43-74 stored_dashboard_document / stored_dashboard_document_bytes), and ListDashboards reports that stored count verbatim (src/ops/list_dashboards.rs:215-219). The recorded step shows Size 130 where the recording reports 323 for the same dashboard. Why: Size is what a client uses to size a dashboard against the service's per-dashboard body limit and to inventory dashboard storage; a count that omits the defaults the service fills in understates every dashboard, so a client's own limit check and any diff between the listed size and the document GetDashboard returns disagree with AWS. Fix: the dashboard document completion in the CloudWatch crate's dashboard-document state — the set of members the service defaults (top level and per widget), which is what both PutDashboard's count and this listing's Size read; the listing itself reports the stored count correctly and needs no change. Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2.

## Evidence
Replay (simparity-wire-aws-v1), 1 cluster, status 200 -> 200.
ListDashboards, monitoring-dashboard-tags-and-not-found-boundary#task#2: $.DashboardEntries[0].Size value_mismatch — expected 323, got 130. Every other member of the entry (DashboardName, DashboardArn, LastModified) matches. The two numbers are that recording's body; the requirement is that Size equal the byte length of the document the service stores for the submitted body, defaults included, so a body of ~105 bytes is listed at the size of its completed document rather than at the body plus the single 25-byte 'periodOverride' default the emulator appends.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. PutDashboard with a compact DashboardBody containing a widget array (monitoring-dashboard-tags-and-not-found-boundary#task#1).
3. ListDashboards and read $.DashboardEntries[0].Size — it is the submitted body's length plus the one appended 'periodOverride' default (130 in the recorded run), against the 323 the recording reports for the same dashboard.
4. GetDashboard the same dashboard and compare the document it returns with the byte count the listing reported.
