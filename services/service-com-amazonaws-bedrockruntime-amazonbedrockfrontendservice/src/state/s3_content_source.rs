// SPDX-License-Identifier: CC0-1.0

//! Resolving a content block whose source is an Amazon S3 LOCATION against the
//! object store, before any turn is composed for it.
//!
//! A Converse-API document, image or video block carries its payload either
//! inline (`source.bytes`) or by reference (`source.s3Location`, an object URI
//! plus the optional id of the account that owns the bucket). The two are the
//! same content to the model: a client that passes a large attachment by
//! reference is asking for the very same request to be served, so the object the
//! URI addresses is READ here and the retrieved bytes take exactly the path
//! inline bytes take — the media-type check over the payload the block declared
//! ([`super::media_type`]), the prompt accounting of what it holds
//! ([`super::attached_content`]) and the turn composed from the conversation.
//! Nothing downstream of this point can tell which form the request used, which
//! is the whole point.
//!
//! The object is read out of the Amazon S3 emulator's own store on the shared
//! engine — the SAME store `PutObject` writes and `GetObject` reads — so a block
//! resolves against exactly what a client of that service would read back, and
//! the guard of this service's store is never held while the object store's is
//! taken (every caller resolves before it takes its own).
//!
//! A location whose object CANNOT be read resolves to nothing, and a turn served
//! for it would be an answer grounded in material the model never saw: the
//! request is refused with the caller's own modelled `ValidationException`,
//! naming the location that could not be read ([`unreadable_source_message`]),
//! before a turn is composed, logged or metered.

use ::service_com_amazonaws_s3_amazons3 as s3;

use crate::ops::types::{
    ContentBlock, DocumentSource, ImageSource, Message, S3Location, ToolResultContentBlock,
    VideoSource,
};

/// The most bytes ONE located source resolves to.
///
/// The EMULATOR's ceiling on what one content block pulls into memory: the
/// Converse API takes a video of up to a gigabyte from an object store, and a
/// request carrying several such blocks would otherwise decide how much this
/// process holds at once. A larger object resolves to its leading bytes, which is
/// what every reader of a payload here looks at anyway — the type it announces
/// and, for an image, the geometry its header states.
pub const MAX_RESOLVED_SOURCE_BYTES: usize = 25 * 1024 * 1024;

/// The most bytes ONE REQUEST resolves, over every located source it carries.
///
/// The ceiling above bounds one block; this one bounds their sum, because a block
/// is a hundred bytes of request that addresses an object of any size, so the
/// number of them a conversation carries would otherwise multiply what one call
/// holds. It is the size of the largest payload the API takes inline, so a request
/// that passes its attachments by reference pulls in no more than one that carries
/// them. Each source resolves to as much of itself as the budget still holds.
pub const MAX_RESOLVED_REQUEST_BYTES: usize = MAX_RESOLVED_SOURCE_BYTES;

/// What a request naming a location this account cannot read is refused with.
///
/// Amazon Bedrock's own fixed text for this refusal class, reproduced here: it is
/// the whole message, naming neither the location nor which block carried it, so
/// the wording is the entire requirement. The refusal is the REQUEST's, not the
/// model's: no turn was served for it, so it carries no model-side envelope.
pub const UNREADABLE_S3_SOURCE_MESSAGE: &str = "Provided S3Location not found";

