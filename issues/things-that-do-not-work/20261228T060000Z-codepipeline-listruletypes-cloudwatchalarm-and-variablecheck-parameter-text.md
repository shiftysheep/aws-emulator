Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-catalog-list-rule-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-catalog-list-rule-types
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListRuleTypes|2xx->2xx|$.ruleTypes[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709

# codepipeline ListRuleTypes publishes field display text for the CloudWatchAlarm and VariableCheck rule parameters

## Operation
ListRuleTypes

## Description
ListRuleTypes answers HTTP 200 and publishes the catalog's own six entries, but two of them still
report, for every one of their configuration parameters, the parameter's NAME READ AS WORDS instead
of the text the catalog publishes: `$.ruleTypes[2]` (Rule/AWS/CloudWatchAlarm v1) serves AlarmName
'Alarm Name', WaitTime 'Wait Time' and TreatMissingData 'Treat Missing Data', and `$.ruleTypes[5]`
(Rule/AWS/VariableCheck v1) serves Variable 'Variable', Value 'Value' and Operator 'Operator'.

This is the remainder of 20261225T050638Z-codepipeline-listruletypes-publishes-field-display-text-instead-of.md.
That issue's rule — `RuleConfigurationProperty$description` carries the CATALOG's own text for that
one parameter, the explanation its provider documents where it documents one and the field's label
alone only where the provider documents nothing beyond the label, never a string composed in the
emulator from the parameter's name — is now stated by the catalog module and applied to the entry
whose published text the report carried: `$.ruleTypes[1]` (Rule/AWS/CodeBuild v1) matches the
recording element for element, where it previously diverged on four descriptions. `$.ruleTypes[0]`
(LambdaInvoke), `$.ruleTypes[3]` (Commands) and `$.ruleTypes[4]` (DeploymentWindow) match.

What is left is DATA, not logic: the six strings the catalog publishes for those two entries'
parameters. They are fixed text of a service-owned catalog (a rule type is identical in every
account and Region, so nothing in them comes from the request or from state), they are stated by no
part of the Smithy model — `RuleConfigurationProperty$description` is documented only as "[t]he
description of the action configuration property that is displayed to users" — and no page this
repository can read states them either. They are recorded behavior only, and the recording of
codepipeline-catalog-list-rule-types#task#1 withholds its values ("recorded values withheld"), so
the strings could not be read while fixing the issue above. They were deliberately NOT guessed: a
sentence composed in the emulator is the same defect in a longer form, a string the catalog never
published, and one review of such a guess rejected it on exactly that ground.

Fix: read the six published strings off the recording of codepipeline-catalog-list-rule-types#task#1
(`$.ruleTypes[2].ruleConfigurationProperties[*].description` and
`$.ruleTypes[5].ruleConfigurationProperties[*].description`) and put them in the two rows of the
catalog table, replacing the field labels that stand there now. Nothing else about either entry
diverges: the ids, the empty `settings`, `inputArtifactDetails` {0,0}, the parameter names, their
order and their required/key/secret/queryable flags all match the recording already.

Source: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state/rule_type_catalog.rs
(the `CloudWatchAlarm` and `VariableCheck` entries of `BUILT_IN_RULE_TYPES`, and the module note
recording that those rows stand with text the published catalog does not report for them).

## Evidence
Replay of codepipeline-catalog-list-rule-types#task#1 against the emulator built from the branch
that fixed the CodeBuild entry: verdict mismatch, expected status 200 / actual status 200,
"differs at $.ruleTypes[2],$.ruleTypes[5]; recorded values withheld" — down from
"$.ruleTypes[1],$.ruleTypes[2],$.ruleTypes[5]" before that fix.

Two hypotheses about those two entries were tested against the replay and are ruled out: publishing
no `description` member at all for the variable check's parameters, and publishing sentences
composed in the emulator for the alarm's. Both still diverge, so the catalog does publish a
description for those parameters and it is neither the field label nor any wording this repository
has composed.

Tests pinning what IS established:
services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/rule_type_parameter_text.rs
holds every other published parameter to the rule and holds these six to the modelled
`@length(1..160)` and to being identical under every read, so a change that makes them
request-dependent fails; it asserts no text for them, which is what this issue is to supply.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Issue an unfiltered ListRuleTypes (POST / with X-Amz-Target CodePipeline_20150709.ListRuleTypes
   and an empty body). The call answers HTTP 200, so diff the JSON body rather than the status.
3. Read `$.ruleTypes[2].ruleConfigurationProperties` and
   `$.ruleTypes[5].ruleConfigurationProperties`: every description is its parameter's name read as
   words.
4. Diff both against the recorded step codepipeline-catalog-list-rule-types#task#1 and take the six
   published strings from it.
5. Confirm the fix by re-replaying that step: all six `ruleTypes` entries must match element for
   element.
