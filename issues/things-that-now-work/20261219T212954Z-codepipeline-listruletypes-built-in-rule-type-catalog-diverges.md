Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-catalog-list-rule-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-catalog-list-rule-types codepipeline-webhook-and-tagging-error-surface
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListRuleTypes|2xx->2xx|$.ruleTypes[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: b93af200e0244328ce817ff8fa7dbabf63365c12

# codepipeline ListRuleTypes built-in rule-type catalog diverges from AWS

> _Note: this issue was identified against the code base at commit `b93af200e0244328ce817ff8fa7dbabf63365c12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRuleTypes

## Description
ListRuleTypes serves the service-owned built-in rule-type catalog, and the emulator's hard-coded catalog entries do not match the entries AWS returns. Two distinct causes, both in the ListRuleTypes catalog data.

Cause 1 of 2: the built-in RuleType entries for the AWS-owned rule providers are served with re-worded console URL templates, re-worded/incomplete ruleConfigurationProperties and wrong inputArtifactDetails.
AWS: ListRuleTypes returns, with no filter, the full service-owned catalog of AWS-owned rule types; each RuleType carries the fixed id (category/owner/provider/version), the provider's own settings URL templates, its full ruleConfigurationProperties list and its inputArtifactDetails. Smithy: ListRuleTypes.ruleTypes -> RuleTypeList of RuleType; RuleType.id required (RuleTypeId), RuleType.inputArtifactDetails required (ArtifactDetails{minimumCount,maximumCount}), RuleType.ruleConfigurationProperties @length 0..10 of RuleConfigurationProperty{name,required,key,secret,queryable,description}, RuleType.settings -> RuleTypeSettings{entityUrlTemplate,executionUrlTemplate,...}. The model does not enumerate the catalog's contents, so the catalog itself is recorded behavior only: the recording shows, for the AWS/CodeBuild Rule v1 entry, settings.entityUrlTemplate "{Console}/codebuild/home?region={Region}#/projects/{Config:ProjectName}/view" and executionUrlTemplate "{Console}/codebuild/home?region={Region}#/builds/{ExternalExecutionId}/view/new", inputArtifactDetails {minimumCount 1, maximumCount 5}, and eight ruleConfigurationProperties (ProjectName, EnvironmentVariables, EnvironmentExportedVariables, BuildspecOverride, PrimarySource, BatchEnabled, CombineArtifacts, ServiceRoleArnOverride) with the provider's own description strings. The URL templates are templates, not resolved URLs: the {Console}, {Region}, {Config:...} and {ExternalExecutionId} placeholders are fixed text AWS returns verbatim and the console substitutes.
Emulator: the same entry is served with settings.entityUrlTemplate "{Console}/codesuite/codebuild/projects/{Config:ProjectName}?region={Region}" and an executionUrlTemplate on the same re-worded "/codesuite/codebuild/projects/..." path, i.e. a different console path shape, and with re-worded configuration-property descriptions. Five catalog entries diverge in this one response ($.ruleTypes[1] through $.ruleTypes[5]).
Why: a client that reads the rule-type catalog to build a condition/rule declaration gets the wrong property names, descriptions and artifact bounds, so a declaration it composes from the catalog can be rejected at PutPipeline time, and a console-style client that substitutes into the returned template deep-links to a non-existent console path. The catalog is also what tooling validates user rule configuration against, so required/key/secret flags and the property set must match.
Fix: the ListRuleTypes handler's built-in rule-type catalog table (the static catalog data it serves), not the serializer.
Traces: codepipeline-catalog-list-rule-types#task#1.

Cause 2 of 2: the AWS/Commands Rule v1 built-in entry carries the wrong inputArtifactDetails.maximumCount and omits its settings member.
AWS: recorded behavior only - the recording shows the AWS-owned Commands Rule v1 entry as {id:{category Rule, owner AWS, provider Commands, version 1}, ruleConfigurationProperties: [], inputArtifactDetails:{minimumCount 0, maximumCount 10}, settings:{}}, i.e. an empty but present settings object and a maximumCount of 10. (Note ArtifactDetails.maximumCount is modelled @range 0..5, so this service-owned entry exceeds the modelled bound; the recording is the requirement here.)
Emulator: serves that entry as {id:..., ruleConfigurationProperties: [], inputArtifactDetails:{minimumCount 0, maximumCount 5}} - maximumCount clamped to 5 and the settings member absent entirely.
Why: a client that sizes a Commands rule's input artifacts from the catalog believes only five input artifacts are allowed and refuses a declaration AWS accepts, and a client that reads ruleTypes[i].settings unconditionally sees a missing member where AWS always returns an object.
Fix: the same ListRuleTypes built-in catalog table - the Commands entry's inputArtifactDetails bound and its (empty) settings member.
Traces: codepipeline-webhook-and-tagging-error-surface#task#2.

No open issue covers ListRuleTypes; the nearest ones (20261215T110052Z-codepipeline-listactiontypes-catalog-reopens-built-in-entries-served.md) cover the ListActionTypes catalog, which is a different catalog and a different handler.

## Evidence
Cause 1 - fixture codepipeline-catalog-list-rule-types, step task#1, ListRuleTypes, status 200 expected and 200 received; diverging keys $.ruleTypes[1], $.ruleTypes[2], $.ruleTypes[3], $.ruleTypes[4], $.ruleTypes[5].
  expected $.ruleTypes[1] = {'id': {'category': 'Rule', 'owner': 'AWS', 'provider': 'CodeBuild', 'version': '1'}, 'inputArtifactDetails': {'minimumCount': 1, 'maximumCount': 5}, 'ruleConfigurationProperties': [ProjectName(required=true), EnvironmentVariables, EnvironmentExportedVariables, BuildspecOverride, PrimarySource, BatchEnabled, CombineArtifacts, ServiceRoleArnOverride], 'settings': {'entityUrlTemplate': '{Console}/codebuild/home?region={Region}#/projects/{Config:ProjectName}/view', 'executionUrlTemplate': '{Console}/codebuild/home?region={Region}#/builds/{ExternalExecutionId}/view/new'}}
  actual   $.ruleTypes[1] settings = {'entityUrlTemplate': '{Console}/codesuite/codebuild/projects/{Config:ProjectName}?region={Region}', 'executionUrlTemplate': '{Console}/codesuite/codebuild/projects/{Config:ProjectName}/histor...'}
  Fixed text in the template that must be reproduced: the literal path and the {Console}/{Region}/{Config:ProjectName}/{ExternalExecutionId} placeholders. Variable parts: none - the catalog entry is service-owned and identical for every account and region.

Cause 2 - fixture codepipeline-webhook-and-tagging-error-surface, step task#2, ListRuleTypes, status 200 expected and 200 received; diverging key $.ruleTypes[3].
  expected {'id': {'category': 'Rule', 'owner': 'AWS', 'provider': 'Commands', 'version': '1'}, 'inputArtifactDetails': {'minimumCount': 0, 'maximumCount': 10}, 'ruleConfigurationProperties': [], 'settings': {}}
  actual   {'id': {'category': 'Rule', 'owner': 'AWS', 'provider': 'Commands', 'version': '1'}, 'ruleConfigurationProperties': [], 'inputArtifactDetails': {'minimumCount': 0, 'maximumCount': 5}}  (settings omitted, maximumCount 5)

Smithy consulted: ListRuleTypes (input ruleOwnerFilter -> RuleOwner enum, regionFilter @length 4..30; output ruleTypes required), RuleType, RuleTypeSettings, RuleConfigurationProperty, ArtifactDetails (minimumCount/maximumCount @range 0..5).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture codepipeline-catalog-list-rule-types, step task#1 - call ListRuleTypes with no filters and compare $.ruleTypes[1]..$.ruleTypes[5] against the recorded catalog; the CodeBuild entry's settings URL templates, its ruleConfigurationProperties descriptions and the neighbouring entries differ.
3. Cause 2: replay fixture codepipeline-webhook-and-tagging-error-surface, step task#2 - call ListRuleTypes and read the AWS/Commands Rule v1 entry; inputArtifactDetails.maximumCount comes back 5 instead of 10 and the settings member is absent instead of an empty object.
