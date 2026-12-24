Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: a6a4859003dd0f6ff3ccb12914ad1c8108b22a0c

# A caller-fabricated nextToken carrying the listing's own tag is honoured as an arbitrary start key instead of the refusal page_start_bound's own rule promises

_Filed: 2026-12-19T01:40:21Z_
_Operation: ListClusters | Class: pagination_

> _Note: this issue was identified against the code base at commit `a6a4859003dd0f6ff3ccb12914ad1c8108b22a0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated read of this crate reads its cursor through the one shared helper `state::page_start_bound`, whose doc states the rule it implements: a token the listing itself issued names the inclusive start key, and "any other token — one a caller made up" is "a refused request, a `ValidationException` (HTTP 400), rather than an arbitrary start key or a silently empty page."

The codec under that doc cannot tell a token the service issued from one a caller built. `encode_page_token` is `hex(tag || key)` with no authenticator over the cursor, and `decode_page_token` accepts any value whose only properties are (a) it is lowercase hex and (b) the decoded bytes begin with this listing's tag. Both halves are fixed, public constants of this crate (`CLUSTERS_PAGE_TOKEN_TAG = "docdb-elastic/clusters#"`), so a caller can produce a value that passes both checks for ANY key it likes.

The result is exactly the two outcomes the doc under the helper says a made-up token must not produce:

* `nextToken = hex("docdb-elastic/clusters#" + <ARN of some cluster>)` is honoured as an arbitrary start key — the page resumes at a position this listing never offered;
* `nextToken = hex("docdb-elastic/clusters#zzzz")` names no record at all, so `page_of` ranges from a key past every stored ARN and the request is answered HTTP 200 with an empty `clusters` array and no `nextToken` — the silently empty page the same sentence disclaims.

The same helper and the same tag scheme serve `ListClusterSnapshots` (`CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG`) and `ListPendingMaintenanceActions` (`PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG`), so all three listings admit a fabricated cursor the same way; it is filed once against the first operation whose handler calls the helper.

The crate's existing cursor tests deliberately enumerate "every form a forged or foreign token takes" — not hex at all, hex of an untagged payload, hex of a near-miss tag, non-UTF-8 hex, odd-length hex, a digit dropped, a re-spelled (upper-cased) issued cursor — and none of those rows carries the listing's OWN tag with a key the service never issued, which is the one form the codec admits.

## Evidence

The rule the helper's own doc states — `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs:838-844`:

```
/// Every list operation reads its cursor the same way, so the rule lives here once: a
/// `nextToken` THIS listing issued ([`encode_page_token`] under the same `tag`) names
/// the key the page starts at, INCLUSIVE, and any other token — one a caller made up, or
/// one a sibling listing of this service handed out, which names no position in this
/// listing's collection — is a refused request, a `ValidationException` (HTTP 400),
/// rather than an arbitrary start key or a silently empty page. A request naming no token
/// starts at the first key the store holds.
```

The code under it, which checks only hex spelling and the tag prefix — `src/state.rs:826-833`:

```
pub fn decode_page_token(tag: &str, token: &str) -> Option<String> {
    let bytes = ::hex::decode(token).ok()?;
    if ::hex::encode(&bytes) != token {
        return None;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    decoded.strip_prefix(tag).map(str::to_string)
}
```

The mint it is paired with carries no authenticator over the cursor — `src/state.rs:812-814`:

```
pub fn encode_page_token(tag: &str, next_key: &str) -> String {
    ::hex::encode(format!("{tag}{next_key}").as_bytes())
}
```

and both halves a caller needs are fixed public constants — `src/state.rs:796`:

```
pub const CLUSTERS_PAGE_TOKEN_TAG: &str = "docdb-elastic/clusters#";
```

What the decoded value then becomes, unconditionally, is the walk's inclusive start bound — `src/state.rs:851-852`:

```
        Some(token) => decode_page_token(tag, token)
            .map(std::ops::Bound::Included)
```

reached from `src/ops/list_clusters.rs:165-166`:

```
        let first = state::page_start_bound(state::CLUSTERS_PAGE_TOKEN_TAG, input.next_token.as_deref())
            .map_err(ListClustersErrorModeled::ValidationException)?;
```

Test coverage that exists and what it omits — `tests/all/pagination_cursor_rule.rs:18-23` claims the tables "span every form a forged or foreign token takes ... a token that is not hex at all, hex of an untagged payload, hex of a near-miss tag, hex that is not UTF-8, odd-length hex, an issued cursor with a digit dropped, and an issued cursor re-spelled", and the table at `tests/all/pagination_cursor_rule.rs:199-219` is exactly those rows (e.g. `("hex of a near-miss tag", ::hex::encode(b"docdb-elastic/snapshots#arn:aws:docdb-elastic:::cluster/abc"))` — a tag no listing uses). `tests/all/maintenance_and_restore.rs:573` likewise only tries `["not-a-token", "6e6f742d612d746f6b656e"]`, both untagged. The unit test `a_cursor_is_honoured_only_in_the_spelling_its_mint_produces` (`src/state.rs:2217`) covers re-spellings alone. No test sends the listing's own tag with an unissued key.

## Steps to Reproduce

1. Start the emulator and create three clusters: POST /cluster with clusterName=alpha/beta/gamma, authType=PLAIN_TEXT, adminUserName=admin, adminUserPassword=Secret123!, shardCapacity=2, shardCount=1. Note each clusterArn.
2. Compute a token the service never issued but that carries the listing's own tag: hex of the ASCII bytes of `docdb-elastic/clusters#zzzz` (i.e. `646f6364622d656c61737469632f636c757374657273237a7a7a7a`).
3. GET /clusters?nextToken=646f6364622d656c61737469632f636c757374657273237a7a7a7a — expected, per state.rs:838-844, HTTP 400 ValidationException "NextToken must be a pagination token this service issued."; actual HTTP 200 with `{"clusters":[]}` and no nextToken — the silently empty page the rule disclaims.
4. Compute hex of `docdb-elastic/clusters#` concatenated with the clusterArn of the SECOND cluster and GET /clusters?nextToken=<that hex> — actual HTTP 200 whose page begins at that cluster, i.e. an arbitrary start key the listing never offered.
5. Repeat step 3 against GET /cluster-snapshots with hex of `docdb-elastic/cluster-snapshots#zzzz` and against GET /pending-actions with hex of `docdb-elastic/pending-maintenance-actions#zzzz`: both are likewise answered 200 instead of the refusal, because all three read their cursor through the same helper.
