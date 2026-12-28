// SPDX-License-Identifier: CC0-1.0

//! What the INTELLIGENT-THREAT rule groups inspect: the bot a request's client identifies
//! itself as, and the credentials a login request carries.
//!
//! # The rule
//!
//! Two of the advanced managed rule groups inspect something no rule NAME states, so the
//! inspection each of their rules performs is read here rather than off the published name
//! ([`super::ManagedInspection::of_rule_name`]):
//!
//! * The Bot Control group DETECTS the bot a request comes from and labels the request
//!   with what it recognised — a `bot:category:…` label for the kind of bot and a
//!   `signal:…` label for a property of the client — and its rules then act on those
//!   labels, which is why the group publishes each of them among the labels it both adds
//!   and consumes (`crate::state::MANAGED_RULE_GROUP_CATALOGUE`'s Bot Control entry, whose
//!   rules carry the label each acts on). The detection runs when the group runs, before
//!   its rules, so a rule keyed on a label sees it — and so does a rule of the WEB ACL
//!   that runs after the group, which is how a published bot label drives an action of the
//!   caller's own choosing.
//! * The account-takeover and account-creation-fraud groups inspect the LOGIN or
//!   registration request their own configuration points them at: the path
//!   (`AWSManagedRulesATPRuleSet$LoginPath`, `AWSManagedRulesACFPRuleSet$CreationPath`) and
//!   the fields of its payload that carry the credentials
//!   (`RequestInspection$UsernameField`/`$PasswordField`). A request that is not one of
//!   those is not inspected at all.
//!
//! # What is read, and what is not
//!
//! The bot a client identifies itself AS is read off the `User-Agent` header it sent,
//! which is the one thing about a client's identity a request carries. A detection that
//! needs data this emulator holds none of — which addresses belong to a bot operator's
//! data centre, how a session's requests correlate over time — adds no label, so the rule
//! keyed on it matches nothing, exactly as the data plane leaves every other criterion it
//! cannot evaluate ([`super`]'s module docs). What a request's WAF TOKEN was, on the other
//! hand, is a verdict WAF's own inspection states for every request a token-requiring web
//! ACL decides ([`super::MatchContext::add_token_labels`]), so the Bot Control rules keyed
//! on that verdict act on it like any other rule acting on a label — at the protection
//! level those rules belong to ([`runs_rule`]).

use super::{InspectedRequest, MatchContext};
use crate::ops::types::{ManagedRuleGroupConfig, ManagedRuleGroupStatement};
use crate::state::PublishedManagedRule;

/// The inspection level that runs a group's advanced rules beside its common ones
/// (`InspectionLevel`'s own vocabulary), compared without regard to case like every other
/// enum value a request carries.
const TARGETED_INSPECTION_LEVEL: &str = "TARGETED";

/// Whether `config` configures the Bot Control group at the TARGETED inspection level,
/// which is what puts that group's advanced rules — and the token inspection they act on —
/// in force.
pub(super) fn targeted_bot_control(config: &ManagedRuleGroupConfig) -> bool {
    config
        .aws_managed_rules_bot_control_rule_set
        .as_ref()
        .is_some_and(|bot_control| {
            bot_control
                .inspection_level
                .eq_ignore_ascii_case(TARGETED_INSPECTION_LEVEL)
        })
}

/// Whether the group `managed` runs the published rule `published` for the request it is
/// deciding.
///
/// A rule of the group's TARGETED protection level
/// ([`PublishedManagedRule::is_targeted_level`]) runs only where the group's own
/// configuration states that level: "the targeted level includes all common level rules and
/// adds rules with more advanced inspection"
/// (`AWSManagedRulesBotControlRuleSet$InspectionLevel`), so the common level runs the
/// group's other rules and none of those. Every other rule runs whenever the group does.
pub(super) fn runs_rule(
    managed: &ManagedRuleGroupStatement,
    published: &PublishedManagedRule,
) -> bool {
    !published.is_targeted_level()
        || managed
            .managed_rule_group_configs
            .iter()
            .flatten()
            .any(targeted_bot_control)
}

