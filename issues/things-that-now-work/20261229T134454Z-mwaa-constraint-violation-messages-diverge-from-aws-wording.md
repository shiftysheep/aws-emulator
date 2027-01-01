Issue-Source: trace-sweep-divergence
Issue-Trace: mwaa-create-environment-count-members-below-minimum-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mwaa-create-environment-count-members-below-minimum-rejected mwaa-create-environment-enum-members-off-list-rejected mwaa-create-environment-maintenance-window-off-schedule-rejected mwaa-create-environment-pattern-members-rejected mwaa-create-environment-team-config-members-validated mwaa-create-environment-teams-map-size-and-name-grammar-rejected mwaa-update-environment-maintenance-window-off-half-hour-rejected mwaa-update-environment-member-constraints-checked-before-lookup mwaa-update-environment-worker-replacement-strategy-unlisted-rejected
Issue-Shape-Id: com.amazonaws.mwaa#AmazonMWAA
Issue-Key: mwaa|CreateEnvironment|4xx->4xx|$.message
Issue-Key: mwaa|UpdateEnvironment|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.mwaa#AmazonMWAA
Issue-Commit: d87306a18bc683ece37895db16ff8f84ba671883

# mwaa constraint-violation messages diverge from AWS wording: collection values rendered as a count, and an unanchored @pattern quoted without AWS's .* wrapping

> _Note: this issue was identified against the code base at commit `d87306a18bc683ece37895db16ff8f84ba671883`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Two net-new root causes in the mwaa emulator's shared constraint-violation message renderer, each to be closed separately. In BOTH causes the HTTP status (400), the error code (ValidationException), the member path and the bound/pattern target are correct; only the rendered message text diverges from the text AWS emits, so every one of the 22 diverging steps is a message-wording defect, not a control-flow one.

--- Cause 1 of 2: a collection @length violation renders a count instead of the offending collection (CreateEnvironment) ---
AWS: Smithy (services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json): CreateEnvironment.NetworkConfiguration is @required and targets NetworkConfiguration, whose SubnetIds member targets SubnetList with @length min 2 max 2 (members SubnetId, @length 1..1024, @pattern ^subnet-[a-zA-Z0-9\-._]+$); CreateEnvironment's modeled errors are ValidationException (client, httpError 400), InternalServerException (500) and ServiceUnavailableException (503). A constraint violation is answered with HTTP 400 / ValidationException and AWS's standard constraint sentence: "<n> validation error detected: Value '<rendered value>' at '<member path>' failed to satisfy constraint: Member must have length greater than or equal to <bound>". The decisive part is the Value '...' slot: AWS renders the OFFENDING VALUE itself, a list in its Java toString form '[<element>, <element>, ...]' (an empty list as '[]'). Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length greater than or equal to " (and the "less than or equal to" form for a maximum). Variable parts, all taken from the request and the model: the rendered collection, the lowerCamel member path ("networkConfiguration.subnetIds"), and the bound (2).
Emulator: substitutes a count summary for the value — it emits "Value '1 items' at 'networkConfiguration.subnetIds'" where AWS emits "Value '[<the one subnet id sent>]' at 'networkConfiguration.subnetIds'" — so the rejected collection is never shown. This cluster covers 19 CreateEnvironment steps (the representative plus 18 affected) across the count-members, enum-members, pattern-members, maintenance-window, team-config and teams-map CreateEnvironment fixtures: all answer the right status and code and diverge only in $.message.
Why: a client (or an operator reading the error) cannot see which entries were sent, and anything that parses the Value '...' slot to echo the rejected input back to its own caller gets a count instead of the data. It is also internally inconsistent: a scalar violation renders the value, a collection violation does not.
Fix: the shared constraint-violation message renderer used by the mwaa CreateEnvironment handler's input validation — render list and map values structurally instead of emitting "<n> items"/"<n> entries".
Traces: mwaa-create-environment-count-members-below-minimum-rejected#task#5 (representative), plus the cluster's other members including mwaa-create-environment-enum-members-off-list-rejected#task#1..3, mwaa-create-environment-pattern-members-rejected#task#1..3, mwaa-create-environment-team-config-members-validated#task#1/#task#4/#task#5 and mwaa-create-environment-teams-map-size-and-name-grammar-rejected#task#1..5.

