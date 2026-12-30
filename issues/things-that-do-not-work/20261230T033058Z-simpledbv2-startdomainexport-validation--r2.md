Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52

# The 2009-04-15 version gate reads a PRESENT-but-empty (or blank-padded) Version as a stated version, refusing NoSuchVersion where its own doc says the request is served

_Filed: 2026-12-30T03:30:58Z_
_Operation: StartDomainExport | Class: validation_

> _Note: this issue was identified against the code base at commit `59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The Amazon SimpleDB 2009-04-15 surface this crate serves beside the three modelled export operations gates every action on the `Version` form field. `answer()` reads that field raw: `parameters.value(VERSION_PARAMETER)` answers `Some("")` for a field the request carries with no characters (`Version=`, or a bare `Version`), and `Some(" 2009-04-15 ")` for one padded with blanks, so both are compared against `API_VERSION`, both disagree with it, and both are refused HTTP 400 `NoSuchVersion` — for the empty one with the sentence "The requested version () is not valid.", an assertion about a version the caller never stated.

Two things in this crate say that is wrong.

1. The doc comment directly above the gate states the opposite rule for a request that states no version: "A request naming NO version has stated nothing to disagree with and is served as this API's own version, which is the only one here." A field carrying no characters states no version, so such a request must be served (the action it names is this API's own, and this API serves exactly one version).

2. The SAME function already applies that reading to the sibling field beside it: `Action` is trimmed by the caller and an empty one is `MissingAction` — "there is no call to judge" — never an `InvalidAction ""`. So inside one function an empty `Action` is read as "not supplied" while an empty `Version` is read as a supplied value that is wrong. Every other field of this wire that decides something is read the same normalising way: `named_action` (trim, empty = None), `signature_version_2::named` ("an empty credential field presents nothing"), `parameters::is_true` (trims) and `domains::page_size` (`requested.trim().parse()`). The version gate is the one reader of this wire that does neither the trim nor the empty-is-absent normalisation.

Consequence on the wire: a client that always emits the `Version` field and leaves it empty when unset, or that picks it up from a config value with a trailing newline/space, has every call of this API (CreateDomain, PutAttributes, DeleteDomain, ...) refused 400 NoSuchVersion. Since `CreateDomain` on this wire is the only way a SimpleDB domain comes to exist for `StartDomainExport` to export ("a domain created here is a domain StartDomainExport can export", src/service/sdb_query_api/domains.rs:7-9), such a client cannot reach the export lifecycle at all.

## Evidence

The gate, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api.rs:280-287 — the empty Action is "not supplied", the empty Version is a stated value:

        if action.is_empty() {
            return Err(envelope::missing_action());
        }
        if let Some(version) = parameters.value(VERSION_PARAMETER) {
            if version != API_VERSION {
                return Err(envelope::no_such_version(version));
            }
        }

The rule stated immediately above it, sdb_query_api.rs:269-272:

    /// The version is checked next and for every action: a request naming a version no
    /// Amazon SimpleDB API declares is for an API this endpoint does not serve, whatever
    /// action it goes on to name. A request naming NO version has stated nothing to
    /// disagree with and is served as this API's own version, which is the only one here.

That a present-but-empty field really arrives as `Some("")`: `QueryParameters::value` hands back the decoded field verbatim — parameters.rs:69-74:

    pub fn value(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

and the framework's form decoder keeps a valueless/empty field as an empty value, vendor/smithy-schema-server/src/query.rs (cited, not to be changed): "A pair with no `=` is treated as a key with an empty value."

The sentence the refusal then states, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/envelope.rs:132-138:

    pub fn no_such_version(version: &str) -> QueryApiError {
        QueryApiError {
            status: CLIENT_ERROR_STATUS,
            code: "NoSuchVersion",
            message: format!("The requested version ({version}) is not valid."),

— i.e. "The requested version () is not valid." for a field that stated nothing.

The sibling readers of this same wire that DO normalise, all in this crate:

* sdb_query_api.rs:186-192 — `fn named_action(...) { parameters.value(ACTION_PARAMETER).map(str::trim).filter(|action| !action.is_empty()) }`, documented "The `Action` the request names, trimmed, or `None` when it names none.";
* sdb_query_api/signature_version_2.rs:264-271 — "The value of `name`, trimmed, or `None` when the request carries no such parameter or carries it empty — an empty credential field presents nothing.";
* sdb_query_api/parameters.rs:152-154 — `is_true` trims before comparing;
* sdb_query_api/domains.rs:188 — `let size: usize = requested.trim().parse().map_err(|_| refusal())?;`.

Test coverage: the empty-field reading is pinned for `Action` and for every credential field, and nowhere for `Version`. tests/all/sdb_action_less_request.rs:150-156 pins an empty Action as MissingAction:

        Row {
            case: "an Action field the request carries empty",
            ...
            parameters: vec![("Action", ""), ("Version", API_VERSION)],
        },

under the suite rule at sdb_action_less_request.rs:5-10 ("a request that supplies none is refused in THIS API's own error document: HTTP 400 `MissingAction`"), and tests/all/sdb_empty_credential_fields.rs:6-11 states the general reading for this wire: "on that wire a credential parameter carrying no characters — empty, or nothing but blanks — states nothing, so the request is judged as the request it is, one that did not carry that parameter at all". `rg 'Version=' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` finds no row carrying an empty or blank-padded `Version`: every row sends `("Version", API_VERSION)` or a concrete other version (`"2007-11-07"`, `"2011-06-15"`, `"2011-01-01"`), so neither answer above fails anything today.

## Steps to Reproduce

1. Stand up the emulator and POST to the sdb endpoint's root path with the form body `Action=CreateDomain&Version=&DomainName=a-domain` (the `Version` field present and empty).
2. Expected per the rule stated at src/service/sdb_query_api.rs:269-272 ("A request naming NO version has stated nothing to disagree with and is served as this API's own version") and per the same function's reading of an empty `Action` (line 280): the request is served — HTTP 200 `<CreateDomainResponse …>`.
3. Actual: HTTP 400 in this API's error document with `<Code>NoSuchVersion</Code>` and `<Message>The requested version () is not valid.</Message>` — a sentence asserting the request stated a version, which it did not.
4. Repeat with the field blank-padded: `Action=CreateDomain&Version=%202009-04-15%20&DomainName=a-domain`. Actual: the same 400 `NoSuchVersion`, although `Action` in the very same request is compared trimmed (sdb_query_api.rs:186-192, :249) and every other decision-making field of this wire is read trimmed (signature_version_2.rs:264-271, parameters.rs:152-154, domains.rs:188).
5. Contrast: POST `Action=&Version=2009-04-15` — the empty sibling field is read as "not supplied" and answers 400 `MissingAction`, "No action was supplied with this request.", pinned by tests/all/sdb_action_less_request.rs:150-156.