/// The published slug of the Bot Control group's label namespace, which is what says a
/// managed group IS that group's ([`crate::state::ManagedRuleGroupDescriptor::label_slug`]).
const BOT_CONTROL_LABEL_SLUG: &str = "bot-control";

/// The label the group adds to a request whose client identifies itself as something
/// other than a web browser, as the group publishes it beside its `SignalNonBrowserUserAgent`
/// rule.
const NON_BROWSER_USER_AGENT_LABEL: &str = "signal:non_browser_user_agent";

/// The label the group adds to a request from a browser being DRIVEN rather than used, as
/// it publishes it beside its `SignalAutomatedBrowser` rule.
const AUTOMATED_BROWSER_LABEL: &str = "signal:automated_browser";

/// The product tokens a client that IS a web browser names itself by.
///
/// A browser's `User-Agent` opens with one of these — the historical `Mozilla/5.0` prefix
/// every mainstream browser still sends, or the product token of a browser that sends its
/// own — so a user agent carrying none of them is not a browser's, which is what
/// `SignalNonBrowserUserAgent` reports. Compared lower-cased.
const BROWSER_TOKENS: &[&str] = &[
    "mozilla/",
    "opera/",
    "safari/",
    "chrome/",
    "firefox/",
    "edg/",
    "webkit/",
];

/// The product tokens a DRIVEN browser names itself by: a headless build, an automation
/// driver, or a scripting framework that embeds one.
const AUTOMATED_BROWSER_TOKENS: &[&str] = &[
    "headlesschrome",
    "phantomjs",
    "electron/",
    "puppeteer",
    "playwright",
    "selenium",
    "webdriver",
];

/// Which bot CATEGORY a self-identifying client belongs to, by the product tokens its user
/// agent names itself with.
///
/// The categories are the ones the Bot Control group's own rules act on — one
/// `Category<Name>` rule per `bot:category:<name>` label, as the catalogue publishes them
/// (`crate::state::MANAGED_RULE_GROUP_CATALOGUE`) — and the tokens are the names the
/// clients of each category publish themselves under in the `User-Agent` they send. The
/// list is ordered from the most specific category to the most general one, so a client
/// that is both a scraping framework and an HTTP client is the framework; it is compared
/// against the user agent lower-cased, as a substring, because a user agent carries a
/// version and a comment beside the product token.
///
/// `bot:category:miscellaneous` has no row: it is the category for a bot that identifies
/// itself as nothing in particular, which no published token names.
const BOT_CATEGORIES: &[(&str, &[&str])] = &[
    ("bot:category:advertising", &["adsbot-google", "mediapartners-google", "adbeat"]),
    ("bot:category:archiver", &["ia_archiver", "archive.org_bot", "wayback"]),
    ("bot:category:content_fetcher", &["feedfetcher", "feedly", "rss"]),
    ("bot:category:email_client", &["thunderbird", "microsoft outlook", "mailchimp"]),
    ("bot:category:link_checker", &["linkchecker", "w3c_validator", "brokenlinkcheck"]),
    ("bot:category:monitoring", &["pingdom", "uptimerobot", "site24x7", "statuscake", "newrelicpinger"]),
    ("bot:category:scraping_framework", &["scrapy", "nutch", "httrack", "webharvest"]),
    ("bot:category:search_engine", &["googlebot", "bingbot", "yandexbot", "duckduckbot", "baiduspider", "slurp"]),
    ("bot:category:security", &["nessus", "nikto", "sqlmap", "masscan", "nmap", "zgrab", "openvas"]),
    ("bot:category:seo", &["ahrefsbot", "semrushbot", "mj12bot", "dotbot", "screaming frog"]),
    ("bot:category:social_media", &["facebookexternalhit", "twitterbot", "linkedinbot", "slackbot", "telegrambot", "discordbot", "whatsapp"]),
    (
        "bot:category:http_library",
        &[
            "python-requests",
            "python-urllib",
            "urllib",
            "aiohttp",
            "httpx",
            "httpie",
            "curl/",
            "libcurl",
            "wget",
            "okhttp",
            "apache-httpclient",
            "java/",
            "go-http-client",
            "axios",
            "node-fetch",
            "guzzlehttp",
            "libwww-perl",
            "restsharp",
            "winhttp",
            "powershell",
        ],
    ),
];

