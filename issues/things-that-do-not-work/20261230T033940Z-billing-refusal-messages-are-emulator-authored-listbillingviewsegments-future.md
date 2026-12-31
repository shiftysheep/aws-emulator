Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: billing.billing-view-segments-future-begin-rejected billing.redeem-credits-promo-code-length-bounds-rejected
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing.billing-view-segments-future-begin-rejected|run#8|AssertionError|assert got == ("ValidationException", "Start timestamp cannot be in the future"), f"future begin answered {got!r}"
Issue-Key: billing.redeem-credits-promo-code-length-bounds-rejected|run#9|AssertionError|assert "Redemption was unsuccessful" in msg, f"256-character code message was {msg!r}"
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: 71fe23463587bbba35be62ec4cec809d09cab696

# billing refusal messages are emulator-authored: ListBillingViewSegments future-begin and RedeemCredits unredeemable-code sentences both diverge from AWS

> _Note: this issue was identified against the code base at commit `71fe23463587bbba35be62ec4cec809d09cab696`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBillingViewSegments

## Description
TWO net-new causes sharing one fault: the billing plane refuses these requests with the right status and the right error code, but authors its own sentence instead of reproducing the sentence AWS words for that error class. A client that branches on, logs, or surfaces the error message takes the wrong arm or shows the wrong text.

Cause 1 of 2 — ListBillingViewSegments' future-begin-date refusal is reworded.
AWS: refuses the call 400 ValidationException with message "Start timestamp cannot be in the future". That whole sentence is FIXED text; it has no variable part — the rejected instant is not quoted, and no member name appears in it. Smithy (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json): ListBillingViewSegments declares ValidationException (errorKind client, httpError 400); its input member timeRange targets BillingViewSegmentTimeRange, whose beginDateInclusive is documented "The inclusive start of the time range. This value can't be in the future." The sentence itself is recorded behavior only.
Emulator: refuses with the correct code ValidationException but the emulator-authored sentence "timeRange: beginDateInclusive can't be in the future" — it prefixes the request member path and paraphrases the model's documentation prose instead of emitting AWS's sentence.
Why: a caller matching or displaying the refusal sentence (and one telling a semantic time-range refusal apart from a per-field constraint failure by its wording) never sees AWS's text, so its branch for this refusal never fires. The control half of the check — the same-length range that ended a month ago — is answered correctly, so only the refusal wording is wrong.
Fix: ListBillingViewSegments' timeRange validation — emit AWS's sentence verbatim for the future-begin refusal rather than composing one from the member path.
Traces: billing.billing-view-segments-future-begin-rejected.

