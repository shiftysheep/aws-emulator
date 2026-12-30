Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.anything-but-equals-ignore-case-filter-withholds-every-casing-of-the-listed-values sns.attribute-filter-matches-a-quoted-value-only-when-the-publisher-escapes-the-quote sns.string-array-attribute-that-is-not-a-json-array-matches-no-filter-policy sns.string-array-value-outside-its-grammar-is-delivered-verbatim-but-never-filter-matched
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.anything-but-equals-ignore-case-filter-withholds-every-casing-of-the-listed-values|run#31|AssertionError|assert delivered == admitted, (
Issue-Key: sns.attribute-filter-matches-a-quoted-value-only-when-the-publisher-escapes-the-quote|run#25|AssertionError|raise AssertionError(
Issue-Key: sns.string-array-attribute-that-is-not-a-json-array-matches-no-filter-policy|run#22|AssertionError|assert broken_id not in got, (
Issue-Key: sns.string-array-value-outside-its-grammar-is-delivered-verbatim-but-never-filter-matched|run#23|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# sns: 4 net-new causes in subscription filter-policy matching — anything-but/equals-ignore-case, quoted values, and String.Array values

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Four net-new causes in how SNS evaluates message-attribute filter policies.

Cause 1 of 4: `anything-but` holding a nested `equals-ignore-case` operator is not evaluated — the subscription behaves as match-all.
AWS: {"tier": [{"anything-but": {"equals-ignore-case": ["gold", "silver"]}}]} withholds every casing of the listed values ('gold', 'GOLD', 'SiLvEr') and admits anything else, a longer word ('golden') or a padded one (' gold') included (reference cited in the check: the SNS string-value-matching guide).
Emulator: every probe is delivered — 'exact-gold', 'upper-gold' and 'mixed-silver' as well as the three admitted ones — so the nested operator is treated as matching everything. (A publish with the attribute absent is correctly withheld, so the policy is being consulted; only the nested operator is unimplemented.)
Why: a negative filter that admits everything delivers exactly the messages a subscriber asked not to receive — the failure mode is silent and inverts the subscription's intent.
Fix: the filter-policy evaluator's `anything-but` branch — support a nested operator object (equals-ignore-case, prefix, suffix) as its operand.
Traces: sns.anything-but-equals-ignore-case-filter-withholds-every-casing-of-the-listed-values.

Cause 2 of 4: a policy value containing double quotes matches the wrong publish.
AWS: a FilterPolicy listing the value `say "hi"` (JSON-encoded once in the policy text) matches ONLY a published attribute whose quotes are backslash-escaped (`say \"hi\"` as the attribute value); the raw value is withheld, and a policy that escapes the quotes a second time matches neither publish (reference cited in the check: the subscription-filter-policy-constraints guide).
Emulator: the match is inverted — the once-encoded policy delivered the publish carrying the RAW value and never delivered the escaped one.
Why: filter matching on values containing quotes selects the opposite set of messages, so a subscriber receives exactly what it filtered out and loses what it asked for.
Fix: the string decoding the filter-policy parser and the attribute-value comparison use — both sides must compare the decoded JSON string, not a re-encoded form.
Traces: sns.attribute-filter-matches-a-quoted-value-only-when-the-publisher-escapes-the-quote.

Cause 3 of 4: a String.Array attribute whose value is not parsable as a JSON array satisfies an `exists` policy.
AWS: a String.Array attribute whose StringValue is malformed (for example `["red", "blue"` with no closing bracket) is accepted by Publish and delivered verbatim to an unfiltered subscriber, but matches NO filter policy — neither a member policy ({"colour": ["red"]}) nor {"colour": [{"exists": true}]} (reference cited in the check: the SNS message-attributes guide).
Emulator: the malformed array is delivered to the `exists` subscription.
Why: an `exists` filter is the usual guard for "this attribute is well-formed enough to route on"; admitting an unparsable array sends messages down paths whose consumers cannot read them.
Fix: the filter-policy evaluator's attribute normalization — a String.Array value that does not parse as a JSON array must participate in no match, `exists` included.
Traces: sns.string-array-attribute-that-is-not-a-json-array-matches-no-filter-policy.

Cause 4 of 4: a String.Array attribute whose value is a JSON string naming the operand is not matched.
AWS: a policy {"palette": ["amber"]} matches a String.Array attribute whose value is the JSON array `["amber", 42, -0.5, true, false, null]` AND one whose value is the JSON string `"amber"`; values that merely hold the word without being an array of scalars (a bare word, an object, an unclosed array, a nested array, an array of objects) match nothing (reference cited in the check: the SNS message-attributes guide).
Emulator: the JSON-string form `"amber"` is never delivered to the filtered subscriber (the unfiltered subscriber received every publish), so a legal matching value is withheld.
Why: a subscriber silently loses messages whose attribute is in a form AWS matches, and the loss is invisible — the publish succeeds and the unfiltered path shows the message was accepted.
Fix: the filter-policy evaluator's String.Array normalization — treat a JSON string value as a single-member scalar candidate.
Traces: sns.string-array-value-outside-its-grammar-is-delivered-verbatim-but-never-filter-matched.

## Evidence
Cause 1: "delivered probes ['exact-gold', 'longer', 'mixed-silver', 'other', 'padded', 'upper-gold'], expected exactly ['longer', 'other', 'padded']".
Cause 2: "after 10s the unfiltered queue had ['escaped-quote-<id>', 'marker-<id>', 'raw-quote-<id>'] and the once-encoded filter had ['raw-quote-<id>']; both expected the escaped publish".
Cause 3: "the unparsable array must not satisfy the colour: exists policy, but it was delivered" (StringValue '["red", "blue"').
Cause 4: "unfiltered queue lacks []; filtered queue lacks ['case-json-string']" — the String.Array value '"amber"' was delivered unfiltered but withheld from the {"palette": ["amber"]} subscription. Body markers are per-run values.

## Steps to Reproduce
Cause 1: subscribe an SQS queue with FilterPolicy {"tier": [{"anything-but": {"equals-ignore-case": ["gold","silver"]}}]}; publish with tier values GOLD, SiLvEr, gold, bronze, golden, ' gold' — only the last three may arrive.
Cause 2: subscribe with FilterPolicy json.dumps({"label": ['say "hi"']}); publish one message whose label attribute is 'say "hi"' and one whose label is 'say \\"hi\\"' — only the escaped one may arrive.
Cause 3: subscribe one queue with {"colour": [{"exists": true}]}; publish with MessageAttributes {'colour': {'DataType':'String.Array','StringValue':'["red", "blue"'} } — nothing may arrive on the filtered queue.
Cause 4: subscribe with FilterPolicy {"palette": ["amber"]}; publish with {'palette': {'DataType':'String.Array','StringValue':'"amber"'}} — it must be delivered.