/// The labels the group `managed` runs adds to `request` out of its OWN detection, each as
/// the rule specifies it — the group's namespace qualifies them
/// ([`super::managed_namespace`]).
///
/// Empty for every group but the one that detects bots: the other published groups inspect
/// the request through their rules, and this is the one whose rules act on what a detection
/// found before them.
pub(super) fn detection_labels(
    managed: &ManagedRuleGroupStatement,
    request: &InspectedRequest,
) -> Vec<&'static str> {
    let Some(descriptor) = super::catalogued(&managed.vendor_name, &managed.name) else {
        return Vec::new();
    };
    if descriptor.label_slug != BOT_CONTROL_LABEL_SLUG {
        return Vec::new();
    }
    bot_labels(request)
}

/// What the bot detection makes of `request`, read off the `User-Agent` it sent.
///
/// A request carrying NO user agent is labelled with nothing: the detection reads the
/// client's own identification, and a request that sends none identifies itself as nothing
/// — which is what the core rule set's own `NoUserAgent_HEADER` rule is about, not this
/// group's signals.
fn bot_labels(request: &InspectedRequest) -> Vec<&'static str> {
    let Some(user_agent) = request.header("user-agent") else {
        return Vec::new();
    };
    let user_agent = user_agent.to_ascii_lowercase();
    if user_agent.trim().is_empty() {
        return Vec::new();
    }
    let mut labels: Vec<&'static str> = Vec::new();
    if let Some((category, _)) = BOT_CATEGORIES
        .iter()
        .find(|(_, tokens)| tokens.iter().any(|token| user_agent.contains(token)))
    {
        labels.push(category);
    }
    if AUTOMATED_BROWSER_TOKENS
        .iter()
        .any(|token| user_agent.contains(token))
    {
        labels.push(AUTOMATED_BROWSER_LABEL);
    }
    if !BROWSER_TOKENS
        .iter()
        .any(|token| user_agent.contains(token))
    {
        labels.push(NON_BROWSER_USER_AGENT_LABEL);
    }
    labels
}

/// The name of the rule the account-takeover and account-creation-fraud groups report a
/// login or registration request with a credential MISSING by, as both groups publish it.
pub(super) const MISSING_CREDENTIAL_RULE: &str = "SignalMissingCredential";

/// The method such a request is made with: "this page must accept `POST` requests"
/// (`AWSManagedRulesATPRuleSet$LoginPath` and `AWSManagedRulesACFPRuleSet$CreationPath`),
/// so a request of any other method is not the request those groups inspect.
const INSPECTED_METHOD: &str = "POST";

/// The `PayloadType` of a payload written as JSON (`PayloadType`'s own values).
const JSON_PAYLOAD: &str = "JSON";

/// The `PayloadType` of a payload written as an HTML form's fields.
const FORM_ENCODED_PAYLOAD: &str = "FORM_ENCODED";

/// How a configured group reads the credentials of one request: which requests it inspects,
/// and where in their payload the credentials are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LoginInspection {
    /// The path of the endpoint the group inspects (`$LoginPath`, `$CreationPath`).
    path: String,
    /// Whether that path is a regular expression (`$EnableRegexInPath`).
    regex: bool,
    /// How the payload is written, or `None` when the configuration states a form this
    /// emulator cannot read — in which case the inspection reads nothing.
    payload: Option<Payload>,
    /// Where the username is in the payload (`RequestInspection$UsernameField`).
    username: Option<String>,
    /// Where the password is (`RequestInspection$PasswordField`).
    password: Option<String>,
}

/// How the payload of an inspected request is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Payload {
    /// `PayloadType` `JSON`: the field identifiers are JSON pointers, "for the JSON
    /// payload `{"form":{"username":"THE_USERNAME"}}`, the username field specification is
    /// `/form/username`" (`UsernameField$Identifier`).
    Json,
    /// `PayloadType` `FORM_ENCODED`: "for form encoded payload types, use the HTML form
    /// names" (the same member).
    FormEncoded,
}