/// The submitted conversation with every located source resolved to the bytes it
/// addresses, or `None` when the conversation names no location at all and is
/// therefore already resolved.
///
/// `Err` carries the refusal sentence for the first location that could not be
/// read ([`UNREADABLE_S3_SOURCE_MESSAGE`]); the caller answers it with its own
/// modelled `ValidationException` (400).
/// Every Converse-API surface — the two conversation surfaces and the token count
/// they publish the same accounting as — resolves through here, so none of them
/// can read a located attachment differently from another.
///
/// Call it with no store of this service held: the object store's own guard is
/// taken here.
pub fn resolve_messages<Eng: Send + Sync + 'static>(
    engine: &Eng,
    messages: Option<&Vec<Message>>,
) -> Result<Option<Vec<Message>>, String> {
    let Some(messages) = messages else {
        return Ok(None);
    };
    if !messages
        .iter()
        .flat_map(|message| message.content.iter())
        .any(carries_located_source)
    {
        return Ok(None);
    }
    let mut resolved = messages.clone();
    // What is left of the request's own ceiling, spent as the sources are read in
    // the order the conversation carries them.
    let mut budget = MAX_RESOLVED_REQUEST_BYTES;
    for message in &mut resolved {
        for block in &mut message.content {
            resolve_block(engine, block, &mut budget)?;
        }
    }
    Ok(Some(resolved))
}

/// Whether one content block carries a source that still has to be read out of
/// the object store.
fn carries_located_source(block: &ContentBlock) -> bool {
    match block {
        ContentBlock::Image(image) => matches!(image.source, ImageSource::s3Location(_)),
        ContentBlock::Document(document) => {
            matches!(document.source, DocumentSource::s3Location(_))
        }
        ContentBlock::Video(video) => matches!(video.source, VideoSource::s3Location(_)),
        ContentBlock::toolResult(result) => result.content.iter().any(|content| match content {
            ToolResultContentBlock::Image(image) => {
                matches!(image.source, ImageSource::s3Location(_))
            }
            ToolResultContentBlock::Document(document) => {
                matches!(document.source, DocumentSource::s3Location(_))
            }
            ToolResultContentBlock::Video(video) => {
                matches!(video.source, VideoSource::s3Location(_))
            }
            _ => false,
        }),
        _ => false,
    }
}

