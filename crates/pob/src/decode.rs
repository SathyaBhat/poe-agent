//! PoB share code to XML document.

use std::io::Read as _;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flate2::read::ZlibDecoder;

use crate::xml::PobDocument;

/// Decompressed size limit, so a hostile code can't expand without bound.
const MAX_XML_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("not valid base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("not valid zlib data: {0}")]
    Zlib(#[from] std::io::Error),
    #[error("decompressed build is larger than {} MiB", MAX_XML_BYTES / 1024 / 1024)]
    TooLarge,
    #[error("not a PoB build document: {0}")]
    Xml(#[from] quick_xml::DeError),
}

/// Decodes a PoB share code (URL-safe base64 over zlib-compressed XML).
pub fn decode(code: &str) -> Result<PobDocument, DecodeError> {
    from_xml(&decode_xml(code)?)
}

/// Parses PoB XML that is already decoded.
///
/// Path of Building 2 writes `<PathOfBuilding2>` as the root and no `gameId`, so the game is
/// taken from the root element when the attribute is missing.
pub fn from_xml(xml: &str) -> Result<PobDocument, DecodeError> {
    let mut doc: PobDocument = quick_xml::de::from_str(xml)?;
    if doc.game_id.is_empty() && xml.contains("<PathOfBuilding2") {
        doc.game_id = "PoE2".to_owned();
    }
    Ok(doc)
}

/// The XML text inside a share code.
pub fn decode_xml(code: &str) -> Result<String, DecodeError> {
    // Accept both alphabets, any padding and stray whitespace.
    let cleaned: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '=')
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            other => other,
        })
        .collect();
    let compressed = URL_SAFE_NO_PAD.decode(cleaned)?;
    let mut xml = String::new();
    let read = ZlibDecoder::new(compressed.as_slice())
        .take(MAX_XML_BYTES + 1)
        .read_to_string(&mut xml)?;
    if read as u64 > MAX_XML_BYTES {
        return Err(DecodeError::TooLarge);
    }
    Ok(xml)
}

/// Encodes XML as a share code, the reverse of [`decode_xml`].
pub fn encode(xml: &str) -> String {
    use std::io::Write as _;

    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(xml.as_bytes()).unwrap();
    URL_SAFE_NO_PAD.encode(encoder.finish().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_both_alphabets() {
        let xml = "<PathOfBuilding><Build level=\"90\" className=\"Witch\"/></PathOfBuilding>";
        let code = encode(xml);
        assert_eq!(decode_xml(&code).unwrap(), xml);
        let standard = code.replace('-', "+").replace('_', "/") + "==\n";
        assert_eq!(decode_xml(&standard).unwrap(), xml);
        assert_eq!(decode(&code).unwrap().build.class_name, "Witch");
    }

    #[test]
    fn path_of_building_2_is_detected_from_the_root_element() {
        let poe2 = "<PathOfBuilding2><Build level=\"44\" className=\"Witch\"/></PathOfBuilding2>";
        assert_eq!(from_xml(poe2).unwrap().game_id, "PoE2");
        let poe1 = "<PathOfBuilding><Build level=\"44\" className=\"Witch\"/></PathOfBuilding>";
        assert_eq!(from_xml(poe1).unwrap().game_id, "");
        let tagged = "<PathOfBuilding gameId=\"PoE2\"><Build/></PathOfBuilding>";
        assert_eq!(from_xml(tagged).unwrap().game_id, "PoE2");
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(decode("!!!"), Err(DecodeError::Base64(_))));
        assert!(matches!(decode("aGVsbG8"), Err(DecodeError::Zlib(_))));
        assert!(matches!(
            decode(&encode("not xml at all <")),
            Err(DecodeError::Xml(_))
        ));
    }
}
