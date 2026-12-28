Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-configuration-template-lifecycle-and-validation
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-configuration-template-lifecycle-and-validation elasticbeanstalk-environment-create-option-setting-reflected
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*]
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*]
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].Value
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].Namespace
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource.Identifier
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource.Origin
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].ResourceName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].Namespace
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].OptionName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].ResourceName
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# DescribeConfigurationSettings returns the wrong option-setting set: API-supplied options missing and OptionSource misreported

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationSettings

## Description
This issue bundles 2 net-new causes, both in elasticbeanstalk DescribeConfigurationSettings. Both are 200 responses whose ConfigurationSettings body does not match what AWS returns: the emulator synthesizes an option-setting collection whose membership, per-option provenance and ordering are its own, rather than the platform's resolved option set.

NOTE ON EXISTING ISSUES: the open elasticbeanstalk issues cover environment data-plane/CNAME gaps, DeleteApplication refusal lifecycles, ComposeEnvironments, and the two replay-owned wording issues (20261217T001832Z-elasticbeanstalk-environment-not-found-is-reported-with-the-wrong.md and ...-list-member-length-validation-reports-only-the-violated.md). None of them covers the content of the DescribeConfigurationSettings option-setting lists, so both causes below are net-new.

--- Cause 1 of 2: the resolved option set for a configuration template is the wrong set of options, in the wrong order, with the wrong provenance ---
Fixture: elasticbeanstalk-configuration-template-lifecycle-and-validation, step task#6 (cluster also covers task#9).
AWS: DescribeConfigurationSettings returns ConfigurationSettings[0].OptionSettings, a list of ConfigurationOptionSetting (Smithy: ConfigurationSettingsDescription.OptionSettings -> ConfigurationOptionSettingsList; member ConfigurationOptionSetting{ResourceName, Namespace, OptionName, Value}). On the wire AWS additionally returns an OptionSettingDetails list that pairs each option with its provenance as an OptionSource structure {Identifier, Origin} — this member is NOT in the Smithy model, so it is recorded behavior only. The recorded response is the platform's fully resolved option set for the template's solution stack: every option the platform defines, each appearing exactly once, ordered by (Namespace, OptionName), and each carrying either an OptionSource structure (for options whose value came from the service/platform defaults, Origin=Service) or no source structure for options that are unset. Recorded examples of options AWS returns at the diverging positions: aws:elasticbeanstalk:environment/ServiceRole, aws:elasticbeanstalk:application/Application Healthcheck URL (OptionSource {Identifier: Service, Origin: Service}), aws:rds:dbinstance/HasCoupledDatabase, aws:elasticbeanstalk:healthreporting:system/EnhancedHealthAuthEnabled, aws:ec2:instances/SpotAllocationStrategy.
Emulator: at the same positions it returns an entirely different membership — e.g. aws:elasticbeanstalk:container:python/WSGIPath, aws:elasticbeanstalk:environment/ExternalExtensionsS3Bucket, .../ExternalExtensionsS3Key, .../LoadBalancerType — and it omits the options above altogether (the replay reports `missing` for OptionSettingDetails members 70, 77, 78, 79, 80, 94, 98, 103, 107, 108, 113, with a parallel set of mismatches across OptionSettings members 2, 8, 11, 19, 37-39, 44-47, 55, 56, 71, 80-82, 84, 88, 97, 107, 113, 115, 117). It also disagrees on the TYPE of OptionSource: it serializes an empty string where AWS serializes the {Identifier, Origin} structure, and a {Identifier: Service, Origin: Service} structure where AWS serializes nothing.
Why: a client that reads a template's configuration to diff it, to re-apply it with UpdateConfigurationTemplate/CreateEnvironment, or to decide whether an option is service-defaulted or explicitly set, sees options that do not exist in that answer and misses the ones that do. Tooling that keys off (Namespace, OptionName) silently drops settings, and anything that inspects OptionSource to tell a defaulted option from a set one gets a value of the wrong JSON/XML type.
Fix: the DescribeConfigurationSettings handler and the option-catalog/state that backs it — the resolved option set for a solution stack must be the platform's full option catalog, deduplicated and ordered by (Namespace, OptionName), and the serializer must emit OptionSource as the {Identifier, Origin} structure exactly for the options that have a source and omit it otherwise, never as an empty string.
Traces: elasticbeanstalk-configuration-template-lifecycle-and-validation#task#6, elasticbeanstalk-configuration-template-lifecycle-and-validation#task#9.