--- Cause 2 of 2: an unanchored @pattern is quoted raw instead of in AWS's full-match form (UpdateEnvironment) ---
AWS: Smithy: UpdateEnvironment.WeeklyMaintenanceWindowStart targets WeeklyMaintenanceWindowStart, a string with @length 1..9 and the UNANCHORED @pattern (MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30); error ValidationException (client, httpError 400). A value that does not satisfy it is refused with HTTP 400 / ValidationException and the message "1 validation error detected: Value '<the value sent>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". AWS quotes the pattern in its FULL-MATCH form: because the model pattern is a partial match, AWS wraps it with ".*" on both sides, quoting ".*(MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30).*" (the mirror of how it strips the ^ and $ anchors from an anchored pattern such as S3BucketArn's). Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the quoted full-match pattern itself; the only variable parts are the value copied from the request and the lowerCamel member path ("weeklyMaintenanceWindowStart").
Emulator: re-emits the model's raw @pattern with no wrapping — "(MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30)" — so the quoted regex is one AWS never emits. This cluster covers 5 UpdateEnvironment steps (the representative plus 4 affected), including the worker-replacement-strategy and member-constraints-before-lookup fixtures.
Why: the refusal message is a client-visible contract; anything that matches the text, snapshots it, or surfaces the quoted pattern to a user to explain the formatting rule sees a regex AWS never produces, and a test or support tool comparing against AWS's text fails on it. A client that compiles the quoted regex and applies it with full-match semantics also accepts values AWS's own rendering would reject.
Fix: the pattern-constraint message renderer used by the mwaa UpdateEnvironment handler's input validation — reproduce AWS's full-match rendering of the model @pattern (wrap an unanchored pattern in .*, strip the anchors from an anchored one) rather than quoting the raw model pattern.
Traces: mwaa-update-environment-maintenance-window-off-half-hour-rejected#task#2 (representative), plus mwaa-update-environment-maintenance-window-off-half-hour-rejected#task#3, mwaa-update-environment-member-constraints-checked-before-lookup#task#1 and mwaa-update-environment-worker-replacement-strategy-unlisted-rejected#task#2.

Related open issues, neither of which owns these wire replay keys (the replay reports owned_by: [] for both clusters): "mwaa: constraint-violation messages summarise collections as \"<n> items\"/\"<n> entries\"..." (20261229T121359Z-mwaa-constraint-violation-messages-summarise-collections-as-n.md) describes the same family as Cause 1 but is grounded in behavioral checks on Teams, not on networkConfiguration.subnetIds; and "mwaa UpdateEnvironment: the pattern-constraint message renders the S3 bucket ARN regex with (-[a-z]+)? instead of AWS's (-[a-z]+)*" (20261229T121359Z-mwaa-s3-mwaa-updateenvironment-the-pattern-constraint-message-renders-the.md) covers a different defect in the same renderer (the quantifier inside an anchored ARN pattern), not the missing .* wrapping of an unanchored pattern.

## Evidence
Cause 1 — CreateEnvironment with NetworkConfiguration.SubnetIds holding a single subnet id (fixture mwaa-create-environment-count-members-below-minimum-rejected, step task#5). Expected status 400, actual status 400; expected error code ValidationException, actual ValidationException. Sole divergence at $.message:
  expected: "1 validation error detected: Value '[subnet-0a1b2c3d4e5f60718]' at 'networkConfiguration.subnetIds' failed to satisfy constraint: Member must have length greater than or equal to 2"
  actual:   "1 validation error detected: Value '1 items' at 'networkConfiguration.subnetIds' failed to satisfy constraint: Member must have length greater than or equal to 2"
Fixed text of this message class: "1 validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must have length greater than or equal to ". Variable parts: the rendered list (the subnet id shown is the one THAT recording sent — the requirement is that the slot holds the rendered collection, not a count), the member path "networkConfiguration.subnetIds", and the bound 2 from SubnetList's @length. 18 further steps in the same cluster (affected_count 18) diverge identically on $.message with matching status and code.

Cause 2 — UpdateEnvironment with WeeklyMaintenanceWindowStart="SUN:23:45" (fixture mwaa-update-environment-maintenance-window-off-half-hour-rejected, step task#2). Expected status 400, actual status 400; code ValidationException in both. Sole divergence at $.message:
  expected: "1 validation error detected: Value 'SUN:23:45' at 'weeklyMaintenanceWindowStart' failed to satisfy constraint: Member must satisfy regular expression pattern: .*(MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30).*"
  actual:   "1 validation error detected: Value 'SUN:23:45' at 'weeklyMaintenanceWindowStart' failed to satisfy constraint: Member must satisfy regular expression pattern: (MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30)"
The sole difference is the missing ".*" prefix and suffix on the quoted pattern. Fixed text: the whole sentence including the quoted full-match pattern; the only value taken from the request is 'SUN:23:45' in the Value slot and the member path. 4 further steps in the same cluster (affected_count 4) diverge identically.

## Steps to Reproduce
Cause 1:
  Replay fixture mwaa-create-environment-count-members-below-minimum-rejected, step task#5 — a CreateEnvironment whose NetworkConfiguration.SubnetIds carries one subnet id instead of two. Assert HTTP 400 / ValidationException (already correct) AND that the Value '...' slot of Error.Message holds the rendered list '[<the subnet id sent>]', not "1 items". Repeat for the cluster's other members (the enum-members, pattern-members, team-config-members and teams-map CreateEnvironment fixtures), where the same slot must hold the rendered collection.
  Legal neighbour that must keep working: the same request with exactly two subnet ids passes validation.
Cause 2:
  Replay fixture mwaa-update-environment-maintenance-window-off-half-hour-rejected, step task#2 — UpdateEnvironment with WeeklyMaintenanceWindowStart="SUN:23:45". Assert HTTP 400 / ValidationException (already correct) AND that the quoted pattern in Error.Message reads ".*(MON|TUE|WED|THU|FRI|SAT|SUN):([01]\d|2[0-3]):(00|30).*", i.e. the model's unanchored @pattern wrapped in .* on both sides. Repeat for task#3 of that fixture and for mwaa-update-environment-member-constraints-checked-before-lookup#task#1 and mwaa-update-environment-worker-replacement-strategy-unlisted-rejected#task#2.
  Legal neighbour: WeeklyMaintenanceWindowStart="SUN:23:30" passes validation and reaches the environment lookup.
Or re-replay the whole simparity-wire-aws-v1 mwaa corpus and confirm all 22 previously mismatched steps pass.

## Resolution

Both numbered causes are fixed, and so are three further causes the same `Issue-Key` covers that
surfaced only once they were: the enum value set was listed in the model's declaration order
rather than in the order AWS's own value table is walked; `NetworkConfiguration.SubnetIds` was
never resolved against the account's Amazon EC2 inventory, so a create whose subnets cannot be
verified was refused about a security group instead; and a map's KEYS were held to nothing, so a
key outside its key shape's declared set reached the handler. Six of the nine replayed fixtures
pass.

What remains under `mwaa|CreateEnvironment|4xx->4xx|$.message` is ONE cause, and it is the one the
open issue
`20261229T121359Z-mwaa-s3-mwaa-updateenvironment-the-pattern-constraint-message-renders-the.md`
owns (named in the "Related open issues" paragraph above as "a different defect in the same
renderer"): AWS advertises a DIFFERENT expression from the one this model's snapshot declares for
an ARN-shaped member — `(((arn:aws(-[a-z]+)*:kms:[a-z]{2}(-[a…` where the model writes
`(((arn:aws(-[a-z]+)?:kms:[a-z]{2}-[a…`. That report carries the recording the published
expression can be read off; this one does not, so the cause stays with it and that issue stays
open.
