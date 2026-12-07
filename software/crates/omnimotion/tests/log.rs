use omnimotion::machine::log::{copy_into, push_line_into, text_of, MAX_LINE};

struct Ring<const N: usize> {
    bytes: [u8; N],
    next: usize,
    filled: usize,
}

impl<const N: usize> Ring<N> {
    fn new() -> Self {
        Self {
            bytes: [0; N],
            next: 0,
            filled: 0,
        }
    }

    fn push(&mut self, line: &str) {
        push_line_into(&mut self.bytes, &mut self.next, &mut self.filled, line);
    }

    fn text(&self) -> String {
        let mut out = [0; N];
        let filled = copy_into(&self.bytes, self.next, self.filled, &mut out);
        text_of(&out[..filled]).to_owned()
    }
}

#[test]
fn keeps_lines_oldest_first_and_overwrites_the_oldest_bytes_when_full() {
    let mut log = Ring::<16>::new();
    assert_eq!(log.text(), "");
    log.push("one");
    log.push("two");
    assert_eq!(log.text(), "one\ntwo\n");

    log.push("aaaaaaaa");
    log.push("bbbbbbbb");
    log.push("cc");
    let text = log.text();
    assert!(text.len() <= 16, "{text:?}");
    assert!(text.ends_with("bbbbbbbb\ncc\n"), "{text:?}");
}

#[test]
fn cuts_long_lines_at_a_character_boundary() {
    let mut log = Ring::<512>::new();
    log.push(&"é".repeat(200));
    let text = log.text();
    assert!(text.ends_with('\n'));
    assert!(text.len() <= MAX_LINE + 1);
    assert!(text.trim_end().chars().all(|c| c == 'é'));
}

#[test]
fn an_overwritten_character_is_dropped_whole() {
    let mut log = Ring::<8>::new();
    log.push("éééé");
    let text = log.text();
    assert!(text.chars().all(|c| c == 'é' || c == '\n'), "{text:?}");
    assert!(text.ends_with("é\n"));

    let mut bytes = b"ok\n".to_vec();
    bytes.push(0xC3); // half of a two-byte character
    assert_eq!(text_of(&bytes), "ok\n");
}

#[test]
fn a_ring_with_garbage_indices_starts_afresh() {
    let mut log = Ring::<16> {
        bytes: [b'x'; 16],
        next: 999,
        filled: 999,
    };
    assert_eq!(log.text(), "");
    log.push("ab");
    assert_eq!(log.text(), "ab\n");
}