--- Cause 2 of 2: an option setting supplied through the API is not reflected back, and is not attributed to Origin=API ---
Fixture: elasticbeanstalk-environment-create-option-setting-reflected, step task#5.
AWS: an option setting passed in CreateEnvironment/UpdateEnvironment's OptionSettings is stored on the environment and reappears in DescribeConfigurationSettings with the Namespace and OptionName the request supplied, its requested Value, and an OptionSource of {Identifier: API, Origin: API} — Origin=API is how AWS marks an option whose value came from an API call rather than a platform default (recorded behavior only; OptionSource is not modeled). In the recording, the API-supplied option appears at OptionSettingDetails member[1] as aws:elasticbeanstalk:application:environment / SPRING_PROFILES_ACTIVE with OptionSource {Identifier: API, Origin: API}, followed by aws:elasticbeanstalk:container:python/NumThreads and .../StaticFiles in (Namespace, OptionName) order.
Emulator: member[1] is instead aws:cloudformation:template:parameter / StaticFiles with OptionSource serialized as an empty string; member[2] is aws:cloudformation:template:parameter / EnvironmentVariables; member[3] is .../AppSource with OptionSource {Identifier: Service, Origin: Service} where AWS emits none. The option the request set under aws:elasticbeanstalk:application:environment is not present at all, and no entry anywhere carries Origin=API.
Why: the round-trip a client depends on is broken — after setting an environment variable or any other option at CreateEnvironment, reading the configuration back does not show it, so a client cannot confirm the setting took effect, cannot diff desired against actual configuration, and cannot distinguish its own API-set overrides from platform defaults (nothing is ever attributed to API).
Fix: the CreateEnvironment/UpdateEnvironment option-setting state (request-supplied OptionSettings must be persisted on the environment and merged over the platform defaults) plus the DescribeConfigurationSettings serializer, which must attribute those merged entries OptionSource {Identifier: API, Origin: API} and place them in the resolved list in (Namespace, OptionName) order.
Traces: elasticbeanstalk-environment-create-option-setting-reflected#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (82 fixtures, 527 steps, 509 passed, 18 mismatched, score 96.6%); emulator up (/__admin/health 200).

Cause 1 — fixture elasticbeanstalk-configuration-template-lifecycle-and-validation, step task#6, DescribeConfigurationSettings, expected_status 200 / actual_status 200, verdict mismatch, affected_count 2:
  $...ConfigurationSettings.member.OptionSettingDetails.member[70]: missing (expected {'OptionSource': '', 'Namespace': 'aws:elasticbeanstalk:environment', 'OptionName': 'ServiceRole'}, got {'Namespace': 'aws:elasticbeanstalk:container:python', 'OptionName': 'WSGIPath', 'OptionSource': {'Identifier': 'Service', 'Origin': 'Service'}})
  $...OptionSettingDetails.member[77]: missing (expected {'OptionSource': {'Identifier': 'Service', 'Origin': 'Service'}, 'Namespace': 'aws:elasticbeanstalk:application', 'OptionName': 'Application Healthcheck URL'}, got {'Namespace': 'aws:elasticbeanstalk:environment', 'OptionName': 'ExternalExtensionsS3Bucket', 'OptionSource': ''})
  $...OptionSettingDetails.member[78]: missing (expected {... 'Namespace': 'aws:rds:dbinstance', 'OptionName': 'HasCoupledDatabase'}, got {... 'OptionName': 'ExternalExtensionsS3Key' ...})
  $...OptionSettingDetails.member[79]: missing (expected {... 'aws:elasticbeanstalk:healthreporting:system', 'EnhancedHealthAuthEnabled'}, got {... 'LoadBalancerType' ...})
  $...OptionSettingDetails.member[80]: missing (expected {'OptionSource': '', 'Namespace': 'aws:ec2:instances', 'OptionName': 'SpotAllocationStrategy'}, got ...)
  divergence_key keys also list OptionSettingDetails members 94, 98, 103, 107, 108, 113 and OptionSettings members 2, 8, 11, 19, 37, 38, 39, 44, 45, 46, 47, 55, 56, 71.Value, 80.Value, 81, 82, 84, 88, 97.Value, 107, 113, 115.Value, 117.

