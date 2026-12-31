// SPDX-License-Identifier: CC0-1.0

//! What a suite of this crate that drives ANOTHER service's XML wire needs: the percent-encoder
//! that builds a form body ([`form_encode`]) and the readers that pull one element's text, every
//! occurrence of a repeated one, or a repeated container's blocks out of an XML answer.
//!
//! They live here, ONCE, because a suite that writes its own drifts from the others: an encoder
//! that leaves one more byte literal, or a reader that stops at a different tag, changes what the
//! suite is actually asserting. The suites that read them are the ones driving Amazon S3 beside
//! CodeBuild (`codebuild_s3_build_output.rs` and the suites sharing its harness,
//! `codebuild_s3_source_version_pinning.rs`): they came out of the router's one integration-test
//! target, which links every service crate of the workspace and whose compiled code has to stay
//! inside the link budget, and a service crate's test target cannot reach that target's modules —
//! so what those suites read is restated here, and ONLY what they read.
//!
//! The readers are readers, not an XML parser, and only for documents this emulator itself
//! produced: machine-generated element trees with no comments, no CDATA and no same-name nesting.

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC 3986's
/// unreserved characters (`ALPHA / DIGIT / "-" / "." / "_" / "~"`) literal.
///
/// Byte-wise, so a multi-byte character is escaped byte by byte, which is what the UTF-8 form
/// encoding an AWS SDK sends does.
pub(crate) fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The text of the first `<name>…</name>` element of an XML answer, or `None` when the answer
/// carries no such element.
fn opt_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// [`opt_element`] where the element must be there; panics quoting the whole answer.
pub(crate) fn element(body: &str, name: &str) -> String {
    opt_element(body, name).unwrap_or_else(|| panic!("no <{name}> element in {body}"))
}

/// EVERY `<name …>…</name>` block of an XML answer, in document order.
///
/// For a document that repeats a CONTAINER (`<Version>`, `<DeleteMarker>`, `<Deleted>`): a suite
/// reading one member out of each entry has to scope the read to that entry, or every read finds
/// the first entry's member. The tag matches only where the NAME ends, so `<VersionId>` is not
/// `<Version>`, and the blocks read through this carry no block of the same name inside one.
pub(crate) fn blocks_of<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some((block, tail)) = next_block(rest, &open, &close) {
        found.push(block);
        rest = tail;
    }
    found
}

/// The next `<name …>…</name>` block of `body` and what follows it, or `None` when `body` carries
/// no further one.
///
/// `open` is `<name` and `close` is `</name>`. A tag is this element's only where the NAME ends —
/// at the tag's closing bracket, a `/`, or whitespace before an attribute — so `<VersionId>` is
/// not `<Version>`, and the block runs from the tag's own closing bracket to the matching closing
/// tag.
fn next_block<'a>(body: &'a str, open: &str, close: &str) -> Option<(&'a str, &'a str)> {
    let mut rest = body;
    while let Some(at) = rest.find(open) {
        let after = &rest[at + open.len()..];
        match after.chars().next() {
            Some(next) if next == '>' || next == '/' || next.is_whitespace() => {
                let (_, inner) = after.split_once('>')?;
                return inner.split_once(close);
            }
            _ => rest = after,
        }
    }
    None
}

/// The text of EVERY `<name>…</name>` element of an XML answer, in document order, with the five
/// entities this emulator's XML serializer escapes decoded back — so a value that is itself a
/// document (an attribute carrying JSON, a policy) compares as the service wrote it rather than as
/// its escaping.
pub(crate) fn elements(body: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        found.push(unescape(&after[..end]));
        rest = &after[end + close.len()..];
    }
    found
}

/// The five entities an XML serializer escapes, decoded back. `&amp;` LAST, so a value that
/// carried a literal `&lt;` is not turned into a `<`.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
