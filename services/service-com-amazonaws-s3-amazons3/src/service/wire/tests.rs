// SPDX-License-Identifier: CC0-1.0

use super::*;

#[test]
fn the_path_read_off_a_request_is_the_one_it_addressed() {
    // Every address decision of this module is taken from this one reader, so the rows
    // differ along the FORM the URI arrives in and along what the parts of it that are
    // not the request target happen to carry: the origin form a server request arrives
    // in, the absolute form, a query, a query whose own value spells a URI, an object key
    // that spells one, and an authority with no path at all.
    let rows: [(&str, &str, &str, &str); 9] = [
        ("the origin form", "/bucket/key", "/bucket/key", ""),
        ("the origin form with a query", "/bucket/key?acl", "/bucket/key", "acl"),
        ("the service root", "/", "/", ""),
        (
            "a query whose value spells a URI",
            "/bucket/key?website-redirect=http://alias/evil",
            "/bucket/key",
            "website-redirect=http://alias/evil",
        ),
        (
            "a key that spells a URI",
            "/bucket/https://alias/evil",
            "/bucket/https://alias/evil",
            "",
        ),
        (
            "the absolute form",
            "https://s3.us-east-1.amazonaws.com/bucket/key",
            "/bucket/key",
            "",
        ),
        (
            "the absolute form with a query",
            "https://s3.us-east-1.amazonaws.com/bucket/key?uploads",
            "/bucket/key",
            "uploads",
        ),
        (
            "an authority with no path",
            "https://s3.us-east-1.amazonaws.com",
            "/",
            "",
        ),
        (
            "an authority with no path and a query",
            "https://s3.us-east-1.amazonaws.com?list-type=2",
            "/",
            "list-type=2",
        ),
    ];
    for (case, uri, path, query) in rows {
        assert_eq!(
            request_path(uri),
            path,
            "case {case:?}: expected the path {path:?} of {uri:?}, got {:?}",
            request_path(uri)
        );
        assert_eq!(
            request_query(uri),
            query,
            "case {case:?}: expected the query {query:?} of {uri:?}, got {:?}",
            request_query(uri)
        );
    }
}