impl LoginInspection {
    /// How the group `managed` runs reads a login request, or `None` when nothing in its
    /// configuration points it at one.
    ///
    /// The first configuration entry that names such an endpoint decides, because a group
    /// is configured by the entry that belongs to it.
    pub(super) fn of(managed: &ManagedRuleGroupStatement) -> Option<Self> {
        managed
            .managed_rule_group_configs
            .iter()
            .flatten()
            .find_map(Self::of_config)
    }

    /// [`Self::of`] for ONE `ManagedRuleGroupConfig`.
    ///
    /// Three forms, because the model carries three: the account-takeover group's own
    /// settings, the account-creation-fraud group's, and the four flat members that
    /// configured the first of them before those settings existed (`ManagedRuleGroupConfig`'s
    /// `LoginPath`, `PayloadType`, `UsernameField` and `PasswordField`, each "instead of
    /// this setting, provide your configuration under `AWSManagedRulesATPRuleSet`").
    fn of_config(config: &ManagedRuleGroupConfig) -> Option<Self> {
        if let Some(atp) = config.aws_managed_rules_atp_rule_set.as_ref() {
            let inspection = atp.request_inspection.as_ref();
            return Some(Self {
                path: atp.login_path.clone(),
                regex: atp.enable_regex_in_path,
                payload: inspection.and_then(|inspection| Payload::of(&inspection.payload_type)),
                username: inspection
                    .map(|inspection| inspection.username_field.identifier.clone()),
                password: inspection
                    .map(|inspection| inspection.password_field.identifier.clone()),
            });
        }
        if let Some(acfp) = config.aws_managed_rules_acfp_rule_set.as_ref() {
            let inspection = &acfp.request_inspection;
            return Some(Self {
                path: acfp.creation_path.clone(),
                regex: acfp.enable_regex_in_path,
                payload: Payload::of(&inspection.payload_type),
                username: inspection
                    .username_field
                    .as_ref()
                    .map(|field| field.identifier.clone()),
                password: inspection
                    .password_field
                    .as_ref()
                    .map(|field| field.identifier.clone()),
            });
        }
        Some(Self {
            path: config.login_path.clone()?,
            // The flat members carry no regular-expression setting: the path is the path.
            regex: false,
            payload: config.payload_type.as_deref().and_then(Payload::of),
            username: config
                .username_field
                .as_ref()
                .map(|field| field.identifier.clone()),
            password: config
                .password_field
                .as_ref()
                .map(|field| field.identifier.clone()),
        })
    }

    /// Whether the request `cx` is inspecting is a login request with a credential MISSING:
    /// the request the group was pointed at, whose payload carries no value in one of the
    /// fields the configuration named.
    ///
    /// A request to any other path, or made with any other method, is not inspected at all,
    /// so it is never reported — which is what makes the protection cover the endpoint the
    /// configuration names and nothing else.
    pub(super) fn missing_credential(&self, cx: &MatchContext<'_>) -> bool {
        if !self.inspects(cx.request) {
            return false;
        }
        // The body as the web ACL inspects it, which is the ONE reading of it this
        // evaluation has ([`MatchContext::inspected_body`]), already cut to the limit the
        // protected resource's type sets.
        let body = cx.inspected_body().0;
        !(self.supplied(&body, self.username.as_deref())
            && self.supplied(&body, self.password.as_deref()))
    }

    /// Whether the request `request` is the one this configuration points the group at.
    fn inspects(&self, request: &InspectedRequest) -> bool {
        request.method.eq_ignore_ascii_case(INSPECTED_METHOD) && self.addresses(&request.uri_path)
    }

