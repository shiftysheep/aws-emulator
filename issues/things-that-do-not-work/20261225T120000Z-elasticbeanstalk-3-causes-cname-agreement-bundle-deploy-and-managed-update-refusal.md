Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail elasticbeanstalk.managed-platform-updates-without-update-level-rejected
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix|run#35|AssertionError|assert freed["FullyQualifiedCNAME"] == cname, (
Issue-Key: elasticbeanstalk.managed-platform-updates-without-update-level-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Related: 20261217T085457Z-elasticbeanstalk-7-net-new-causes-iam-resource-condition.md

# elasticbeanstalk: the causes of the 7-cause IAM/CNAME issue that its fix did not close — the published CNAME and the availability report still name two different things, a bundle deploy still never settles, and a managed-update configuration with no UpdateLevel is accepted

> _Filed by the fixer of `20261217T085457Z-elasticbeanstalk-7-net-new-causes-iam-resource-condition.md`, which closed that report's causes 1, 2, 6 and 7 (IAM resource and condition-key scoping, `CreatePlatformVersion`'s verdict, `UpdateLevel`'s `ValueOptions` order, and the scaling trigger's timing) and could not close the three below. They are carried here with their replay keys so the resolved report does not claim them._

## Operation
CheckDNSAvailability

## Description
THREE causes, all in the elasticbeanstalk emulator, each grounded in a behavioral check this replay still fails.

