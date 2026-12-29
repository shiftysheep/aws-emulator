Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 73269aeb957a23ada58a31e2031c6a04e7ccb3d3

# The domain record's changed_at stamp is written three ways: two writers take the request's instant, create_domain draws a clock of its own

_Filed: 2026-12-29T02:29:53Z_
_Operation: StartDomainExport | Class: maintainability_

> _Note: this issue was identified against the code base at commit `73269aeb957a23ada58a31e2031c6a04e7ccb3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Domain.changed_at` is the one timestamp this crate's domain registry carries, and the rule for it is stated once in the field's own doc: it is "when it was created, or when the last write landed", and it is what `DomainMetadata` publishes as `Timestamp`. That rule is implemented three times in this crate, and the copies have already drifted.

The two item writers in `src/state/simpledb_domains.rs` are HANDED the instant the request is answered at (`now: SystemTime`) and stamp it: `put_item_attributes` (:331-337, stamp at :365) and `delete_item_attributes` (:375-381, stamps at :387 and :417). The query surface draws that one instant once per request and threads it down (`src/service/sdb_query_api.rs:248` under the doc "ONE instant answers the whole request", :243).

The third writer, `ComAmazonawsSimpledbv2Simpledbv2State::create_domain` (`src/state.rs:556-565`), takes no instant at all and calls `SystemTime::now()` itself inside the insert. So the dispatch hands `PutAttributes`/`DeleteAttributes` the request's instant (`sdb_query_api.rs:311, 316`) while `CreateDomain` is dispatched without it (`sdb_query_api.rs:310`, handler `sdb_query_api/domains.rs:36-47`), and the created domain's `changed_at` — the figure `DomainMetadata` reports as "the moment the metadata it answers with was true" — is a SECOND clock reading taken after the one that answers the request, not that instant. The same second reading is taken on the `StartDomainExport` path, where `insert_export` re-registers the exported domain (`src/state.rs:739`) from a handler that already has `now` on hand and threads it everywhere else (`src/ops/start_domain_export.rs:232, 273, 366, 432`).

Three spellings of one stamp is what lets this drift: the two that take a parameter can never disagree with the request, the one that reads the clock always can, and nothing in the crate holds them together. The fix is mechanical — give `create_domain` the `now: SystemTime` its two sibling writers already take, pass `serve`'s one instant from the `CreateDomain` handler, the export record's own `requested_at` from `insert_export`, and one `SystemTime::now()` from `Default` (`src/state.rs:520-539`), where reading the clock is correct because no request is being answered. No response changes and no existing assertion moves (the only `Timestamp` assertion is that it parses as Epoch seconds).

## Evidence

The rule, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/simpledb_domains.rs:130-136:

    /// The instant this domain's contents last changed: when it was created, or when the
    /// last write landed. It is what `DomainMetadata` reports as the moment the metadata
    /// it answers with was true, so a domain nothing has written to since reports the
    /// same instant on every read.
    pub fn changed_at(&self) -> SystemTime {

Copy 1 and 2 — handed the request's instant, simpledb_domains.rs:331-337 and :365:

    pub fn put_item_attributes(
        &mut self,
        domain_name: &str,
        item_name: &str,
        writes: &[AttributeWrite],
        now: SystemTime,
    ) -> Result<(), WriteRefusal> {
    ...
        domain.changed_at = now;

and simpledb_domains.rs:375-381 / :417 (`delete_item_attributes(..., now: SystemTime)` ... `domain.changed_at = now;`).

Copy 3 — draws its own clock, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:556-565:

    pub fn create_domain(&mut self, domain_name: &str) -> bool {
        if self.domains.contains_key(domain_name) {
            return true;
        }
        if self.domains.len() >= simpledb_domains::MAX_DOMAINS {
            return false;
        }
        self.domains
            .insert(domain_name.to_string(), Domain::new(SystemTime::now()));

where `Domain::new` is documented against the instant it is GIVEN, simpledb_domains.rs:121-128:

    /// An empty domain, recorded as having last changed at `now` — the instant it was
    /// created, which is when its (empty) metadata was first true.
    pub(super) fn new(now: SystemTime) -> Self {

The seam that draws the one instant, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:243-250:

    /// ONE instant answers the whole request, and ONE request id names it in both the
    /// document and the response header.
    pub fn serve(&self, req: &RtRequest, ctx: &OperationContext<'_>) -> RtResponse {
        let request_id = ::service_common::query_error_envelope::new_request_id();
        let parameters = QueryParameters::of(req);
        let now = SystemTime::now();

and the dispatch that gives it to two of the three state-writing actions and not to the third, sdb_query_api.rs:310-316:

            ServedAction::CreateDomain => self.create_domain(parameters, request_id),
            ServedAction::DeleteAttributes => self.delete_attributes(parameters, now, request_id),
    ...
            ServedAction::PutAttributes => self.put_attributes(parameters, now, request_id),

The second call site, reached from this operation's handler — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:739 inside `insert_export`:

        let _ = self.create_domain(&export.domain_name);

called from services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:432 (`if !store.insert_export(record) {`) in a handler that already holds the request's instant (`let now = ::std::time::SystemTime::now();`, :232) and threads it to every other stamp it makes (`store.settle_all(now)`, :273; `StoredExport::moves_due_from(now)`, :366; `requested_at: now`, :373).

Test coverage that the fix must leave green: services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/simpledb_query_api.rs:722-725 asserts only the FORM of the figure —

    assert!(
        text_of(&filled, "Timestamp").is_some_and(|stamp| stamp.parse::<u64>().is_ok()),
        "case a written domain: the metadata timestamp is Epoch seconds, got {filled}"
    );

and tests/all/export_items_count.rs:141-147 reads `DomainMetadata` only for its counts, so neither pins which clock reading the stamp came from.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/simpledb_domains.rs and note that both writers of `Domain.changed_at` take the instant as a parameter: `put_item_attributes(..., now: SystemTime)` (:331-337) stamping at :365, and `delete_item_attributes(..., now: SystemTime)` (:375-381) stamping at :387 and :417.
2. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:556-565 and note the third writer, `create_domain`, takes no instant and calls `SystemTime::now()` itself — although `Domain::new`'s own doc (simpledb_domains.rs:121-123) describes the value as the instant it is given.
3. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:243-250 and :310-316: `serve` draws ONE instant per request under the doc "ONE instant answers the whole request", and the dispatch passes it to `PutAttributes`/`DeleteAttributes` but not to `CreateDomain`.
4. Follow the second call site: src/state.rs:739 (`let _ = self.create_domain(&export.domain_name);` inside `insert_export`), reached from src/ops/start_domain_export.rs:432, in a handler whose own instant (`now`, :232) is already threaded into every other stamp it writes (:273, :366, :373).
5. Confirm nothing pins the divergence: `rg 'Timestamp' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` returns only simpledb_query_api.rs:723, which asserts the figure parses as Epoch seconds, so the third spelling can keep drifting without a test failing.