    /// Whether `path` is the endpoint this configuration names.
    ///
    /// "Login paths that start with the path that you provide are considered a match"
    /// (`AWSManagedRulesATPRuleSet$LoginPath`), so a configured path is a PREFIX of the
    /// paths it covers — unless the configuration asked for it to be read as a regular
    /// expression, which is what `$EnableRegexInPath` is for. Such an expression comes from
    /// a request, so it is compiled through the ONE place this service compiles a
    /// caller-supplied expression ([`crate::state::compile_regex`], which bounds the
    /// compiled form and the match cache); one that place will not run matches nothing
    /// rather than being read as literal text.
    fn addresses(&self, path: &str) -> bool {
        if self.regex {
            return crate::state::compile_regex(&self.path)
                .is_some_and(|pattern| pattern.is_match(path.as_bytes()));
        }
        path.to_ascii_lowercase()
            .starts_with(&self.path.to_ascii_lowercase())
    }

    /// Whether the payload `body` carries a value in the field `identifier`.
    ///
    /// `true` for a field the configuration named none of, and for a payload written in a
    /// form this configuration does not state: the inspection then has nothing to read, and
    /// a request is never reported as missing a credential nobody said where to find. A
    /// field that is PRESENT and blank carries no credential, so it counts as missing.
    fn supplied(&self, body: &[u8], identifier: Option<&str>) -> bool {
        let (Some(payload), Some(identifier)) = (self.payload, identifier) else {
            return true;
        };
        payload
            .value(body, identifier)
            .is_some_and(|value| !value.trim().is_empty())
    }
}

impl Payload {
    /// The payload form `declared` names, or `None` for one `PayloadType` does not
    /// declare.
    fn of(declared: &str) -> Option<Self> {
        if declared.eq_ignore_ascii_case(JSON_PAYLOAD) {
            Some(Self::Json)
        } else if declared.eq_ignore_ascii_case(FORM_ENCODED_PAYLOAD) {
            Some(Self::FormEncoded)
        } else {
            None
        }
    }