Cause 1 of 3: the value an environment PUBLISHES for its CNAME prefix and the value the availability report names for that prefix are two different kinds of thing, so no client can match them.
AWS: Smithy: `EnvironmentDescription$CNAME` is "the URL to the CNAME for this environment" (`DNSCname`, length 1..255) and `CheckDNSAvailability` answers `{Available, FullyQualifiedCNAME}` — "the fully qualified CNAME to reserve when CreateEnvironment is called with the provided prefix". Recorded behaviour: a client that reads an environment's `CNAME`, terminates the environment and then asks about the prefix is named the very hostname that environment held, so `FullyQualifiedCNAME` equals the terminated environment's `CNAME`; a `CreateEnvironment` reusing a prefix still in use is refused `InvalidParameterValue` naming that same hostname. All three reads are of ONE reservation.
Emulator: `EnvironmentDescription$CNAME` is the `host:port` of the socket this emulator answers that name's traffic on (`127.0.0.1:<port>`) while `CheckDNSAvailability$FullyQualifiedCNAME` is the DNS name the prefix forms (`<prefix>.<region>.elasticbeanstalk.com`), so the two never match — AssertionError "the released prefix must resolve to the hostname the environment held; CheckDNSAvailability named '<prefix>.us-west-2.elasticbeanstalk.com', the environment had '127.0.0.1:<port>'". The duplicate-prefix refusal does quote the published value, so the refusal and the description already agree.
Why: reading `CNAME` and matching it against `CheckDNSAvailability` (or against the duplicate-prefix refusal) is the published way to discover that a prefix is taken or freed; a client cannot do it, and a `host:port` is not a DNS name any resolver, certificate or `Host` header can carry.
Fix: the environment-naming component (`src/state/published_addresses.rs`): mint ONE value per `(Region, CNAME prefix)` and serve it from `Environment::published_cname`, from `CheckDNSAvailability$FullyQualifiedCNAME` and from the `DNS name (…) is not available.` refusal. The constraint that makes this a refactor rather than a one-line change: a client of this emulator must still be able to REACH the environment from what the API published, which is why `CNAME` carries an address of this machine today (see the open issues below) — so the dialable address has to move to where it belongs (the data-plane mapping behind `EndpointURL`/the plane's host resolution) in the same change. Open issues on the same ground, none of which carries this check's key: `20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md`, `20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md`, `20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md`.
Traces: elasticbeanstalk.eb-terminated-environment-stops-serving-and-frees-its-cname-prefix.

Cause 2 of 3: an environment deployed from a real source bundle never settles into a healthy, version-reporting state, and every check whose fixture needs one is killed at its budget.
AWS: recorded behaviour only — after a CloudFormation stack creates an application, an application version from an S3 source bundle and a single-instance environment, `DescribeApplicationVersions` reports that version, `DescribeEnvironments` reports the environment running its `VersionLabel`, and `DescribeEnvironmentHealth(AttributeNames=['All'])` reports `Status` `Ready` with `HealthStatus` `Ok` or `Info`, all well inside a client-sized budget.
Emulator: all four checks are killed at their 60 s budget with no assertion reached, including the two `DescribeInstancesHealth` checks whose own subject is a malformed request and an unknown environment — they never get past their fixture.
Why: the primary end-to-end use of the service — deploy my bundle and tell me the environment is healthy and running my version — never completes, and the refusals of unrelated operations cannot be observed at all because their fixtures hang.
Fix: the environment lifecycle/health convergence behind `CreateEnvironment` and `DescribeEnvironmentHealth`. Open issues that own this ground and carry the same four trace ids: `20261219T055257Z-elasticbeanstalk-a-cloudformation-deploy-of-an-s3-source.md`, `20261224T044135Z-elasticbeanstalk-a-plain-web-tier-environment-never-reaches.md`, `20261224T175318Z-elasticbeanstalk-a-plain-web-tier-environment-still-never-5f2472.md`.
Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active, elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic, elasticbeanstalk.describe-instances-health-malformed-request-rejected, elasticbeanstalk.describe-instances-health-unknown-environment-must-fail.

Cause 3 of 3: a configuration that enables managed platform updates without stating an `UpdateLevel` is accepted.
AWS: recorded behaviour only (the option reference's `aws:elasticbeanstalk:managedactions` / `aws:elasticbeanstalk:managedactions:platformupdate` namespaces): a `CreateConfigurationTemplate` that sets `ManagedActionsEnabled` `true` without an `UpdateLevel` is REFUSED.
Emulator: the call is accepted — AssertionError "the call was accepted: {'SolutionStackName': …, 'TemplateName': 'ma…'}" — and the template is stored.
Why: a client that relies on the service to refuse an incomplete managed-update configuration gets an environment whose maintenance window is enabled with no stated level.
Fix: the configuration-option co-requirement evaluation (`src/state/configuration_setting_validation.rs`, beside the Auto Scaling group's `MinSize`/`MaxSize` pair). NOTE for the fixer: this service currently treats an unset `UpdateLevel` as "held to neither level" (`src/state/managed_action_schedule.rs`), and nine existing suites launch environments with managed actions enabled and no level, so the refusal has to be introduced together with those fixtures — and the recorded refusal's own error code and message have to come out of the recording rather than be invented.
Traces: elasticbeanstalk.managed-platform-updates-without-update-level-rejected.

## Evidence
Cause 1: AssertionError "the released prefix must resolve to the hostname the environment held; CheckDNSAvailability named 'sim2real-eb-term-env-651d83ae8455.us-west-2.elasticbeanstalk.com', the environment had '127.0.0.1:38159'" (the prefix, the generated name and the port are per-run values; the requirement is that the two reads name ONE value).
Cause 2: "the check timed out: its process outlived its 60s budget and was killed", for all four checks.
Cause 3: AssertionError "the call was accepted: {…}" where the recording refuses the call.

## Steps to Reproduce
1. Boot the emulator and point AWS clients (elasticbeanstalk, s3, cloudformation) at it in us-west-2.
2. Cause 1: `eb.create_environment(..., CNAMEPrefix=p)`, wait `Ready`, read `CNAME`; `eb.terminate_environment`, wait terminated; `eb.check_dns_availability(CNAMEPrefix=p)` -> `FullyQualifiedCNAME` is not the value the environment published.
3. Cause 2: create a CloudFormation stack with an `AWS::ElasticBeanstalk::Application`, an `ApplicationVersion` from an S3 source bundle and a `SingleInstance` `Environment`; poll `eb.describe_environment_health(EnvironmentName=env, AttributeNames=['All'])` -> it never reports `Ready` with `Ok`/`Info`.
4. Cause 3: `eb.create_configuration_template(..., OptionSettings=[{'Namespace':'aws:elasticbeanstalk:managedactions','OptionName':'ManagedActionsEnabled','Value':'true'}, …])` with no `UpdateLevel` -> accepted.
5. Re-replay every check id in trace_ids.
