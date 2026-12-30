Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected logs.filter-log-events-third-regex-in-one-pattern-rejected logs.filter-log-events-regex-with-multibyte-character-rejected logs.filter-log-events-regex-with-unsupported-symbol-rejected logs.filter-log-events-second-wildcard-selector-rejected logs.filter-log-events-two-ellipses-in-one-pattern-rejected logs.put-metric-filter-two-ellipses-rejected-and-not-stored logs.filter-pattern-bracket-selector-in-double-quotes-rejected logs.filter-pattern-bracket-selector-reads-a-key-holding-a-period logs.filter-log-events-quoted-term-keeps-non-alphanumeric-characters logs.filter-log-events-pattern-sees-masked-text-unless-unmasked
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected|_refusal#16|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: logs.filter-log-events-third-regex-in-one-pattern-rejected|_code_and_text#21|AssertionError|raise AssertionError(f"the call was accepted and answered {reply!r}")
Issue-Key: logs.filter-log-events-regex-with-multibyte-character-rejected|_refusal#12|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {got!r}")
Issue-Key: logs.filter-log-events-regex-with-unsupported-symbol-rejected|_refused#20|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: logs.filter-log-events-second-wildcard-selector-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: logs.filter-log-events-two-ellipses-in-one-pattern-rejected|run#15|AssertionError|assert got == ("InvalidParameterException", "Duplicate field '...'"), (
Issue-Key: logs.put-metric-filter-two-ellipses-rejected-and-not-stored|run#10|AssertionError|assert got == ("InvalidParameterException", "Duplicate field '...'"), (
Issue-Key: cloudwatch-logs|FilterLogEvents|InvalidParameterException
Issue-Key: logs.filter-log-events-quoted-term-keeps-non-alphanumeric-characters|run#15|AssertionError|assert bare == set(), f"unquoted order-17 is not the literal term and matched {sorted(bare)!r}"
Issue-Key: logs.filter-log-events-pattern-sees-masked-text-unless-unmasked|run#15|AssertionError|assert by_local == [], (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# logs filter patterns: 10 causes — regex/wildcard/bracket-selector limits are not enforced, two refusal messages are wrong, and quoted-term and masked-data matching diverge

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
FilterLogEvents

## Description
Ten net-new root causes in the CloudWatch Logs metric/filter-pattern engine, reached through FilterLogEvents and PutMetricFilter. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): FilterLogEvents takes filterPattern (FilterPattern, length 0..1024) and lists InvalidParameterException (client, httpError 400); PutMetricFilter lists InvalidParameterException too. The pattern dialect's limits are documented in the Filter and Pattern Syntax reference; the recorded responses show the refusals below. Fixed issue 20261117T220405Z-logs-3-causes-putmetricfilter-skips-filter-pattern-dimension.md covered PutMetricFilter dimension validation only and does not carry these keys.

Cause 1 of 10: more than two regex terms in one pattern are accepted.
AWS: a delimited (space/bracket) pattern and a JSON pattern each allow at most two regex (%...%) terms; a third is refused with InvalidParameterException / HTTP 400 and no events are returned.
Emulator: HTTP 200 with the matching events and a nextToken, for both the three-regex delimited pattern and the three-regex JSON pattern.
Fix: the regex-term counter in the filter-pattern validator used by FilterLogEvents.
Traces: logs.filter-log-events-delimited-pattern-with-three-regex-terms-rejected, logs.filter-log-events-third-regex-in-one-pattern-rejected.

Cause 2 of 10: a regex term containing a multibyte character is accepted.
AWS: refuses a pattern whose regex holds a non-ASCII character with InvalidParameterException / HTTP 400.
Emulator: HTTP 200 with events (pattern `%café%`).
Fix: the regex-term character validation in the filter-pattern validator.
Traces: logs.filter-log-events-regex-with-multibyte-character-rejected.

Cause 3 of 10: a regex term containing an unsupported symbol is accepted.
AWS: refuses the unsupported regex construct with InvalidParameterException / HTTP 400.
Emulator: HTTP 200 with events (pattern `{ $.state = %Halt!% }`).
Fix: the supported-regex-symbol set in the filter-pattern validator.
Traces: logs.filter-log-events-regex-with-unsupported-symbol-rejected.

Cause 4 of 10: a second `[*]` wildcard selector in one JSON pattern is accepted.
AWS: only one array wildcard is allowed per JSON selector path; `{ $.items[*].tags[*] = "red" }` is refused with InvalidParameterException / HTTP 400.
Emulator: HTTP 200 with both matching events.
Fix: the JSON selector-path validation in the filter-pattern validator.
Traces: logs.filter-log-events-second-wildcard-selector-rejected.

Cause 5 of 10: the duplicate-ellipsis refusal message for FilterLogEvents is generic.
AWS: a delimited pattern with two `...` ellipses is refused as a duplicate field, with the refusal naming that duplication.
Emulator: refuses with ('InvalidParameterException', 'Invalid filter pattern') — the right code, a message that does not state the rule.
Fix: the duplicate-field diagnostic in the FilterLogEvents filter-pattern validator.
Traces: logs.filter-log-events-two-ellipses-in-one-pattern-rejected.

