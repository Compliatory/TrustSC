//! The model an application has approved (ADR-017, amendment of #182).

/// Names the one model package a classifier may be built from, by its content digest
/// ([`content_sha256`](crate::content_sha256), the value `trustsc-ml-baker` records as
/// `package_sha256`).
///
/// Write the digest of the model you reviewed into the application's own source. An approval
/// computed or copied at run time from the package being loaded approves whatever is there, and
/// pins nothing.
///
/// ```
/// use trustsc_ml_static::ModelApproval;
///
/// const APPROVED: ModelApproval =
///     ModelApproval::from_hex("12327a26e41c8459435d30680b48bc6fcdc8150a419d22f3ed3b86dfe873cc50")
///         .expect("64 lowercase hexadecimal digits");
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModelApproval {
    pub sha256: [u8; 32],
}

impl ModelApproval {
    /// Reads the recorded form, 64 lowercase hexadecimal digits; anything else is `None`. In a
    /// `const`, `expect` turns a mistyped digest into a build error.
    pub const fn from_hex(text: &str) -> Option<Self> {
        const fn nibble(byte: u8) -> Option<u8> {
            match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                _ => None,
            }
        }
        let bytes = text.as_bytes();
        if bytes.len() != 64 {
            return None;
        }
        let mut sha256 = [0; 32];
        let mut index = 0;
        while index < 32 {
            match (nibble(bytes[2 * index]), nibble(bytes[2 * index + 1])) {
                (Some(high), Some(low)) => sha256[index] = high << 4 | low,
                _ => return None,
            }
            index += 1;
        }
        Some(Self { sha256 })
    }
}

#[cfg(test)]
mod tests {
    use super::ModelApproval;
    use crate::digest_matches;

    #[test]
    fn reads_exactly_the_recorded_form() {
        let text = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let approval = ModelApproval::from_hex(text).expect("well formed");
        assert!(digest_matches(&approval.sha256, text));
        assert_eq!(ModelApproval::from_hex(&text[2..]), None);
        assert_eq!(ModelApproval::from_hex(""), None);
        let upper = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
        assert_eq!(ModelApproval::from_hex(upper), None);
        let other = "g123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(ModelApproval::from_hex(other), None);
    }
}
