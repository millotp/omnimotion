//! Recent log lines in a fixed ring, so they can be served without a heap
//! buffer for every line.

/// The longest line kept; a longer one is cut at a character boundary.
pub const MAX_LINE: usize = 240;

/// The newest log text in `N` bytes. Each line is stored with a newline after
/// it; once full, the oldest bytes are overwritten.
pub struct LogBuffer<const N: usize> {
    bytes: [u8; N],
    next: usize,
    filled: usize,
}

impl<const N: usize> Default for LogBuffer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> LogBuffer<N> {
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            next: 0,
            filled: 0,
        }
    }

    pub fn push_line(&mut self, line: &str) {
        push_line_into(&mut self.bytes, &mut self.next, &mut self.filled, line);
    }

    /// The stored text, oldest first, copied into `out`. The oldest line can
    /// begin cut off where its first bytes were overwritten, but never inside
    /// a character.
    pub fn text<'a>(&self, out: &'a mut [u8; N]) -> &'a str {
        let filled = self.copy_to(out);
        Self::text_of(&out[..filled])
    }

    /// Copies the stored bytes, oldest first, into `out` with two block
    /// copies, and returns how many. Short enough to do while holding a lock
    /// the step sampler also needs; `text_of` makes the text of the bytes
    /// afterwards.
    pub fn copy_to(&self, out: &mut [u8; N]) -> usize {
        copy_into(&self.bytes, self.next, self.filled, out)
    }

    /// The text in bytes from `copy_to`, without the oldest line's cut-off
    /// start.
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
}

/// Appends `line` and a newline to the ring in `bytes`, whose write position
/// and fill count are `next` and `filled`. For a ring the caller keeps itself,
/// such as memory that survives a reset: an index outside the ring (memory
/// that was never written) starts it afresh.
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
/// ring) and returns how many; none for an index outside the ring.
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
