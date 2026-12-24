//! Transport the SDK's existing WID1 fields when GU fills both temporary
//! names for a human. No visible string is replaced. The contents after the
//! NUL must be unused in both strings, otherwise retain the stock carrier.
//! Session, serial, ID, level, jewels and signature are still checked by WID1.
const MARK: [u8; 4] = *b"WIDN";
const SPLIT: usize = 18;

pub type Label = [u8; 32];
pub type Labels = [Label; 2];

/// A nonempty owner and clean padding in both names. Never shorten a name.
pub fn available(labels: &Labels) -> bool {
    labels[1][0] != 0
        && labels.iter().all(|field| {
            field[..SPLIT]
                .iter()
                .position(|v| *v == 0)
                .is_some_and(|n| field[n..].iter().all(|v| *v == 0))
        })
}

/// Distribute one genuine SDK record between the two free tails.
pub fn encode(mut labels: Labels, profile: Label) -> Option<Labels> {
    if !available(&labels) || profile[..8] != *b"\0\0\0\0WID1" || profile[8..12] == [0; 4] {
        return None;
    }
    labels[0][SPLIT..SPLIT + 4].copy_from_slice(&MARK);
    labels[0][SPLIT + 4..].copy_from_slice(&profile[8..18]);
    labels[1][SPLIT..].copy_from_slice(&profile[18..]);
    Some(labels)
}

/// Recover the original string pair and the unmodified, untrusted WID1 block.
pub fn decode(mut labels: Labels) -> Option<(Labels, Label)> {
    if labels[0][SPLIT..SPLIT + 4] != MARK {
        return None;
    }
    let mut profile = [0; 32];
    profile[4..8].copy_from_slice(b"WID1");
    profile[8..18].copy_from_slice(&labels[0][SPLIT + 4..]);
    profile[18..].copy_from_slice(&labels[1][SPLIT..]);
    for field in &mut labels {
        field[SPLIT..].fill(0);
    }
    (available(&labels) && profile[8..12] != [0; 4]).then_some((labels, profile))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_preserves_every_byte() {
        let mut profile = core::array::from_fn(|i| i as u8 + 1);
        profile[..8].copy_from_slice(b"\0\0\0\0WID1");
        for n in 0..32 {
            for m in 0..32 {
                let mut source = [[0; 32]; 2];
                source[0][..n].fill(b'A');
                source[1][..m].fill(b'B');
                let encoded = encode(source, profile);
                if n >= 18 || !(1..18).contains(&m) {
                    assert!(encoded.is_none());
                } else {
                    let encoded = encoded.unwrap();
                    assert_eq!(source[0][..=n], encoded[0][..=n]);
                    assert_eq!(source[1][..=m], encoded[1][..=m]);
                    assert_eq!(decode(encoded), Some((source, profile)));
                    for i in 0..2 {
                        let mut busy = source;
                        busy[i][31] = 0xff;
                        assert!(encode(busy, profile).is_none());
                    }
                }
            }
        }
    }
}
