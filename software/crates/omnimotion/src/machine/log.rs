//! Recent log lines in a fixed ring the caller keeps, such as memory that
//! survives a reset, so they can be served without a heap buffer for every line.

/// The longest line kept; a longer one is cut at a character boundary.
pub const MAX_LINE: usize = 240;

/// Appends `line` and a newline to the ring in `bytes`, whose write position
/// and fill count are `next` and `filled`; once full, the oldest bytes are
/// overwritten. An index outside the ring (memory that was never written)
/// starts it afresh.
pub fn push_line_into(bytes: &mut [u8], next: &mut usize, filled: &mut usize, line: &str) {
    let size = bytes.len();
    if size == 0 {
        return;
    }
    if *next >= size || *filled > size {
        *next = 0;
        *filled = 0;
    }
    let line = truncate(line, MAX_LINE);
    for &byte in line.as_bytes().iter().chain(core::iter::once(&b'\n')) {
        bytes[*next] = byte;
        *next = (*next + 1) % size;
        *filled = (*filled + 1).min(size);
    }
}

/// Copies the ring's bytes, oldest first, into `out` (at least as long as the
/// ring) with two block copies, and returns how many; none for an index
/// outside the ring. Short enough to do while holding a lock the step sampler
/// also needs; `text_of` makes the text of the bytes afterwards.
pub fn copy_into(bytes: &[u8], next: usize, filled: usize, out: &mut [u8]) -> usize {
    let size = bytes.len();
    if next >= size || filled > size || out.len() < size {
        return 0;
    }
    let start = (next + size - filled) % size;
    let first = filled.min(size - start);
    out[..first].copy_from_slice(&bytes[start..start + first]);
    out[first..filled].copy_from_slice(&bytes[..filled - first]);
    filled
}

/// The text in bytes from `copy_into`. The oldest line can begin cut off where
/// its first bytes were overwritten, but never inside a character.
pub fn text_of(bytes: &[u8]) -> &str {
    let first = bytes
        .iter()
        .position(|&byte| byte & 0xC0 != 0x80)
        .unwrap_or(bytes.len());
    let bytes = &bytes[first..];
    // A copy taken while a line was being written can end in a broken
    // character; keep what is valid up to it.
    match core::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => core::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or(""),
    }
}

fn truncate(line: &str, max: usize) -> &str {
    if line.len() <= max {
        return line;
    }
    let mut end = max;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}
