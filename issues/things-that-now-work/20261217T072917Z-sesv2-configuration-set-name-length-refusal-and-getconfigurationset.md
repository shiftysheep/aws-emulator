Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-configuration-set-name-length-limit
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-configuration-set-name-length-limit
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|CreateConfigurationSet|4xx->4xx|$.message
Issue-Key: sesv2|GetConfigurationSet|2xx->2xx|$.DeliveryOptions
Issue-Key: sesv2|GetConfigurationSet|2xx->2xx|$.ReputationOptions.LastFreshStart
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# SESv2 configuration set name length refusal and GetConfigurationSet response defaults diverge

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSet

## Description
Two causes on the configuration-set surface: the over-long-name refusal reports the wrong rule, and the configuration-set read omits the DeliveryOptions block while inventing a reputation timestamp. This issue bundles 2 causes; both must be closed before submitting.

Cause 1 of 2 - CreateConfigurationSet refuses an over-long name with the charset message instead of the length message.
AWS: Smithy CreateConfigurationSet input {ConfigurationSetName (required), TrackingOptions, DeliveryOptions, ReputationOptions, SendingOptions, Tags, SuppressionOptions, VdmOptions, ArchivingOptions, MessageSecurityOptions}, errors AlreadyExistsException(400), BadRequestException(400), LimitExceededException(400), NotFoundException(404). ConfigurationSetName carries no length constraint in the model, so the ceiling is service-side (recorded behavior only): a name longer than 64 characters - built only from characters the charset rule allows - is refused HTTP 400 with the message 'Configuration set name cannot exceed 64 characters.' That text is entirely fixed; it names the limit and no request value. The charset message is a DIFFERENT rule, reported only when the name contains a character outside the allowed set.
Emulator: the same request is refused HTTP 400 but with the charset message, "Invalid configuration set name <NAME>: only alphanumeric ASCII characters, '_', and '-' are allowed." - fixed text wrapping the submitted name - even though the name violates only the length rule and every character in it is legal.
Why: the refusal misdirects the client: it is told to fix the character set of a name whose characters are all legal, and client code that branches on the message (or surfaces it to a user) reports the wrong remediation. It also means the length rule is not implemented at all - the name is being rejected by the charset check as a side effect.
Fix: CreateConfigurationSet's ConfigurationSetName validation - check the length ceiling as its own rule, with its own message, and keep the charset message for names that actually contain an illegal character.
Traces: sesv2-configuration-set-name-length-limit#task#1.

Cause 2 of 2 - GetConfigurationSet omits DeliveryOptions entirely and reports a LastFreshStart that should be absent.
AWS: Smithy GetConfigurationSet output {ConfigurationSetName, TrackingOptions, DeliveryOptions, ReputationOptions, SendingOptions, Tags, SuppressionOptions, VdmOptions, ArchivingOptions, MessageSecurityOptions}. A configuration set created without DeliveryOptions still reads back WITH a DeliveryOptions block whose SharedPoolDeliveryMode is 'ACCOUNT' (the model documents that when no value is supplied the configuration set uses the account's shared pool delivery mode) and whose other members (TlsPolicy, SendingPoolName, MaxDeliverySeconds, MaxRetryMinutes, RoutingServer, SmtpRelayArn) are absent. ReputationOptions.LastFreshStart is the time the account's reputation metrics were last given a fresh start, so for a newly created set it is absent.
Emulator: DeliveryOptions is missing from the response altogether, and ReputationOptions.LastFreshStart is populated with the moment the set was created.
Why: a client reading DeliveryOptions to learn the effective delivery mode gets nothing and must guess; a client reading LastFreshStart sees a fresh start that never happened, which is how reputation-recovery tooling decides whether metrics are trustworthy.
Fix: the GetConfigurationSet serializer and the configuration-set state it reads - emit the defaulted DeliveryOptions block (SharedPoolDeliveryMode ACCOUNT) and leave LastFreshStart unset until a fresh start actually occurs.
Traces: sesv2-configuration-set-name-length-limit#task#4.

## Evidence
Replay of simparity-wire-aws-v1 (418/495 steps passed).

Cause 1 (sesv2-configuration-set-name-length-limit#task#1, CreateConfigurationSet, status 400 both sides): $.message expected 'Configuration set name cannot exceed 64 characters.'; got "Invalid configuration set name <sim2real-probe-sesv2-7f07364a2481681720247fea144bebb2c43c82f921b9>: only alphanumeric ASCII characters, '_', and '-' are allowed." The name shown is this run's generated probe name filling the emulator's message template; the requirement is the fixed sentence naming the 64-character ceiling.

Cause 2 (sesv2-configuration-set-name-length-limit#task#4, GetConfigurationSet, status 200 both sides): $.DeliveryOptions expected {'MaxDeliverySeconds': None, 'MaxRetryMinutes': None, 'RoutingServer': None, 'SendingPoolName': None, 'SharedPoolDeliveryMode': 'ACCOUNT', 'SmtpRelayArn': None, 'TlsPolicy': None}, got None (member absent). $.ReputationOptions.LastFreshStart expected None, got a timestamp (1797492064.9358 in this run - the value itself is per-run; the requirement is that the member is absent).

Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2): CreateConfigurationSet POST /v2/email/configuration-sets, errors AlreadyExistsException/BadRequestException/LimitExceededException(400), NotFoundException(404); ConfigurationSetName has no modeled length constraint; DeliveryOptions {TlsPolicy, SendingPoolName, MaxDeliverySeconds (range 300..50400), SharedPoolDeliveryMode} - 'If you don't specify a value, the configuration set uses the shared pool delivery mode of your account'; ReputationOptions {ReputationMetricsEnabled (default false), LastFreshStart (timestamp)}.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus; re-replay sesv2-configuration-set-name-length-limit#task#1 and #task#4.
2. Cause 1: CreateConfigurationSet with a ConfigurationSetName longer than 64 characters composed only of alphanumerics, '_' and '-'; expect HTTP 400 with message 'Configuration set name cannot exceed 64 characters.' (not the charset message).
3. Cause 2: CreateConfigurationSet with a legal name and no DeliveryOptions/ReputationOptions, then GetConfigurationSet; expect a DeliveryOptions block with SharedPoolDeliveryMode 'ACCOUNT' and no other members set, and ReputationOptions with no LastFreshStart.