Cause 2 of 2 — RedeemCredits reports a well-formed but unredeemable promotion code with its own sentence.
AWS: a promoCode that satisfies the modelled constraints (Smithy: RedeemCredits.promoCode required, @length min 1 max 256, @pattern [^<>"&\%|'\n\t]*) but names no live promotion is refused 400 ValidationException with a message whose fixed text includes "Redemption was unsuccessful" — i.e. AWS reports the REDEMPTION as having failed, and reports the offending member separately in fieldList ([{"name": "promoCode", "message": "Invalid promotion code"}]) with reason "fieldValidationFailed". The sentence is recorded behavior only; what the model fixes is that a 256-character code is INSIDE the length bound, so it must not be refused by the length constraint ("Member must have length ...") at all. The submitted code is the variable part of the fieldList entry's addressing, never of the fixed sentence.
Emulator: refuses with the correct code ValidationException but the sentence "The promotional code you entered is not valid", which contains no "Redemption was unsuccessful" text at all — a wholly emulator-authored sentence for the same error class.
Why: a caller distinguishing "this code exists but the redemption did not go through" from "this code is malformed" reads the emulator's sentence as a shape complaint and retries by editing the code rather than treating the redemption as refused; anything matching AWS's sentence never matches.
Fix: RedeemCredits' validation/refusal path — serve AWS's redemption-unsuccessful sentence for a constraint-valid code that resolves to no promotion, keeping the per-member detail in fieldList.
Traces: billing.redeem-credits-promo-code-length-bounds-rejected.

Related but not covering: open issue 20261229T133651Z-billing-refusal-messages-are-emulator-authored-and-two.md is the same FAMILY (emulator-authored billing refusals) and its Cause 5 names the same ListBillingViewSegments sentence from the WIRE corpus, and its Cause 6 names RedeemCredits' handling of an OFF-PATTERN code; neither carries these behavioral checks' replay keys, and Cause 2 here is a constraint-VALID code, a different input class from that issue's pattern-violating one. 20261226T134320Z-billing-redeemcredits-wrong-behavior--r4.md concerns credit-application ordering, not refusal wording.

## Evidence
Replay of simparity-behavioral-aws-v1: 21/23 passed (91.3%), 2 mismatched, both under service heading `billing`.

Cause 1 — [mismatch] billing.billing-view-segments-future-begin-rejected
  The control call (timeRange beginDateInclusive = now-60d, endDateExclusive = now-30d) is answered with an items list, as expected.
  The future call (beginDateInclusive = now+30d, endDateExclusive = now+60d) is refused, but:
    expected (Code, Message) == ('ValidationException', 'Start timestamp cannot be in the future')
    got      (Code, Message) == ('ValidationException', "timeRange: beginDateInclusive can't be in the future")
  Assertion: `assert got == ("ValidationException", "Start timestamp cannot be in the future")` ->
  AssertionError: future begin answered ('ValidationException', "timeRange: beginDateInclusive can't be in the future")
  Code and HTTP class are correct; only the message's fixed text diverges.

Cause 2 — [mismatch] billing.redeem-credits-promo-code-length-bounds-rejected
  RedeemCredits with a 256-character promoCode (at the modelled @length max, satisfying the @pattern):
    Error.Code == 'ValidationException' (correct — the length constraint did not fire, as required)
    expected Error.Message to contain the fixed text 'Redemption was unsuccessful'
    got      Error.Message == 'The promotional code you entered is not valid'
  Assertion: `assert "Redemption was unsuccessful" in msg` ->
  AssertionError: 256-character code message was 'The promotional code you entered is not valid'
  The check stops at the message assertion, so the fieldList ([{"message": "Invalid promotion code", "name": "promoCode"}]) and reason ("fieldValidationFailed") expectations, and the 257-character / empty-code length-constraint expectations that follow, were never reached — they must also hold once the message is corrected.

Model citations (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json):
  ListBillingViewSegments: errors include ValidationException (client, httpError 400); input timeRange -> BillingViewSegmentTimeRange (beginDateInclusive documented as not permitted in the future).
  RedeemCredits: input promoCode required, @length {min: 1, max: 256}, @pattern [^<>"&\%|'\n\t]*; errors include ValidationException (client, httpError 400).
  The exact refusal sentences are not modelled — they are recorded behavior.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite).
3. Cause 1: check billing.billing-view-segments-future-begin-rejected — call ListBillingViewSegments with timeRange {beginDateInclusive: now+30d, endDateExclusive: now+60d}. Expect ValidationException with message exactly 'Start timestamp cannot be in the future'; observe "timeRange: beginDateInclusive can't be in the future". Confirm the control range (beginDateInclusive: now-60d, endDateExclusive: now-30d) still answers an items list.
4. Cause 2: check billing.redeem-credits-promo-code-length-bounds-rejected — call RedeemCredits with a 256-character promoCode that satisfies the @pattern and names no promotion. Expect a ValidationException whose message contains 'Redemption was unsuccessful' and does NOT contain 'Member must have length', with fieldList [{"name": "promoCode", "message": "Invalid promotion code"}] and reason 'fieldValidationFailed'; observe the message 'The promotional code you entered is not valid'.
5. Re-run both checks after the fix; the 257-character and empty-code length-constraint assertions later in check 2 must also pass.