Cause 2 — fixture elasticbeanstalk-environment-create-option-setting-reflected, step task#5, DescribeConfigurationSettings, expected_status 200 / actual_status 200, verdict mismatch, affected_count 1:
  $...OptionSettingDetails.member[1].OptionSource: type_mismatch (expected {'Identifier': 'API', 'Origin': 'API'}, got '')
  $...OptionSettingDetails.member[1].Namespace: value_mismatch (expected 'aws:elasticbeanstalk:application:environment', got 'aws:cloudformation:template:parameter')
  $...OptionSettingDetails.member[1].OptionName: value_mismatch (expected 'SPRING_PROFILES_ACTIVE', got 'StaticFiles')
  $...OptionSettingDetails.member[2].Namespace: value_mismatch (expected 'aws:elasticbeanstalk:container:python', got 'aws:cloudformation:template:parameter')
  $...OptionSettingDetails.member[2].OptionName: value_mismatch (expected 'NumThreads', got 'EnvironmentVariables')
  $...OptionSettingDetails.member[3].OptionSource: type_mismatch (expected '', got {'Identifier': 'Service', 'Origin': 'Service'})
  $...OptionSettingDetails.member[3].OptionName: value_mismatch (expected 'StaticFiles', got 'AppSource')
  $...OptionSettingDetails.member[4].Namespace: value_mismatch (expected 'aws:elasticbeanstalk:container:python', got 'aws:cloudformation:template:parameter')

Model reference: Smithy ConfigurationSettingsDescription.OptionSettings -> ConfigurationOptionSettingsList of ConfigurationOptionSetting{ResourceName, Namespace, OptionName, Value}; DescribeConfigurationSettings input {ApplicationName (required, length 1-100), TemplateName (1-100), EnvironmentName (4-40)} -> ConfigurationSettingsDescriptions. OptionSettingDetails and OptionSource are NOT in the model — recorded behavior only.

## Steps to Reproduce
Cause 1:
1. Replay fixture elasticbeanstalk-configuration-template-lifecycle-and-validation against the emulator (replay_wire_corpus).
2. At step task#6 (CreateApplication -> CreateConfigurationTemplate -> DescribeConfigurationSettings with ApplicationName + TemplateName), compare ConfigurationSettings[0].OptionSettings and OptionSettingDetails against the recording.
3. Observe the emulator's list has a different membership and ordering (e.g. aws:elasticbeanstalk:environment/ExternalExtensionsS3Bucket present where AWS returns aws:elasticbeanstalk:application/Application Healthcheck URL) and omits options such as ServiceRole, HasCoupledDatabase, EnhancedHealthAuthEnabled and SpotAllocationStrategy; OptionSource is an empty string where AWS sends {Identifier, Origin} and vice versa. Step task#9 shows the same divergence.

Cause 2:
1. Replay fixture elasticbeanstalk-environment-create-option-setting-reflected.
2. At step task#5, CreateEnvironment has supplied an OptionSettings entry (Namespace aws:elasticbeanstalk:application:environment, OptionName SPRING_PROFILES_ACTIVE); call DescribeConfigurationSettings for that environment.
3. Observe the supplied option is absent from OptionSettings/OptionSettingDetails, no entry carries OptionSource {Identifier: API, Origin: API}, and the leading entries are aws:cloudformation:template:parameter options instead of the platform's (Namespace, OptionName)-ordered resolved set.
