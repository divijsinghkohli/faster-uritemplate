//! Percent-encoding that matches `urllib.parse.quote(bytes, safe)` exactly.
//!
//! Characters that are never encoded (`_ALWAYS_SAFE` in CPython):
//! ASCII letters, digits, and `_.-~`. Any other byte is encoded as `%XX`
//! (uppercase hex) unless it is an ASCII character listed in `safe`.

/// A set of ASCII bytes that are left unencoded, stored as a 128-bit bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SafeSet(u128);

const fn bit(c: u8) -> u128 {
    1u128 << c
}

const fn always_safe() -> u128 {
    let mut m = 0u128;
    let mut c = b'a';
    while c <= b'z' {
        m |= bit(c);
        c += 1;
    }
    c = b'A';
    while c <= b'Z' {
        m |= bit(c);
        c += 1;
    }
    c = b'0';
    while c <= b'9' {
        m |= bit(c);
        c += 1;
    }
    m | bit(b'_') | bit(b'.') | bit(b'-') | bit(b'~')
}

const fn from_ascii(chars: &[u8]) -> u128 {
    let mut m = always_safe();
    let mut i = 0;
    while i < chars.len() {
        m |= bit(chars[i]);
        i += 1;
    }
    m
}

/// `:/?#[]@` + `!$&'()*+,;=`, i.e. uritemplate's `_RESERVED_CHARACTERS`.
pub const RESERVED_CHARS: &str = ":/?#[]@!$&'()*+,;=";

impl SafeSet {
    /// Only the always-safe characters (`quote(value, "")`).
    pub const EMPTY: SafeSet = SafeSet(always_safe());
    /// Always-safe plus RFC 3986 reserved characters.
    pub const RESERVED: SafeSet = SafeSet(from_ascii(RESERVED_CHARS.as_bytes()));
    /// Always-safe plus reserved characters plus `%` (the `+` operator's set).
    pub const RESERVED_PCT: SafeSet = SafeSet(from_ascii(b":/?#[]@!$&'()*+,;=%"));

    /// Build from an arbitrary Python `safe` argument. Like CPython, non-ASCII
    /// characters in `safe` are ignored.
    pub fn from_bytes(safe: &[u8]) -> SafeSet {
        let mut m = always_safe();
        for &b in safe {
            if b < 128 {
                m |= bit(b);
            }
        }
        SafeSet(m)
    }

    #[inline(always)]
    fn contains(self, b: u8) -> bool {
        b < 128 && (self.0 >> b) & 1 == 1
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Append the percent-encoded form of `bytes` to `out`.
#[inline]
pub fn quote_into(out: &mut String, bytes: &[u8], safe: SafeSet) {
    // Fast path: copy runs of safe bytes in one go.
    let mut run_start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if !safe.contains(b) {
            if run_start < i {
                // SAFETY: the run contains only ASCII bytes.
                out.push_str(unsafe { std::str::from_utf8_unchecked(&bytes[run_start..i]) });
            }
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xF) as usize] as char);
            run_start = i + 1;
        }
    }
    if run_start < bytes.len() {
        out.push_str(unsafe { std::str::from_utf8_unchecked(&bytes[run_start..]) });
    }
}

#[inline(always)]
fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// True if `s` contains a `%XX` escape that `urllib.parse.unquote` would
/// decode. `unquote(s) == s` holds exactly when this is false, because every
/// decoded escape makes the string shorter.
#[inline]
pub fn has_pct_escape(s: &[u8]) -> bool {
    let n = s.len();
    if n < 3 {
        return false;
    }
    let mut i = 0;
    while i + 2 < n {
        if s[i] == b'%' && is_hex(s[i + 1]) && is_hex(s[i + 2]) {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str, safe: SafeSet) -> String {
        let mut o = String::new();
        quote_into(&mut o, s.as_bytes(), safe);
        o
    }

    #[test]
    fn quoting() {
        assert_eq!(q("Hello World!", SafeSet::EMPTY), "Hello%20World%21");
        assert_eq!(q("a/b?c", SafeSet::RESERVED), "a/b?c");
        assert_eq!(q("50%", SafeSet::RESERVED), "50%25");
        assert_eq!(q("ü", SafeSet::EMPTY), "%C3%BC");
        assert_eq!(q("~._-", SafeSet::EMPTY), "~._-");
    }

    #[test]
    fn escapes() {
        assert!(has_pct_escape(b"a%20b"));
        assert!(has_pct_escape(b"%aF"));
        assert!(!has_pct_escape(b"50%"));
        assert!(!has_pct_escape(b"%zz"));
        assert!(!has_pct_escape(b"%2"));
    }
}
