Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: f13e93b2baf486d1d3cc6a8b64a3db47495c5164

# A fabricated NextToken is accepted as a page position instead of being refused, so a listing silently reports a mis-started or empty page

_Filed: 2026-12-16T15:34:37Z_
_Operation: ListApplications | Class: pagination_

> _Note: this issue was identified against the code base at commit `f13e93b2baf486d1d3cc6a8b64a3db47495c5164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All six paginated listings of this crate decode `NextToken` through the one shared codec `crate::state::decode_cursor`, whose doc states it answers `None` "when the token was not minted by this service", and every list handler repeats that rule in a comment: "A token this service did not mint names no position, so it is refused rather than silently read as 'from the beginning'". The code does not implement that rule. `decode_cursor` is `String::from_utf8(::hex::decode(token).ok()?).ok()`, which succeeds for ANY even-length hexadecimal string that decodes to UTF-8 — the vast majority of strings a caller can send in a member whose model pattern is `.*` (len 1..1000). Such a token was not minted by this service, yet it is accepted and used verbatim as the inclusive start key of the page.

The consequence is not a refusal and not "the first page again": the handler filters the store by `*id >= from` against a key that names no stored record, so the caller gets HTTP 200 carrying an arbitrary suffix of the collection — and, for a start key that sorts after every stored key, an EMPTY `Applications` list with no `NextToken`, i.e. a success report stating the account holds no applications while it holds several. That is an error turned into a success, on the exact input the quoted comment says is refused.

The same codec serves `ListApplications`, `ListDataIntegrations`, `ListEventIntegrations`, `ListApplicationAssociations`, `ListDataIntegrationAssociations` and `ListEventIntegrationAssociations`, so all six behave this way, and because the cursor is the bare store key in hex, a `NextToken` minted by ONE listing is also accepted by another (an application UUID handed to `ListEventIntegrations` becomes a name start key) instead of being rejected as a position in a different collection. This is filed on `ListApplications` because that is the listing whose own test states the rule.

The encode side carries the same unmet claim: `encode_cursor`'s doc says hex is used "so a caller cannot read structure into the token and has nothing to build one from: a `NextToken` is opaque", while `::hex::encode` of the plain store key is a reversible encoding a caller can both read (hex-decode yields the UUID or name) and author.

## Evidence

The shared codec and the rule it claims — `src/state.rs:1350-1354`:

    /// The inclusive start key a cursor minted by [`encode_cursor`] carries, or
    /// `None` when the token was not minted by this service.
    pub fn decode_cursor(token: &str) -> Option<String> {
        String::from_utf8(::hex::decode(token).ok()?).ok()
    }

and the opacity claim on the encode side, `src/state.rs:1343-1348`:

    /// Hex of the key rather than the key itself, so a caller cannot read structure
    /// into the token and has nothing to build one from: a `NextToken` is opaque and
    /// only ever travels back unchanged.
    pub fn encode_cursor(name: &str) -> String {
        ::hex::encode(name.as_bytes())
    }

The handler comment that states the rule, and the code under it that only refuses an undecodable token — `src/ops/list_applications.rs:158-181`:

        // The cursor is an inclusive start key over the identity this service minted, which
        // is what the store holds an application under: ... A token this service did not mint names no
        // position, so it is refused rather than silently read as "from the beginning" —
        // exactly as the other listings of this service refuse one.
        let start_at = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(crate::state::decode_cursor(token).ok_or_else(|| {
                ListApplicationsErrorModeled::InvalidRequestException(InvalidRequestException {
                    message: Some("The specified NextToken is not valid.".to_string()),
                })
            })?),
        };
        ...
        let mut remaining = state
            .applications
            .iter()
            .filter(|(id, _)| start_at.as_ref().is_none_or(|from| *id >= from))

The identical block, with the identical comment, in the other five listings: `src/ops/list_data_integrations.rs:157-171`, `src/ops/list_event_integrations.rs:154-168`, `src/ops/list_application_associations.rs:174-188`, `src/ops/list_data_integration_associations.rs:170-184`, `src/ops/list_event_integration_associations.rs:162-176`.

Test coverage — the test states the rule in full but exercises only the three shapes the codec happens to reject, `tests/all/applications.rs:953-973`:

    /// A `NextToken` this service did not mint names no position, so it is REFUSED rather than read
    /// as "from the beginning", which would silently report the first page again.
    #[tokio::test]
    async fn a_listing_token_this_service_did_not_mint_is_refused() {
        ...
        for (label, token) in [
            ("text that is not hexadecimal at all", "not-a-token"),
            ("hexadecimal of an odd width", "abc"),
            ("hexadecimal of bytes that are no utf-8", "ff"),
        ] {

No case sends an even-length hex string that decodes to text (e.g. `6161`, `7a`), which is the class the handler accepts, so nothing pins the permissive behaviour. The same three-case table is repeated at `tests/all/data_integrations.rs:810-813`, `tests/all/event_integrations.rs:645-648` and `:1105-1111`, `tests/all/application_associations.rs:310-313`, `tests/all/data_integration_associations.rs:908-912`.

## Steps to Reproduce

1. POST /applications three times with distinct Namespace/Name pairs (each answers 200 with a minted Id).
2. GET /applications?nextToken=not-a-token — observe HTTP 400 InvalidRequestException "The specified NextToken is not valid.", the behaviour tests/all/applications.rs:956 pins.
3. GET /applications?nextToken=7a — `7a` is hex for "z", a token this service never minted. Observe HTTP 200 with an EMPTY "Applications" list and no NextToken (every minted UUID id sorts before "z"), although three applications exist. Expected per src/state.rs:1351 and src/ops/list_applications.rs:161-163: the token names no position, so it is refused.
4. GET /applications?nextToken=6161 (hex for "aa") — observe HTTP 200 carrying only the applications whose minted id sorts at or after "aa", an arbitrary suffix of the collection rather than a refusal.
5. Repeat with GET /dataIntegrations?nextToken=7a, GET /eventIntegrations?nextToken=7a, GET /applications/{id}/associations?nextToken=7a, GET /dataIntegrations/{id}/associations?nextToken=7a and GET /eventIntegrations/{name}/associations?nextToken=7a — all six share src/state.rs:1352 and answer 200.
6. Take a real NextToken from a paged GET /applications (hex of an application UUID) and send it as GET /eventIntegrations?nextToken=<that token> — it is accepted as a name start key instead of being rejected as a cursor of another collection.
