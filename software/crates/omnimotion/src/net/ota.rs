//! The pure half of over-the-air updates: parsing the upload request, and
//! checking the body before anything is erased, as an ESP32-S3 app image or,
//! page by page, as the NVS image `tools/pack_web.py` writes for the web
//! partition.

use crate::net::http::{parse_head, RequestError};

/// ESP-IDF app images start with this byte.
pub const IMAGE_MAGIC: u8 = 0xE9;
/// `chip_id` in the extended image header, which espflash fills in.
pub const ESP32S3_CHIP_ID: u16 = 9;
const IMAGE_HEADER_LEN: usize = 24;
const CHIP_ID_OFFSET: usize = 12;

const UPLOAD_PATH: &str = "/ota";
const WEB_UPLOAD_PATH: &str = "/web";

/// One NVS page, which is one flash sector.
pub const PAGE_LEN: usize = 4096;
/// A page is either written, FULL or ACTIVE with version `0xFE`, or still erased.
const STATE_EMPTY: u32 = 0xFFFF_FFFF;
const STATE_FULL: u32 = 0xFFFF_FFFC;
const STATE_ACTIVE: u32 = 0xFFFF_FFFE;
const VERSION_OFFSET: usize = 8;
const VERSION: u8 = 0xFE;

/// What an authorized upload carries, and its length in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upload {
    /// An app image for the inactive slot.
    App(usize),
    /// A web partition image from `pack_web.py`.
    Web(usize),
}

impl Upload {
    pub fn length(self) -> usize {
        match self {
            Self::App(length) | Self::Web(length) => length,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    TooShort,
    NotAnImage,
    WrongChip(u16),
}

pub fn check_image_header(bytes: &[u8]) -> Result<(), ImageError> {
    let header = bytes.get(..IMAGE_HEADER_LEN).ok_or(ImageError::TooShort)?;
    if header[0] != IMAGE_MAGIC {
        return Err(ImageError::NotAnImage);
    }
    let chip = u16::from_le_bytes([header[CHIP_ID_OFFSET], header[CHIP_ID_OFFSET + 1]]);
    if chip != ESP32S3_CHIP_ID {
        return Err(ImageError::WrongChip(chip));
    }
    Ok(())
}

pub fn is_nvs_page(page: &[u8]) -> bool {
    if page.len() != PAGE_LEN {
        return false;
    }
    let state = u32::from_le_bytes([page[0], page[1], page[2], page[3]]);
    match state {
        STATE_EMPTY => true,
        STATE_FULL | STATE_ACTIVE => page[VERSION_OFFSET] == VERSION,
        _ => false,
    }
}

/// Parses the head of a `POST /ota` or `POST /web` request and returns the
/// target with the body length. The image is streamed straight to flash, so
/// chunked bodies are refused: the length has to be known before the first
/// erase.
pub fn parse_upload(head: &[u8], token: &str) -> Result<Upload, RequestError> {
    let head = parse_head(head)?;
    let target = match head.path {
        UPLOAD_PATH => Upload::App,
        WEB_UPLOAD_PATH => Upload::Web,
        _ => return Err(RequestError::NotFound),
    };
    if head.method != "POST" {
        return Err(RequestError::MethodNotAllowed);
    }
    if !head.has_key(token.as_bytes()) {
        return Err(RequestError::Unauthorized);
    }
    Ok(target(head.body_length()?))
}
