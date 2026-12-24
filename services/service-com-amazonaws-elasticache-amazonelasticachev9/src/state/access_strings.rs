// SPDX-License-Identifier: CC0-1.0

//! The ACL rule list a `User$AccessString` carries: what this service ACCEPTS as one,
//! and the EXPANDED form it stores and reports it in.
//!
//! `AccessString` is "Access permissions string used for this user", written in the
//! Valkey / Redis OSS ACL syntax, and the model constrains it with `@pattern "\S"`
//! alone — so the grammar of a rule list, the bound on the one the store keeps, the
//! sentence a list this service cannot read is refused with, and the two permissions
//! the engine holds a default for all live here, in one place both write paths
//! (`CreateUser` and `ModifyUser`) and the cache's own socket read the same rules from.

/// How long an access string the store keeps, in characters.
///
/// The model constrains `AccessString` with `@pattern "\S"` alone and
/// `ModifyUser$AppendAccessString` "adds additional user permissions to the
/// access string" a user already has, so the stored rule list grows from call to
/// call and nothing in the model bounds it. This is therefore the emulator's OWN
/// bound on the store, for the reason [`crate::state::CLUSTER_QUOTA`] gives: it sits far above
/// any rule list an emulator serves, and it is what stops one user's permissions
/// growing without end.
pub const MAX_ACCESS_STRING_LEN: usize = 8192;

/// How the service words the refusal of a rule list it cannot read.
///
/// ONE fixed sentence, whatever is wrong with the list and whichever member
/// carried it: the service states that the access string as a whole is not one,
/// and names neither the member nor the token that is not a rule, so nothing of
/// the request is read back out of the refusal. It is borrowed rather than built,
/// so a caller cannot compose anything into it.
pub const ACCESS_STRING_INVALID: &str = "The access-string is invalid.";

/// Why `access_string` is not an access string, or `None` when it is one.
///
/// The model constrains `AccessString` only with `@pattern "\S"` — any string
/// carrying a non-space character passes the boundary validator — so the rule
/// list itself is parsed here, and a request naming something that is not an ACL
/// rule is refused instead of being stored as a permission set the engine could
/// never apply ([`ACCESS_STRING_INVALID`] is how that refusal reads). The caller
/// maps the refusal onto its own modelled `InvalidParameterValueException`.
///
/// Every way a rule list can fail this test is the SAME condition — the access
/// string is not one this service accepts — so all of them are refused with the
/// one sentence [`ACCESS_STRING_INVALID`] holds, which carries no part of the
/// request: neither the rule that offended nor the member it arrived on is
/// reported, and a caller therefore does not say which member it is checking.
///
/// A SELECTOR — the Redis OSS 7 / Valkey form `(+get ~key1)` — is one rule that
/// carries a rule list of its own, so it is read as a parenthesised group whose
/// inner rules are checked by the same per-rule test. A group that is never
/// closed is refused.
pub fn access_string_rejection(access_string: &str) -> Option<&'static str> {
    // Checked before the list is walked: the length is the one thing about a
    // rule list a caller can grow without end (see [`MAX_ACCESS_STRING_LEN`]),
    // and it bounds the work the walk below does.
    if access_string.chars().count() > MAX_ACCESS_STRING_LEN {
        return Some(ACCESS_STRING_INVALID);
    }
    // Every refusal below is the same one sentence, so the walk only has to
    // decide WHETHER the list is a rule list.
    let mut rules = 0usize;
    // The selector being read, once its `(` has been seen and before its `)`.
    let mut selector: Option<String> = None;
    for token in access_string.split_whitespace() {
        if let Some(group) = selector.as_mut() {
            group.push(' ');
            group.push_str(token);
            if !token.ends_with(')') {
                continue;
            }
            let group = selector.take().unwrap_or_default();
            if !is_selector(&group) {
                return Some(ACCESS_STRING_INVALID);
            }
            rules += 1;
            continue;
        }
        if token.starts_with('(') {
            if token.ends_with(')') && token.len() > 1 {
                if !is_selector(token) {
                    return Some(ACCESS_STRING_INVALID);
                }
                rules += 1;
            } else {
                selector = Some(token.to_string());
            }
            continue;
        }
        if !is_access_rule(token) {
            return Some(ACCESS_STRING_INVALID);
        }
        rules += 1;
    }
    // A selector whose `)` never arrived, and a string that names no rule at
    // all, are the same condition as a rule the engine does not know: neither is
    // an access string the service can apply.
    if selector.is_some() || rules == 0 {
        return Some(ACCESS_STRING_INVALID);
    }
    None
}

