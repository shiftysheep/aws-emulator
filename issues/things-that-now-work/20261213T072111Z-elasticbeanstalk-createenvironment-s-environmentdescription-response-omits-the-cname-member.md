Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected|_assert_cname_takes#44|AssertionError|assert isinstance(cname, str) and cname, f"{what}: expected a CNAME, got {cname!r}"
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 659c1fa17284a330d4c6a696e07db9c4c14beca1

# CreateEnvironment's EnvironmentDescription response omits the CNAME member when the request supplies a CNAMEPrefix

> _Note: this issue was identified against the code base at commit `659c1fa17284a330d4c6a696e07db9c4c14beca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
ONE root cause in the elasticbeanstalk emulator, grounded in a failing behavioral check of this replay that the suite marked neither ALREADY FILED nor OWNED. ONE cause must be closed before submitting.

Cause 1 of 1: CreateEnvironment accepts the create and returns an EnvironmentDescription that carries no CNAME member at all, even though the request named a CNAMEPrefix.

AWS: Smithy (com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService): CreateEnvironment input CreateEnvironmentMessage has member CNAMEPrefix -> DNSCnamePrefix (string, @length 4..63); its output shape is EnvironmentDescription, whose member CNAME targets DNSCname (string, @length 1..255) and is documented "The URL to the CNAME for this environment." CheckDNSAvailability's output member FullyQualifiedCNAME is documented as "The fully qualified CNAME to reserve when CreateEnvironment is called with the provided prefix" — i.e. the name CreateEnvironment is expected to mint and return for that prefix. Recorded behavior: a CreateEnvironment that is accepted returns, in the same response that carries EnvironmentName and Status='Launching', the environment's CNAME — the fully qualified name derived from the request's CNAMEPrefix (first dot-label = the requested prefix, second label = the region, then the service domain). The member is present in the synchronous create response, before the environment has reached Ready.

Emulator: the create is accepted and the response's EnvironmentName and Status are correct (Status='Launching'), but the response dict has no 'CNAME' key — the check reads ok.get("CNAME") and gets None, failing with "the accepted create must take the fresh prefix: expected a CNAME, got None". The environment name and prefix in the recorded run are per-run generated values; the requirement is that any accepted CreateEnvironment carrying a CNAMEPrefix returns a non-empty CNAME in its EnvironmentDescription output, built from that prefix. Note the emulator does populate CNAME on DescribeEnvironments (the same check read ready["CNAME"] successfully earlier), so the omission is specific to the CreateEnvironment response path; the FORM of the value DescribeEnvironments publishes is separately already filed as 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md (open, Cause 1) and that issue does NOT cover this missing-member defect.

Why: the create response is the only place a client learns the address of the environment it just launched without polling. A deploy pipeline that records ok['CNAME'] to configure DNS, a health check, or a Host header gets None/KeyError and cannot proceed; a client that asserts the environment took the prefix it asked for concludes the prefix was not honoured even though it was.

Fix: the CreateEnvironment handler must record the environment's CNAME from the request's CNAMEPrefix at create time and its EnvironmentDescription serializer must emit the CNAME member in the create response, using the same shared environment-address/CNAME helper that DescribeEnvironments reads, rather than leaving the member unset until the environment settles. Belongs in the elasticbeanstalk CreateEnvironment operation handler, the EnvironmentDescription serializer and the service's environment state module.

Traces: elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected (check line 422/442).

## Evidence
elasticbeanstalk.eb-create-environment-with-a-cname-prefix-already-in-use-rejected [mismatch]:
- Everything up to the final positive control passed: a live environment served its nonce over its published address; a second create reusing that live environment's CNAMEPrefix was correctly refused with Error.Code 'InvalidParameterValue' and the exact message "DNS name (<cname>) is not available."; CheckDNSAvailability(prefix) correctly reported Available=False; no environment was left behind; the live environment stayed Ready/Green and served byte-identical content.
- The positive control then re-issued the identical CreateEnvironment with an unused CNAMEPrefix. The emulator accepted it and returned EnvironmentName=<env_b> and Status='Launching' (both asserted and both correct), but the response carried no CNAME.
- Expected: a non-empty CNAME string in the CreateEnvironment response, formed from the request's CNAMEPrefix (first dot-label = prefix, second = region).
- Actual: AssertionError at check line 442 via line 422 — "the accepted create must take the fresh prefix: expected a CNAME, got None" (ok.get("CNAME") is None).
- The application name, environment names and prefixes in the run are generated per-run values and are not part of the requirement; the requirement is the presence and prefix-derivation of the CNAME member.

## Steps to Reproduce
1. Boot the emulator and point an AWS client at it (region us-west-2).
2. eb.create_application(ApplicationName=<app>); eb.create_storage_location(); s3.put_object a source bundle; eb.create_application_version(ApplicationName=<app>, VersionLabel=<label>, SourceBundle=..., Process=True) and wait for Status='Processed'.
3. Call resp = eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, VersionLabel=<label>, CNAMEPrefix=<unused legal prefix, 4..63 chars>, SolutionStackName=<stack>, OptionSettings=<SingleInstance + IAM instance profile/service role>).
4. Inspect resp: EnvironmentName and Status='Launching' are present and correct, but 'CNAME' is absent (resp.get('CNAME') is None). AWS returns the fully qualified CNAME minted from CNAMEPrefix in this same response.
5. Re-replay the check listed in trace_ids.