/// Resolve every located source ONE content block carries, wherever the block
/// carries media: a turn's own attachment, or one a `toolResult` carries back.
fn resolve_block<Eng: Send + Sync + 'static>(
    engine: &Eng,
    block: &mut ContentBlock,
    budget: &mut usize,
) -> Result<(), String> {
    match block {
        ContentBlock::Image(image) => resolve_image(engine, &mut image.source, budget),
        ContentBlock::Document(document) => {
            resolve_document(engine, &mut document.source, budget)
        }
        ContentBlock::Video(video) => resolve_video(engine, &mut video.source, budget),
        ContentBlock::toolResult(result) => {
            for content in &mut result.content {
                match content {
                    ToolResultContentBlock::Image(image) => {
                        resolve_image(engine, &mut image.source, budget)?
                    }
                    ToolResultContentBlock::Document(document) => {
                        resolve_document(engine, &mut document.source, budget)?
                    }
                    ToolResultContentBlock::Video(video) => {
                        resolve_video(engine, &mut video.source, budget)?
                    }
                    _ => {}
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// One image source, read into the bytes its location addresses.
fn resolve_image<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &mut ImageSource,
    budget: &mut usize,
) -> Result<(), String> {
    let ImageSource::s3Location(location) = source else {
        return Ok(());
    };
    let bytes = read_located_object(engine, location, budget)?;
    *source = ImageSource::Bytes(bytes);
    Ok(())
}

/// One document source, the same way.
fn resolve_document<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &mut DocumentSource,
    budget: &mut usize,
) -> Result<(), String> {
    let DocumentSource::s3Location(location) = source else {
        return Ok(());
    };
    let bytes = read_located_object(engine, location, budget)?;
    *source = DocumentSource::Bytes(bytes);
    Ok(())
}

/// One video source, the same way.
fn resolve_video<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &mut VideoSource,
    budget: &mut usize,
) -> Result<(), String> {
    let VideoSource::s3Location(location) = source else {
        return Ok(());
    };
    let bytes = read_located_object(engine, location, budget)?;
    *source = VideoSource::Bytes(bytes);
    Ok(())
}

/// The bytes the object `location` holds, as much of them as `budget` still
/// allows, or the refusal sentence for a location this account cannot read.
///
/// Unreadable is one answer however it came about — a URI that addresses no
/// object, a bucket this account never created, a key that was never written, a
/// key whose current version is a delete marker, or no object store mounted
/// beside this service at all — because what the model would have read is absent
/// in every one of those cases.
///
/// The bytes are COPIED out of the store under its own guard and the guard is
/// released before anything else happens, and never more of them than the two
/// ceilings above allow, so what one request holds is bounded whatever it
/// addresses.
fn read_located_object<Eng: Send + Sync + 'static>(
    engine: &Eng,
    location: &S3Location,
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    let refused = || UNREADABLE_S3_SOURCE_MESSAGE.to_string();
    let (bucket, key) = object_location(&location.uri).ok_or_else(refused)?;
    let store = s3::state::service_state(engine).ok_or_else(refused)?;
    let held = store.lock();
    let body = held
        .bucket(bucket)
        .and_then(|bucket| bucket.object(key))
        .map(|object| object.body.clone())
        .ok_or_else(refused)?;
    drop(held);
    let read = body
        .len()
        .min(MAX_RESOLVED_SOURCE_BYTES)
        .min(*budget);
    *budget -= read;
    body.slice(0, read).read_whole().ok_or_else(refused)
}

/// The bucket and the key one `s3Location.uri` addresses.
///
/// The member is "an object URI starting with `s3://`"
/// (`smithy_query(query="doc",shape="S3Location",member="uri")`), so it addresses
/// ONE object: a value naming no key addresses a bucket rather than an object and
/// resolves to nothing.
fn object_location(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.trim().strip_prefix("s3://")?;
    let (bucket, key) = rest.split_once('/')?;
    (!bucket.is_empty() && !key.is_empty()).then_some((bucket, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a located source addresses one object of one bucket, and a value that
    /// addresses no object at all addresses nothing.
    #[test]
    fn a_located_source_addresses_one_object() {
        for (case, uri, expected) in [
            ("a bucket and a key", "s3://notes/ledger.txt", Some(("notes", "ledger.txt"))),
            (
                "a key of several segments",
                "s3://notes/2026/03/ledger.txt",
                Some(("notes", "2026/03/ledger.txt")),
            ),
            ("surrounding whitespace", "  s3://notes/ledger.txt  ", Some(("notes", "ledger.txt"))),
            ("a bucket alone", "s3://notes", None),
            ("a bucket with a trailing separator", "s3://notes/", None),
            ("another scheme", "https://notes.example/ledger.txt", None),
            ("no bucket", "s3:///ledger.txt", None),
            ("nothing at all", "", None),
        ] {
            let located = object_location(uri);
            assert_eq!(
                located, expected,
                "case {case:?}: expected {expected:?} for {uri:?}, got {located:?}"
            );
        }
    }

    /// RULE: a located source that addresses no object at all is as unreadable as one
    /// whose object is absent — the refusal is the same sentence for both.
    #[test]
    fn a_source_that_addresses_no_object_is_unreadable() {
        let engine = ::engine::InMemoryEngine::new();
        for (case, uri) in [
            ("a bucket alone", "s3://notes"),
            ("another scheme", "https://notes.example/ledger.txt"),
            (
                "an object of an engine carrying no object store beside this service",
                "s3://notes/ledger.txt",
            ),
        ] {
            let mut budget = MAX_RESOLVED_REQUEST_BYTES;
            let refusal = read_located_object(
                &engine,
                &S3Location {
                    uri: uri.to_string(),
                    bucket_owner: None,
                },
                &mut budget,
            );
            assert_eq!(
                (refusal.err().as_deref(), budget),
                (Some(UNREADABLE_S3_SOURCE_MESSAGE), MAX_RESOLVED_REQUEST_BYTES),
                "case {case:?}: expected the refusal for {uri:?} and an unspent budget, got a \
                 readable object"
            );
        }
    }
}
