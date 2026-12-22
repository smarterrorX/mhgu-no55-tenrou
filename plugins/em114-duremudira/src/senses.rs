//! Asset-side mapping for the common Frontier shell family used by em167.
//! GU's grounded receiver owns immunity, including equipment and item checks.

/// HDE +6, for the three Zenith reactions gated by 81812F2C. Return no
/// override for regular hits, in particular the em167-specific 202 and 217.
pub const fn highest_immune(source: u16) -> Option<u8> {
    match source {
        // 2F1918 checks skill 10. 46 and 47 both request action 15 at
        // 2EE508. 46 is the upper grade actually used by retail monsters.
        165 => Some(46),
        // 2EE508 checks skill 14 before requesting action 22.
        166 => Some(19),
        // 2F2874 suppresses 6 with skill 12, whereas 7 is only reduced to 6.
        167 => Some(6),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::highest_immune;

    #[test]
    fn common_shells_do_not_replace_direct_contacts() {
        assert_eq!(highest_immune(165), Some(46));
        assert_eq!(highest_immune(166), Some(19));
        assert_eq!(highest_immune(167), Some(6));
        for source in [0, 1, 2, 202, 217, 165 + 256] {
            assert_eq!(highest_immune(source), None);
        }
    }
}