Cause 6 of 10: the same duplicate-ellipsis refusal for PutMetricFilter is generic.
Emulator: ('InvalidParameterException', 'Invalid metric filter pattern'); AWS names the duplicate field. The filter is correctly not stored.
Fix: the duplicate-field diagnostic in the PutMetricFilter pattern validator.
Traces: logs.put-metric-filter-two-ellipses-rejected-and-not-stored.

Cause 7 of 10: a bracket selector written inside double quotes is refused with the wrong diagnostic.
AWS: refuses that form with a message naming the bracket/selector misuse.
Emulator: InvalidParameterException with `Invalid character(s) in term '''` — a message about a single-quote character the request does not contain.
Fix: the term tokenizer/diagnostic in the filter-pattern validator.
Traces: logs.filter-pattern-bracket-selector-in-double-quotes-rejected.

Cause 8 of 10: a bracket selector reading a key that holds a period is refused outright.
AWS: accepts the selector and returns the matching events.
Emulator: InvalidParameterException `Invalid character(s) in term '''` — the call fails where AWS answers 200.
Fix: the term tokenizer in the filter-pattern validator (a quoted key containing '.' is one term).
Traces: logs.filter-pattern-bracket-selector-reads-a-key-holding-a-period.

Cause 9 of 10: an unquoted term is matched as a sub-token instead of a literal.
AWS: an unquoted term is not the literal term — a quoted term keeps its non-alphanumeric characters, so `"order-17"` matches only the literal and the unquoted form does not match the hyphenated message.
Emulator: the unquoted `order-17` matched the message tokenized as ['hyphenated'].
Fix: term tokenization/quoting semantics in the filter-pattern matcher.
Traces: logs.filter-log-events-quoted-term-keeps-non-alphanumeric-characters.

Cause 10 of 10: a filter pattern matches text that data protection has masked.
AWS: a pattern term drawn from a masked value does not match unless the request asks for unmasked data — masking is applied before matching.
Emulator: a term from the masked address matched without unmask, returning the event whose message reads `ticket-001 contact ************************** done`.
Fix: the masking/unmask ordering in FilterLogEvents' event read path.
Traces: logs.filter-log-events-pattern-sees-masked-text-unless-unmasked.

Why (all causes): a client that relies on AWS refusing a pattern it cannot support gets a 200 and a result set computed by a different engine (so a saved alarm/metric filter behaves differently); where the emulator refuses what AWS accepts, a working query fails outright; and matching over masked text leaks the protected value's content to a caller that never asked to unmask it.

## Evidence
Cause 1: "the request was expected to be refused but returned {'events': [{'logStreamName': 'regex-rows', ... 'message': 'row4 PUT /delta 301'}], 'nextToken': '...', ... 'HTTPStatusCode': 200 ...}" and "the call was accepted and answered {'events': [{'logStreamName': 'only', ... '{\"zone\": \"west-7\", \"tier\": \"gold\", \"role\": \"edge\"}'}], ...}".
Cause 2: "the request was expected to be refused but returned {'events': [{... 'message': 'order café 17 shipped'}], ...}".
Cause 3: "expected a refusal, the call answered {'events': [{... 'message': '{\"state\": \"Halt!\"}'}], ...}".
Cause 4: "expected a refusal, but the call succeeded: {'events': [{... '{\"order\": \"o1\", \"items\": [{\"color\": \"blue\", \"tags\": [\"x\"]}, ...]}'}, ...]}".
Cause 5: "a pattern with two ellipses must be refused as a duplicate field; got ('InvalidParameterException', 'Invalid filter pattern')".
Cause 6: "a metric filter pattern with two ellipses must be refused as a duplicate field; got ('InvalidParameterException', 'Invalid metric filter pattern')".
Causes 7 and 8: botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the FilterLogEvents operation: Invalid character(s) in term '''.
Cause 9: "unquoted order-17 is not the literal term and matched ['hyphenated']".
Cause 10: "a term from the masked address matched without unmask: ['ticket-001 contact ************************** done']".

## Steps to Reproduce
1. logs:CreateLogGroup + CreateLogStream + PutLogEvents with the delimited, JSON and masked messages below.
2. FilterLogEvents with: a delimited pattern holding three `%...%` regex terms; a JSON pattern holding three regex terms; `%café%`; `{ $.state = %Halt!% }`; `{ $.items[*].tags[*] = "red" }` — each returns 200 with events instead of 400 InvalidParameterException.
3. FilterLogEvents with a delimited pattern holding two `...` ellipses, and PutMetricFilter with the same — both refuse with a generic 'Invalid (metric )filter pattern' instead of naming the duplicate field.
4. FilterLogEvents with a bracket selector inside double quotes, and with a bracket selector naming a key that contains '.' — both answer `Invalid character(s) in term '''`; the second must succeed.
5. FilterLogEvents with `"order-17"` and with the unquoted `order-17` over a hyphenated message — the unquoted form matches.
6. Put a data-protection policy that masks an address, PutLogEvents a message containing it, then FilterLogEvents with a term from the masked value and no unmask — the event is returned.
