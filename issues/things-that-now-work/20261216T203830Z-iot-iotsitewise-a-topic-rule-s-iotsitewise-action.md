Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot__iotsitewise.rule-sitewise-action-stores-payload-value-timestamp-and-quality iot__iotsitewise.rule-sitewise-action-topic-alias-routes-each-topic-to-its-own-property iot__iotsitewise.rule-sitewise-role-scoped-to-asset-hierarchy-path-drops-writes-outside-it
Issue-Key: iot__iotsitewise.rule-sitewise-action-stores-payload-value-timestamp-and-quality|run#32|Timeout|time.sleep(2.0)
Issue-Key: iot__iotsitewise.rule-sitewise-action-topic-alias-routes-each-topic-to-its-own-property|run#41|Timeout|time.sleep(2.0)
Issue-Key: iot__iotsitewise.rule-sitewise-role-scoped-to-asset-hierarchy-path-drops-writes-outside-it|deliver#31|Timeout|time.sleep(1.0)
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotdataplane#IotMoonrakerService com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: b8a141416efd2dfbe5066a53ab27fe0d8c5a13de

# iot + iotsitewise: a topic rule's iotSiteWise action never writes the published payload to the asset property, so every rule-action scenario stalls

> _Note: this issue was identified against the code base at commit `b8a141416efd2dfbe5066a53ab27fe0d8c5a13de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopicRule

## Description
Cause 1 of 1: the IoT rules engine's iotSiteWise action is inert — a message published to a topic a rule's SQL selects never reaches the asset property named by putAssetPropertyValueEntries.
AWS: an enabled topic rule whose SQL is SELECT * FROM '<topic>' and whose actions carry an iotSiteWise action with putAssetPropertyValueEntries (entryId/assetId/propertyId/propertyValues, with ${...} substitutions resolved against the message) assumes the action's roleArn and performs the equivalent of BatchPutAssetPropertyValue for each entry, so within seconds of a Publish the value, the timestamp (timeInSeconds + offsetInNanos) and the quality from the payload are readable through GetAssetPropertyValue and GetAssetPropertyValueHistory. Where the entry's propertyAlias/topic selects a different property per topic, each topic's reading lands on its own property; where the action's role is scoped to an asset hierarchy path, writes outside that path are dropped by the action while writes inside it land (recorded behavior; the model states only the action structure).
Emulator: nothing ever lands. All three checks publish up to six messages, poll GetAssetPropertyValue for 30 s after each one, and are killed at the 60 s check budget with no point ever readable on the property. CreateTopicRule, DescribeEndpoint(iot:Data-ATS) and Publish are all accepted; only the delivery into IoT SiteWise is missing.
Why: the whole ingestion path real fleets use — device publishes to MQTT, a rule fans the payload into SiteWise — produces no data. A client sees accepted rules and accepted publishes and an asset property that stays empty forever, with no error anywhere to explain it; neither the per-topic routing nor the role-scoping behavior that depends on the action firing can be observed at all.
Fix: the IoT rules-engine action dispatch (the iotSiteWise action handler) must, for each matching message, resolve the ${...} substitutions against the payload and apply the entries to IoT SiteWise's property store under the action's roleArn, dropping entries the role is not authorized for. Hypothesis: the action is parsed and stored by CreateTopicRule but has no executor, since the rule and the publish are both accepted without error.
Traces: iot__iotsitewise.rule-sitewise-action-stores-payload-value-timestamp-and-quality, iot__iotsitewise.rule-sitewise-action-topic-alias-routes-each-topic-to-its-own-property, iot__iotsitewise.rule-sitewise-role-scoped-to-asset-hierarchy-path-drops-writes-outside-it.

## Evidence
All three checks end with "Check timed out after 60.0s". Each one creates an asset model and asset (ACTIVE), creates an enabled topic rule with SQL SELECT * FROM '<topic>' and one iotSiteWise action whose putAssetPropertyValueEntries use ${entry}/${asset}/${prop}/${reading}/${sec}/${nanos}/${grade}, resolves the data endpoint via DescribeEndpoint(endpointType='iot:Data-ATS') and publishes JSON payloads to that topic. The first check publishes six messages, waiting up to 30 s after each for GetAssetPropertyValue to return a point ("none of N published readings reached the asset property"), and never gets one — the run is killed before that assertion fires. Expected, after a publish of {"reading": 100.375, "sec": <t>, "nanos": 250000000, "grade": "UNCERTAIN"}: GetAssetPropertyValue answers value {doubleValue: 100.375}, timestamp {timeInSeconds: <t>, offsetInNanos: 250000000}, quality 'UNCERTAIN', and GetAssetPropertyValueHistory over [<t>-1, <t>+1] holds exactly that point. The readings, topics and timestamps are per-run values; the requirement is that a published payload appears on the property.

## Steps to Reproduce
1. CreateRole trusted by iot.amazonaws.com with a policy allowing iotsitewise:BatchPutAssetPropertyValue on the asset.
2. CreateAssetModel with a DOUBLE measurement property, CreateAsset, wait for ACTIVE, note the property id.
3. CreateTopicRule(ruleName=<name>, topicRulePayload={sql: "SELECT * FROM 'sim2real/<x>/reading'", awsIotSqlVersion: '2016-03-23', ruleDisabled: false, actions: [{iotSiteWise: {roleArn: <role>, putAssetPropertyValueEntries: [{entryId: '${entry}', assetId: '${asset}', propertyId: '${prop}', propertyValues: [{value: {doubleValue: '${reading}'}, timestamp: {timeInSeconds: '${sec}', offsetInNanos: '${nanos}'}, quality: '${grade}'}]}]}}]}).
4. DescribeEndpoint(endpointType='iot:Data-ATS') and Publish a JSON payload supplying entry/asset/prop/reading/sec/nanos/grade to that topic.
5. Poll GetAssetPropertyValue(assetId, propertyId) — it never returns a propertyValue.
