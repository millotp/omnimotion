use omnimotion::net::http::RequestError;
use omnimotion::net::ota::{
    check_image_header, is_nvs_page, parse_upload, ImageError, Upload, ESP32S3_CHIP_ID,
    IMAGE_MAGIC, PAGE_LEN,
};

const TOKEN: &str = "secret";

fn image_header(magic: u8, chip: u16) -> [u8; 24] {
    let mut header = [0; 24];
    header[0] = magic;
    header[12..14].copy_from_slice(&chip.to_le_bytes());
    header
}

fn upload(head: &str) -> Result<Upload, RequestError> {
    parse_upload(head.as_bytes(), TOKEN)
}

fn page(state: u32, version: u8) -> Vec<u8> {
    let mut page = vec![0xFF; PAGE_LEN];
    page[0..4].copy_from_slice(&state.to_le_bytes());
    page[8] = version;
    page
}

#[test]
fn only_a_whole_esp32s3_image_header_is_accepted() {
    assert_eq!(
        check_image_header(&image_header(IMAGE_MAGIC, ESP32S3_CHIP_ID)),
        Ok(())
    );
    assert_eq!(
        check_image_header(&image_header(0x7F, ESP32S3_CHIP_ID)),
        Err(ImageError::NotAnImage)
    );
    // 5 is the ESP32-C3.
    assert_eq!(
        check_image_header(&image_header(IMAGE_MAGIC, 5)),
        Err(ImageError::WrongChip(5))
    );
    assert_eq!(
        check_image_header(&[IMAGE_MAGIC; 23]),
        Err(ImageError::TooShort)
    );
}

#[test]
fn authorized_uploads_are_routed_by_path_with_their_length() {
    assert_eq!(
        upload("POST /ota HTTP/1.1\r\nX-API-Key: secret\r\nContent-Length: 1048576"),
        Ok(Upload::App(1_048_576))
    );
    assert_eq!(
        upload("POST /web HTTP/1.1\r\nX-API-Key: secret\r\nContent-Length: 131072"),
        Ok(Upload::Web(131_072))
    );
}

#[test]
fn other_uploads_are_refused() {
    for (head, error) in [
        (
            "POST /ota HTTP/1.1\r\nX-API-Key: secreT\r\nContent-Length: 10",
            RequestError::Unauthorized,
        ),
        (
            "POST /ota HTTP/1.1\r\nContent-Length: 10",
            RequestError::Unauthorized,
        ),
        // Flash is erased ahead of the body, so the length must be known.
        (
            "POST /ota HTTP/1.1\r\nX-API-Key: secret\r\nTransfer-Encoding: chunked",
            RequestError::LengthRequired,
        ),
        (
            "POST /status HTTP/1.1\r\nX-API-Key: secret\r\nContent-Length: 10",
            RequestError::NotFound,
        ),
        (
            "GET /ota HTTP/1.1\r\nX-API-Key: secret",
            RequestError::MethodNotAllowed,
        ),
    ] {
        assert_eq!(upload(head), Err(error), "{head:?}");
    }
}

#[test]
fn only_erased_or_written_nvs_pages_are_accepted() {
    assert!(is_nvs_page(&page(0xFFFF_FFFC, 0xFE)));
    assert!(is_nvs_page(&page(0xFFFF_FFFE, 0xFE)));
    assert!(is_nvs_page(&vec![0xFF; PAGE_LEN]));

    assert!(!is_nvs_page(&vec![0xFF; PAGE_LEN - 1]));
    assert!(!is_nvs_page(&vec![0xFF; PAGE_LEN + 1]));
    assert!(!is_nvs_page(&page(0xFFFF_FFFC, 0x01)));
    // 0 is the state NVS gives a corrupt page.
    assert!(!is_nvs_page(&page(0, 0xFE)));
    assert!(!is_nvs_page(&page(0x1234_5678, 0xFE)));
}
