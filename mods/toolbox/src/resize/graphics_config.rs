//! Writes `WindowResize.Width` x `Height` into the game's `GraphicsConfig.xml` as the windowed
//! resolution, so the game opens at that size. The game reads the file when it starts, so a
//! launch that has read it already picks the size up on the next one.

use std::path::PathBuf;

use shared::logger;

use crate::config;

const BOM: [u8; 2] = [0xFF, 0xFE];
const WIDTH_TAG: &str = "Resolution-WindowScreenWidth";
const HEIGHT_TAG: &str = "Resolution-WindowScreenHeight";

pub fn run() {
    let resize = config::get().window_resize.clone();
    if resize.width <= 0 || resize.height <= 0 {
        return;
    }
    let Some(appdata) = std::env::var_os("APPDATA") else {
        logger::error("GraphicsConfig: APPDATA is not set.");
        return;
    };
    let path = PathBuf::from(appdata).join("EldenRing").join("GraphicsConfig.xml");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) => {
            logger::error(&format!("GraphicsConfig: could not read the file: {err}."));
            return;
        }
    };
    // The game writes the file as UTF-16 LE, without a byte order mark.
    let Some(text) = decode_utf16_le(&bytes) else {
        logger::error("GraphicsConfig: the file is not UTF-16.");
        return;
    };
    let Some(updated) = with_window_size(&text, resize.width, resize.height) else {
        logger::error("GraphicsConfig: the window size entries were not found.");
        return;
    };
    if updated == text {
        logger::log("GraphicsConfig: the window size was set already.");
        return;
    }
    match std::fs::write(&path, encode_utf16_le(&updated, bytes.starts_with(&BOM))) {
        Ok(()) => logger::log(&format!(
            "GraphicsConfig: window size set to {}x{}.",
            resize.width, resize.height
        )),
        Err(err) => logger::error(&format!("GraphicsConfig: could not write the file: {err}.")),
    }
}

fn decode_utf16_le(bytes: &[u8]) -> Option<String> {
    let body = bytes.strip_prefix(&BOM).unwrap_or(bytes);
    let units: Vec<u16> =
        body.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16(&units).ok()
}

fn encode_utf16_le(text: &str, with_bom: bool) -> Vec<u8> {
    let mut bytes = if with_bom { BOM.to_vec() } else { Vec::new() };
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

fn with_window_size(xml: &str, width: i32, height: i32) -> Option<String> {
    let xml = with_value(xml, WIDTH_TAG, width)?;
    with_value(&xml, HEIGHT_TAG, height)
}

fn with_value(xml: &str, tag: &str, value: i32) -> Option<String> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&format!("</{tag}>"))?;
    Some(format!("{}{value}{}", &xml[..start], &xml[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<config><Resolution-WindowScreenWidth>800</Resolution-WindowScreenWidth>\
<Resolution-WindowScreenHeight>450</Resolution-WindowScreenHeight>\
<Resolution-FullScreenWidth>2560</Resolution-FullScreenWidth></config>";

    #[test]
    fn only_the_window_size_changes() {
        let updated = with_window_size(XML, 2560, 1080).unwrap();
        assert!(updated.contains("<Resolution-WindowScreenWidth>2560<"));
        assert!(updated.contains("<Resolution-WindowScreenHeight>1080<"));
        assert!(updated.contains("<Resolution-FullScreenWidth>2560<"));
    }

    #[test]
    fn a_file_without_the_entries_is_refused() {
        assert_eq!(with_window_size("<config></config>", 800, 450), None);
    }

    #[test]
    fn utf16_round_trips_with_and_without_the_byte_order_mark() {
        for with_bom in [true, false] {
            let bytes = encode_utf16_le("<a>é</a>", with_bom);
            assert_eq!(bytes.starts_with(&BOM), with_bom);
            assert_eq!(decode_utf16_le(&bytes).as_deref(), Some("<a>é</a>"));
        }
    }
}
