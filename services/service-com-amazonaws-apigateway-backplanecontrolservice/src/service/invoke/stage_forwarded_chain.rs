// SPDX-License-Identifier: CC0-1.0

//! The forwarded chain a stage's front end states about a request, which is part of the
//! request the web ACL in front of that stage inspects.
//!
//! A stage is reached through a front end that terminates the viewer's connection and
//! carries the request onward, and such a hop states where it took the request from in the
//! request's forwarded-for header: AWS documents its edges as appending the viewer's address
//! to the end of that header's value, and adding the header where the viewer included none.
//! That happens before the web ACL associated with the stage inspects the request — which is
//! why a forwarded-IP rule statement over that header has something to read on a request the
//! viewer sent without one — so the chain is part of what a rule statement reads, what a
//! record of the request reports and what `GetSampledRequests` answers for it.

use super::waf_edge;

/// `headers` as the web ACL in front of a stage inspects them: the address the front end
/// accepted the connection from stated at the END of the request's forwarded chain.
///
/// The chain a viewer sent travels on, with that address appended to it, so the position a
/// statement's forwarded-IP configuration names still indexes the entries the viewer wrote
/// ahead of it; a viewer that sent no such header has one whose single entry is that
/// address, which is why such a request is judged on the address the stage took it from
/// rather than on a `FallbackBehavior`.
///
/// The address is appended to the LAST field of that name the request carries, rather than
/// stated as a field of its own, because a forwarded chain is one comma-separated list: a
/// reader of the inspected request reads one chain whether or not the viewer wrote the
/// header. A field the viewer sent EMPTY carries no entry at all, so the address becomes
/// its whole value.
pub(super) fn stated(
    mut headers: Vec<(String, String)>,
    connection_source: &str,
) -> Vec<(String, String)> {
    let stated = headers
        .iter_mut()
        .rfind(|(name, _)| name.eq_ignore_ascii_case(waf_edge::FORWARDED_FOR_HEADER));
    match stated {
        Some((_, chain)) if !chain.trim().is_empty() => {
            chain.push_str(", ");
            chain.push_str(connection_source);
        }
        Some((_, chain)) => {
            chain.clear();
            chain.push_str(connection_source);
        }
        None => headers.push((
            waf_edge::FORWARDED_FOR_HEADER.to_string(),
            connection_source.to_string(),
        )),
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address the front end accepted the connection from in these cases.
    const SOURCE: &str = "127.0.0.1";

    /// One row: the headers the viewer sent, and the ones the web ACL then inspects.
    struct Row {
        case: &'static str,
        sent: &'static [(&'static str, &'static str)],
        inspected: &'static [(&'static str, &'static str)],
    }

    /// The rows span what the rule generalises over: whether the viewer wrote the header at
    /// all, how many entries it wrote in it, how many fields it wrote it in, the case it
    /// spelled the name in, and whether the field it wrote carries an entry at all.
    const ROWS: &[Row] = &[
        Row {
            case: "a viewer that wrote no forwarded-for header at all",
            sent: &[("host", "api.example.com")],
            inspected: &[
                ("host", "api.example.com"),
                ("x-forwarded-for", "127.0.0.1"),
            ],
        },
        Row {
            case: "a viewer that claimed one address of its own",
            sent: &[("x-forwarded-for", "203.0.113.9")],
            inspected: &[("x-forwarded-for", "203.0.113.9, 127.0.0.1")],
        },
        Row {
            case: "a viewer that claimed a chain of several addresses",
            sent: &[("x-forwarded-for", "203.0.113.9, 198.51.100.7")],
            inspected: &[("x-forwarded-for", "203.0.113.9, 198.51.100.7, 127.0.0.1")],
        },
        Row {
            case: "a viewer that wrote the header in two fields: the address joins the last",
            sent: &[
                ("x-forwarded-for", "203.0.113.9"),
                ("x-forwarded-for", "198.51.100.7"),
            ],
            inspected: &[
                ("x-forwarded-for", "203.0.113.9"),
                ("x-forwarded-for", "198.51.100.7, 127.0.0.1"),
            ],
        },
        Row {
            case: "a viewer that spelled the header name in another case",
            sent: &[("X-Forwarded-For", "203.0.113.9")],
            inspected: &[("X-Forwarded-For", "203.0.113.9, 127.0.0.1")],
        },
        Row {
            case: "a viewer whose forwarded-for field carries no entry at all",
            sent: &[("x-forwarded-for", "")],
            inspected: &[("x-forwarded-for", "127.0.0.1")],
        },
        Row {
            case: "a viewer whose forwarded-for field carries nothing but spacing",
            sent: &[("x-forwarded-for", "  ")],
            inspected: &[("x-forwarded-for", "127.0.0.1")],
        },
    ];

    /// RULE: see the module docs — the front end states the address it accepted the
    /// connection from at the end of the chain the viewer wrote, and as the whole chain of a
    /// viewer that wrote none.
    #[test]
    fn the_front_end_states_the_address_it_took_the_request_from_in_the_chain() {
        for row in ROWS {
            let case = row.case;
            let sent: Vec<(String, String)> = row
                .sent
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect();
            let expected: Vec<(String, String)> = row
                .inspected
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect();
            let actual = stated(sent, SOURCE);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the inspected headers {expected:?}, got {actual:?}"
            );
        }
    }
}
