//! The grammar of a locale tag, shared by every place a locale enters the project (ADR-010).

/// The longest locale tag accepted. This project's bound, not one of RFC 5646: consumers derive
/// file names from a tag, so it has to stay a name.
pub const MAX_LOCALE_TAG_LENGTH: usize = 35;

/// Whether `s` is a well-formed locale tag: `[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*`, of length
/// 1..=[`MAX_LOCALE_TAG_LENGTH`].
///
/// This is a closed subset of RFC 5646, checked for shape only: a well-formed tag may name a
/// locale for which nothing was ever baked.
///
/// The grammar admits either letter case, but **approvals are compared byte-exactly**: `en-US` and
/// `en-us` are both well-formed, and they are different approvals. Nothing folds or normalizes a
/// tag.
pub const fn is_locale_tag(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() > MAX_LOCALE_TAG_LENGTH {
        return false;
    }

    // `for` is not available in a `const fn`.
    let mut index = 0;
    let mut subtag_length = 0;
    let mut primary = true;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'-' {
            if subtag_length < 2 {
                return false;
            }
            primary = false;
            subtag_length = 0;
        } else {
            let admitted = if primary {
                byte.is_ascii_alphabetic()
            } else {
                byte.is_ascii_alphanumeric()
            };
            subtag_length += 1;
            if !admitted || subtag_length > if primary { 3 } else { 8 } {
                return false;
            }
        }
        index += 1;
    }
    // Refuses the empty string and a trailing `-` as well as a one-character last subtag.
    subtag_length >= 2
}