/// True when `group` is a selector: a parenthesised, non-empty rule list, every
/// rule of which is one [`is_access_rule`] accepts.
fn is_selector(group: &str) -> bool {
    let Some(inner) = group
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return false;
    };
    let mut rules = inner.split_whitespace().peekable();
    rules.peek().is_some() && rules.all(is_access_rule)
}

/// The ACL rules that state a rule list's COMMAND BASELINE outright: whether the
/// user starts from every command allowed or every command denied.
///
/// `allcommands` and `nocommands` are the engine's own aliases for `+@all` and
/// `-@all` — they are in [`ACCESS_STRING_KEYWORDS`] for that reason — so a rule
/// list naming any of the four has already said where its command rules start
/// from. Matched case-insensitively, as the engine reads its rule names.
const ACCESS_STRING_COMMAND_BASELINE: [&str; 4] = ["+@all", "-@all", "allcommands", "nocommands"];

/// The baseline term the normalised form carries when the request named none: a
/// new user is created with every command denied, so the expanded rule list
/// starts by denying them all and the rules that follow are what it grants back.
pub const ACCESS_STRING_DENY_ALL: &str = "-@all";

/// The ACL rules that state the USER STATE outright: whether the user may be
/// authenticated at all. Matched case-insensitively, as the engine reads its rule
/// names.
const ACCESS_STRING_USER_STATE: [&str; 2] = ["on", "off"];

/// The user-state term the normalised form carries when the request named none:
/// a user the engine has just had a whole rule list applied to is DISABLED until
/// a rule of that list enables it, so the expanded list states that state
/// outright, exactly as it states its command baseline.
pub const ACCESS_STRING_DISABLED: &str = "off";

/// True when `rule` states the command baseline — see
/// [`ACCESS_STRING_COMMAND_BASELINE`].
fn is_command_baseline(rule: &str) -> bool {
    ACCESS_STRING_COMMAND_BASELINE
        .iter()
        .any(|baseline| rule.eq_ignore_ascii_case(baseline))
}

/// True when `rule` states the user state — see [`ACCESS_STRING_USER_STATE`].
fn is_user_state(rule: &str) -> bool {
    ACCESS_STRING_USER_STATE
        .iter()
        .any(|state| rule.eq_ignore_ascii_case(state))
}

/// True when `rule` grants or revokes a command or a command category (`+get`,
/// `-@admin`): the rules whose effect depends on the baseline they start from.
fn is_command_rule(rule: &str) -> bool {
    (rule.starts_with('+') || rule.starts_with('-')) && is_access_rule(rule)
}

/// An access string as the service STORES and REPORTS it: the EXPANDED rule
/// list, which states both of the permissions the engine holds a default for —
/// the user's own state and its command baseline — explicitly.
///
/// A Valkey / Redis OSS user the engine has just had a whole rule list applied to
/// is DISABLED and has no permissions at all — every command denied — and the
/// rules of an access string are applied on top of that starting point, so the
/// expanded form states what the list itself left to that starting point:
///
/// * the USER STATE: a list naming neither `on` nor `off`
///   ([`ACCESS_STRING_USER_STATE`]) carries the disabled term
///   ([`ACCESS_STRING_DISABLED`]) in front of its rules, which is where the state
///   term of a rendered rule list sits;
/// * the COMMAND BASELINE: a list that grants commands without saying where it
///   starts from carries the deny-all term ([`ACCESS_STRING_DENY_ALL`]) before
///   its command rules, while one that already states its baseline
///   ([`ACCESS_STRING_COMMAND_BASELINE`]) keeps the baseline it stated. The term
///   goes in immediately before the FIRST command rule, so the rules it governs
///   follow it, and at the end of a list that names no command rule, whose whole
///   command baseline it then is.
///
/// Nothing else is changed: no other rule is added, removed or reordered, and a
/// selector (`(+get ~key1)`) is one rule of the list it sits in, so both defaults
/// of the list are decided by the rules AROUND it and the selector's own rules are
/// kept exactly as sent. Beyond that only the whitespace between rules is
/// normalised.
pub fn canonical_access_string(access_string: &str) -> String {
    let mut rules: Vec<&str> = access_string.split_whitespace().collect();
    // Where the deny-all term goes, if it is needed at all: before the first
    // command rule of the list ITSELF, so a command rule inside a selector —
    // which governs that selector alone — does not decide it.
    let mut first_command = None;
    // Whether the list STATED each of the two defaults itself. A selector's own
    // rules state neither: they govern that selector alone.
    let mut states_baseline = false;
    let mut states_user_state = false;
    let mut inside_selector = false;
    for (index, rule) in rules.iter().enumerate() {
        if inside_selector {
            inside_selector = !rule.ends_with(')');
            continue;
        }
        if rule.starts_with('(') {
            inside_selector = !(rule.ends_with(')') && rule.len() > 1);
            continue;
        }
        if is_user_state(rule) {
            states_user_state = true;
        }
        if is_command_baseline(rule) {
            // The request said where its command rules start from, so the
            // command half of the expanded form is the list as sent.
            states_baseline = true;
        } else if first_command.is_none() && is_command_rule(rule) {
            first_command = Some(index);
        }
    }
    if !states_baseline {
        rules.insert(first_command.unwrap_or(rules.len()), ACCESS_STRING_DENY_ALL);
    }
    // The state term opens a rendered rule list, so it goes in front of every
    // rule the list carries.
    if !states_user_state {
        rules.insert(0, ACCESS_STRING_DISABLED);
    }
    rules.join(" ")
}