    /// The value the field `identifier` holds in `body`, or `None` when the payload does
    /// not carry that field at all.
    fn value(self, body: &[u8], identifier: &str) -> Option<String> {
        match self {
            Self::Json => {
                let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
                // A JSON pointer addresses from the document's root, so one written
                // without its leading separator still names the member it spells.
                let pointer = if identifier.starts_with('/') {
                    identifier.to_string()
                } else {
                    format!("/{identifier}")
                };
                document.pointer(&pointer).map(super::json_scalar)
            }
            // A form-encoded payload is written exactly as a query string is, so it is read
            // by the one reading of that syntax this module holds.
            Self::FormEncoded => {
                let body = ::std::str::from_utf8(body).ok()?;
                let field = identifier.trim_start_matches('/');
                super::query_arguments(body)
                    .into_iter()
                    .find(|(name, _)| name == field)
                    .map(|(_, value)| value)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request as the data plane reads one, for the detection below.
    fn request_with(user_agent: Option<&str>) -> InspectedRequest {
        InspectedRequest::of_parts(
            "GET",
            "/prod/orders",
            "",
            user_agent
                .map(|value| vec![("User-Agent".to_string(), value.to_string())])
                .unwrap_or_default(),
            Vec::new(),
            "127.0.0.1",
        )
    }

    /// The detection labels a self-identifying client with the category it belongs to and
    /// with the non-browser signal, a browser with neither, and a request that sends no
    /// user agent with nothing at all.
    #[test]
    fn the_bot_detection_labels_a_request_by_the_client_it_names() {
        let cases: &[(&str, Option<&str>, &[&str])] = &[
            (
                "an HTTP library names itself and is no browser",
                Some("python-requests/2.32.3"),
                &["bot:category:http_library", NON_BROWSER_USER_AGENT_LABEL],
            ),
            (
                "a command line HTTP client is the same category",
                Some("curl/8.7.1"),
                &["bot:category:http_library", NON_BROWSER_USER_AGENT_LABEL],
            ),
            (
                "a search engine's crawler identifies itself inside a browser-shaped agent",
                Some("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)"),
                &["bot:category:search_engine"],
            ),
            (
                "a scraping framework is the framework rather than the library it uses",
                Some("Scrapy/2.11.0 (+https://scrapy.org)"),
                &[
                    "bot:category:scraping_framework",
                    NON_BROWSER_USER_AGENT_LABEL,
                ],
            ),
            (
                "a driven browser carries the automated-browser signal",
                Some("Mozilla/5.0 (X11; Linux x86_64) HeadlessChrome/120.0.0.0 Safari/537.36"),
                &[AUTOMATED_BROWSER_LABEL],
            ),
            (
                "an ordinary browser is labelled with nothing",
                Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15"),
                &[],
            ),
            ("a request that sends no user agent is labelled with nothing", None, &[]),
        ];
        for (case, user_agent, expected) in cases {
            let labelled = bot_labels(&request_with(*user_agent));
            assert_eq!(
                labelled, *expected,
                "case {case:?}: expected the labels {expected:?}, got {labelled:?}"
            );
        }
    }

    /// The endpoint a configured group inspects: a plain path covers the paths that START
    /// with it, a regular expression covers what it matches, and a request of another
    /// method is not inspected at all.
    #[test]
    fn the_configured_endpoint_decides_which_requests_are_inspected() {
        /// One configuration, as a group's own settings would carry it.
        fn inspection(path: &str, regex: bool) -> LoginInspection {
            LoginInspection {
                path: path.to_string(),
                regex,
                payload: Some(Payload::Json),
                username: Some("/username".to_string()),
                password: Some("/password".to_string()),
            }
        }

        let cases: &[(&str, LoginInspection, &str, &str, bool)] = &[
            (
                "the configured path itself",
                inspection("/prod/login", false),
                "POST",
                "/prod/login",
                true,
            ),
            (
                "a path below the configured one",
                inspection("/prod/login", false),
                "POST",
                "/prod/login/step-two",
                true,
            ),
            (
                "a path the configured one is not a prefix of",
                inspection("/prod/login", false),
                "POST",
                "/prod/orders",
                false,
            ),
            (
                "the configured path without the stage prefix",
                inspection("/prod/login", false),
                "POST",
                "/login",
                false,
            ),
            (
                "another method of the configured path",
                inspection("/prod/login", false),
                "GET",
                "/prod/login",
                false,
            ),
            (
                "a regular expression the path matches",
                inspection("^/[a-z]+/login$", true),
                "POST",
                "/prod/login",
                true,
            ),
            (
                "a regular expression the path does not match",
                inspection("^/[a-z]+/login$", true),
                "POST",
                "/prod/orders",
                false,
            ),
        ];
        for (case, login, method, path, inspected) in cases {
            let request = InspectedRequest::of_parts(
                method,
                path,
                "",
                Vec::new(),
                Vec::new(),
                "127.0.0.1",
            );
            assert_eq!(
                login.inspects(&request),
                *inspected,
                "case {case:?}: expected inspected={inspected}, got {}",
                login.inspects(&request)
            );
        }
    }

    /// A payload's credential fields are read where the configuration says they are, in
    /// either of the two forms a payload is written in.
    #[test]
    fn a_configured_field_is_read_out_of_either_payload_form() {
        let cases: &[(&str, Payload, &str, &str, Option<&str>)] = &[
            (
                "a JSON pointer addresses a nested member",
                Payload::Json,
                r#"{"form":{"username":"ada"}}"#,
                "/form/username",
                Some("ada"),
            ),
            (
                "a pointer written without its leading separator names the same member",
                Payload::Json,
                r#"{"username":"ada"}"#,
                "username",
                Some("ada"),
            ),
            (
                "a member the payload does not carry is not there",
                Payload::Json,
                r#"{"username":"ada"}"#,
                "/password",
                None,
            ),
            (
                "a form field is named by the HTML form's own name",
                Payload::FormEncoded,
                "username=ada&password=s3cret",
                "password",
                Some("s3cret"),
            ),
            (
                "a form value arrives percent-encoded",
                Payload::FormEncoded,
                "username=ada+lovelace",
                "username",
                Some("ada lovelace"),
            ),
            (
                "a form field the payload does not carry is not there",
                Payload::FormEncoded,
                "username=ada",
                "password",
                None,
            ),
        ];
        for (case, payload, body, identifier, expected) in cases {
            let read = payload.value(body.as_bytes(), identifier);
            assert_eq!(
                read.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
