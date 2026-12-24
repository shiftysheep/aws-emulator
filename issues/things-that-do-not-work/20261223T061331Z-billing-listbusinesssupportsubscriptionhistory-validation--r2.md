Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: d1cc2b4672635fa241fa94268e1593ba6e304f44

# A zero-width or inverted date window is refused only when BOTH dates are sent; one date alone is answered with an empty page

_Filed: 2026-12-23T06:13:31Z_
_Operation: ListBusinessSupportSubscriptionHistory | Class: validation_

> _Note: this issue was identified against the code base at commit `d1cc2b4672635fa241fa94268e1593ba6e304f44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler resolves the requested window by taking the billing month's own UTC period and REPLACING each end with whatever date filter the request carries for that end (`window_start`/`window_end`). It then states, in its own comment, that a window of no width is refused rather than answered with an empty page — but the refusal it writes only fires when the request carries BOTH `startDate` and `endDate`.

When the inverted/zero-width window is produced by ONE of the two dates against the month's other bound, the same resolved condition (`window_start >= window_end`) is answered HTTP 200 with an empty `subscriptionContracts` list instead. So the same request shape — a window that selects no instant — gets two different answers depending on which members spelled it:

* `{"startDate": "2024-03-01T00:00:00Z", "endDate": "2024-03-01T00:00:00Z"}` -> 400 ValidationException;
* `{"billingMonth": "2024-03", "endDate": "2024-02-01T00:00:00Z"}` -> 200 with an empty page (window becomes 2024-03-01 .. 2024-02-01);
* `{"billingMonth": "2024-03", "startDate": "2024-04-05T00:00:00Z"}` -> 200 with an empty page (window becomes 2024-04-05 .. 2024-04-01).

The empty 200 is the answer the crate elsewhere refuses to give for exactly this reason: an empty history is how this read says "this selection records no contract", so a caller that mistyped one of the two dates cannot tell its mistake from a genuinely empty history. The sibling dated-history read the comment points at (`GetCreditAllocationHistory`) models both bounds `@required` and therefore always refuses the condition, so this handler is the one place where it slips through.

## Evidence

The rule the handler states for itself, and the refusal that only covers one spelling — services/service-com-amazonaws-billing-awsbilling/src/ops/list_business_support_subscription_history.rs:365-376:
```
        // The requested window is HALF-OPEN, the reading of a date range this
        // service's other dated history read answers with: `endDate` is
        // exclusive, so a zero-width range selects nothing and is refused
        // rather than answered with an empty page.
        if let (Some(start), Some(end)) = (start_filter, end_filter) {
            if start >= end {
                return Err(invalid_field(
                    "startDate",
                    "must be strictly before endDate (endDate is exclusive)",
                ));
            }
        }
```

The window each end of which a single date member can replace — same file, :384-385:
```
        let window_start = start_filter.unwrap_or_else(|| crate::state::date_time_secs(&month_start));
        let window_end = end_filter.unwrap_or_else(|| crate::state::date_time_secs(&month_end));
```

The code that answers the very condition the comment above says is refused — same file, :413-421:
```
        // A date filter can leave a period of no length (an `endDate` at or
        // before the start the request asks from); nothing runs for no time at
        // all, so such a request selects nothing rather than everything that
        // straddles the instant.
        let selected: Vec<(String, BusinessSupportSubscriptionContract)> = if window_start
            >= window_end
        {
            Vec::new()
        } else {
```

The sibling read the first comment names, which refuses the same condition unconditionally — services/service-com-amazonaws-billing-awsbilling/src/ops/get_credit_allocation_history.rs:499-511:
```
        // The window is HALF-OPEN — `endDate` is "the exclusive end date of the
        // range" and `startDate` "must be earlier than `endDate`" — so the two
        // bounds at one instant name a window of no width, which holds no
        // billing period's start, and are refused rather than answered with an
        // empty page.
        if crate::state::date_time_secs(&input.start_date)
            >= crate::state::date_time_secs(&input.end_date)
        {
            return Err(invalid_field(
                "startDate",
                "must be strictly before endDate (endDate is exclusive)",
            ));
        }
```

The same reasoning stated as the reason for an existing refusal of THIS operation — services/service-com-amazonaws-billing-awsbilling/tests/all/business_support_subscription_history.rs:803-806:
```
/// charges) and past months (finalized charges)." A month that has not begun is
/// neither, so it is refused rather than answered with an empty history, which a
/// caller that mistyped a month could not tell from a month that genuinely
/// records no contracts.
```

Test coverage: `refuses_a_request_it_cannot_answer` (tests/all/business_support_subscription_history.rs:714-767) pins only the two BOTH-dates rows ("startDate after endDate" and "startDate at endDate, a period of no length", :717-738). No test covers a window inverted by a single date member, so nothing pins the empty-200 branch with a stated reason.

## Steps to Reproduce

1. Start the emulator with the billing service mounted and seed one Business Support subscription contract for the caller's account in billing month 2024-03 (the `persist` helper of tests/all/business_support_subscription_history.rs does this).
2. POST / with `X-Amz-Target: AWSBilling.ListBusinessSupportSubscriptionHistory` and body `{"startDate": "2024-03-01T00:00:00Z", "endDate": "2024-03-01T00:00:00Z"}` — observe HTTP 400 ValidationException "startDate must be strictly before endDate (endDate is exclusive)".
3. POST the same target with body `{"billingMonth": "2024-03", "endDate": "2024-02-01T00:00:00Z"}` — the handler resolves window_start = 2024-03-01 (the month's start) and window_end = 2024-02-01, i.e. the same zero-length/inverted window.
4. Observe HTTP 200 with `subscriptionContracts: []` instead of the refusal the handler's own comment at list_business_support_subscription_history.rs:365-368 states for that window.
5. Repeat with `{"billingMonth": "2024-03", "startDate": "2024-04-05T00:00:00Z"}` (window 2024-04-05 .. 2024-04-01) — again HTTP 200 with an empty page.