/// The ACL rule keywords a Valkey / Redis OSS access string may carry on their
/// own — the rules that take no argument.
///
/// `AccessString` is "Access permissions string used for this user", written in
/// the engine's own ACL syntax (the syntax `DEFAULT_USER_ACCESS_STRING` is one
/// example of), and the engine's keyword rules are the catalog below. Rules that
/// take an argument (`~`/`%`/`&` patterns and `+`/`-` command rules) are
/// recognised by [`is_access_rule`] instead.
const ACCESS_STRING_KEYWORDS: [&str; 14] = [
    "on",
    "off",
    "nopass",
    "resetpass",
    "allkeys",
    "allchannels",
    "allcommands",
    "nocommands",
    "resetkeys",
    "resetchannels",
    "clearselectors",
    "reset",
    "sanitize-payload",
    "skip-sanitize-payload",
];

/// True when `rule` is one rule of a Valkey / Redis OSS ACL rule list:
///
/// * a keyword from [`ACCESS_STRING_KEYWORDS`];
/// * a key pattern `~<glob>`, or a read/write-qualified one `%R~`/`%W~`/`%RW~`;
/// * a pub/sub channel pattern `&<glob>`;
/// * a command rule `+<command>` / `-<command>`, or a category rule
///   `+@<category>` / `-@<category>`.
///
/// A selector (`(+get ~key1)`) is a rule list in parentheses rather than a
/// single rule, so [`access_string_rejection`] groups it and checks its inner
/// rules through here.
fn is_access_rule(rule: &str) -> bool {
    if ACCESS_STRING_KEYWORDS.contains(&rule) {
        return true;
    }
    // A key or channel pattern: the glob itself is any non-empty run of
    // non-whitespace, because the engine matches it verbatim.
    if let Some(glob) = rule.strip_prefix('~').or_else(|| rule.strip_prefix('&')) {
        return !glob.is_empty();
    }
    // `%RW~<glob>`: the qualifier is a non-empty run of `R`/`W` before the `~`.
    if let Some(rest) = rule.strip_prefix('%') {
        let Some((qualifier, glob)) = rest.split_once('~') else {
            return false;
        };
        return !qualifier.is_empty()
            && qualifier
                .bytes()
                .all(|byte| byte.eq_ignore_ascii_case(&b'r') || byte.eq_ignore_ascii_case(&b'w'))
            && !glob.is_empty();
    }
    let Some(rest) = rule
        .strip_prefix('+')
        .or_else(|| rule.strip_prefix('-'))
    else {
        return false;
    };
    match rest.strip_prefix('@') {
        // A category name: letters and hyphens (`@read`, `@sanitize-payload`).
        Some(category) => {
            !category.is_empty()
                && category
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || byte == b'-')
        }
        // A command, optionally one subcommand of it (`+config|get`).
        None => {
            rest.starts_with(|first: char| first.is_ascii_alphabetic())
                && rest
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'|' || byte == b'-')
        }
    }
}
