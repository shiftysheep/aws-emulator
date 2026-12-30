Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: a1e5467214c5f2083f134ac32f5dcebb85ac552c

# The census of this crate's counted rule censuses claims to hold "every counted rule census this crate holds", but its row set omits the one in campaign_config_configuring_nothing.rs

_Filed: 2026-12-30T02:40:55Z_
_Operation: CreateCampaign | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a1e5467214c5f2083f134ac32f5dcebb85ac552c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/counted_rule_censuses_state_their_bullets.rs` is this crate's one home for the rule "prose that introduces a bulleted list with a spelled-out count states as many items as the list beneath it holds". Its header claims its row set is COMPLETE — "every counted rule census this crate holds — on both sides of the crate (`src/` and `tests/`)" — and the `censuses()` function repeats the claim ("Every counted rule census this crate holds").

That row set holds seven entries. It omits the counted rule census in `tests/all/campaign_config_configuring_nothing.rs`, whose module header introduces a two-bullet rule list with the spelled-out count "two": "What each of the two members does with one is its own rule, and both are under test here:", followed by exactly two `* ` bullets (one rule per member of the pair). That is the same construction as the seven rows the suite does carry — a spelled-out count in prose, a colon, and a bulleted list of rules the document owns.

The consequence is exactly the hazard the suite's own header names: "A count that disagrees with its own bullets leaves two statements of one rule set in the same comment, and a reader who takes the count at face value reads the trailing bullet as something other than one of the rules the document owns — which is how a rule ends up implemented with an entry in no census at all." The omitted header counts the rules of the two campaign-configuration members `CreateCampaign` writes (`channelSubtypeConfig` and `communicationLimitsOverride`); a third rule bulleted there — say the one the crate already states for a config that reaches the record through `insert_new_campaign`'s normalisation — would leave "the two members ... its own rule" stale with no check to catch it, because this is the one suite in the crate that would have caught it.

The drifted side is the completeness claim / the row set, not the omitted header: that header's count and its bullets agree today (two and two), so adding the row changes no assertion's outcome and no response. This is a documentation/census defect only, hence LOW.

This is not the already-open `20261229T104300Z-connectcampaignsv2-describecampaign-wrong-behavior` (which is about `src/service.rs`'s "Five opt-in seams" versus the six `impl Service` methods — a row the suite DOES carry, and a count rather than a membership problem), nor the fixed `20261226T012737Z-connectcampaignsv2-createcampaign-wrong-behavior--r3` (which corrected the COUNTS in `src/service/validation.rs` and `tests/all/validation_refusal_wording.rs`, both of which are rows of this suite). Neither cites `campaign_config_configuring_nothing.rs`.

## Evidence

THE COMPLETENESS CLAIM — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/counted_rule_censuses_state_their_bullets.rs:3-4 and :22-26:

```
//! Every module header of this service that COUNTS the rule list printed under it, held to
//! the bullets it prints.
...
//! The rows span what the rule generalises over: every counted rule census this crate holds
//! — on both sides of the crate (`src/` and `tests/`), written with either bullet marker
//! this crate uses (`*` and `-`), stating counts from two to five, and sitting at the head
//! of its header or deep inside it — plus a table of fabricated documents that each differ
//! from an agreeing one in ONE way.
```

RESTATED ON THE ROW SET ITSELF — same file, :61-63:

```
/// Every counted rule census this crate holds. The first two are the homes of this
/// service's own clause-wording rules, one on each side of the crate; the rest span the
/// other counted lists, so a count corrected in one home cannot be the only one checked.
fn censuses() -> Vec<CountedCensus> {
```

THE SEVEN ROWS — same file, :64-102, naming only: `src/service/validation.rs`, `tests/all/validation_refusal_wording.rs`, `src/service.rs`, `src/service/served_operation.rs`, `tests/all/campaign_not_found_message.rs`, `tests/all/dial_gate_per_operation_census_has_one_home.rs`, `tests/all/date_time_members_take_the_declared_form.rs`.

THE OMITTED COUNTED CENSUS — tests/all/campaign_config_configuring_nothing.rs:7-22 (a spelled-out count introducing a two-bullet rule list, the construction the suite is about):

```
//! `instanceLimitsHandling`) is optional, and both members that carry them on `Campaign`
//! are optional too, so a request can carry a config holding no member at all. What each
//! of the two members does with one is its own rule, and both are under test here:
//!
//! * an override holding no member overrides nothing, so it is TAKEN and the record
//!   carries NO `communicationLimitsOverride` rather than an empty structure — whichever
//!   call wrote it (`CreateCampaign`, the member's own update, or the deletion that
//!   takes the last member out), which is what makes `DescribeCampaign` -> update a
//!   round trip and lets a client branch on the member's presence;
//! * a `channelSubtypeConfig` holding no channel block configures no channel at all, so
//!   every writer of that member REFUSES one with HTTP 400 `ValidationException`
//!   carrying the fixed `CHANNEL_SUBTYPE_REQUIRED_MESSAGE` and writes nothing — the same
//!   emptiness test the removal of a campaign's LAST channel block is refused by (which
//!   `campaign_channel_subtype_config_deletion` owns), so no call leaves a campaign that
//!   was configured for a channel configured for none. A record carries no
//!   channel-subtype config only where the create left that optional member out.
```

THE RULE THE OMISSION DEFEATS, stated by the suite itself — counted_rule_censuses_state_their_bullets.rs:6-11:

```
//! The RULE: prose that introduces a bulleted list with a spelled-out count states as many
//! items as the list beneath it holds. A count that disagrees with its own bullets leaves
//! two statements of one rule set in the same comment, and a reader who takes the count at
//! face value reads the trailing bullet as something other than one of the rules the
//! document owns — which is how a rule ends up implemented with an entry in no census at
//! all.
```

THE READER IS GENERIC, so the omitted document needs no new machinery — same file, :34-43 (`two` is the first number word it recognises) and :158-202 (`drift` reads the count and the bullets off any source it is handed):

```
const NUMBER_WORDS: [(&str, usize); 8] = [
    ("two", 2),
...
fn drift(source: &str, phrase: &str) -> Vec<String> {
```

TEST COVERAGE (why the fix is census-only): the omitted header's count and its bullets AGREE today — "two" and two `* ` bullets at campaign_config_configuring_nothing.rs:11 and :16 — so adding the row leaves `every_counted_census_states_the_bullets_under_it` passing and changes no response and no other assertion. The suite's own negative table (`a_count_that_disagrees_with_its_bullets_is_answered`, :241-285) already proves the reading is an assertion rather than a check that passes everything.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/counted_rule_censuses_state_their_bullets.rs:22-26 and :61-63: the suite claims its rows are "every counted rule census this crate holds", on both sides of the crate.
2. Read the row set at :64-102 and list the seven documents it names.
3. Run `grep -rn '^//!.*\b[Tt]wo\b.*:$' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/` — tests/all/campaign_config_configuring_nothing.rs:9 matches with "What each of the two members does with one is its own rule, and both are under test here:".
4. Read tests/all/campaign_config_configuring_nothing.rs:7-22: that counted statement is followed by exactly two `* ` bullets (lines 11 and 16), one rule per member — the same construction as every row the suite carries.
5. Compare with the row set: `campaign_config_configuring_nothing.rs` appears in none of the seven `CountedCensus` entries, so its count is held to its bullets by nothing.
6. Check that the reader needs no change for it: `NUMBER_WORDS` at :34-43 already recognises "two", and `drift` at :158-202 reads both the count and the bullets off whatever source it is handed.
7. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 counted_rule_censuses_state_their_bullets campaign_config_configuring_nothing`: both pass today, confirming that adding the missing row changes no assertion outcome and no response.
