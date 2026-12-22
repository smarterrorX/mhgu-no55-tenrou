//! GU Quest GMD names. No EXT, quest link, mod quest or unknown locale is removed.
const LANGS: [&[u8]; 9] = [
    b"jpn", b"eng", b"fre", b"spa", b"ger", b"ita", b"kor", b"chT", b"chS",
];

pub fn lobby(name: &[u8]) -> Option<&'static str> {
    match name {
        br"loc\arc\quest\gq" => Some("gq"),
        br"loc\arc\quest\gq2" => Some("gq2"),
        br"loc\arc\quest\vq" => Some("vq"),
        _ => None,
    }
}

pub fn supported(slot: u8) -> bool {
    matches!(slot, 1..=5 | 7 | 8)
}

pub fn omit(path: &[u8], active: u8) -> bool {
    let Some(tail) = path
        .get(3..)
        .and_then(|s| s.strip_prefix(br"\quest\questData\questData_"))
    else {
        return false;
    };
    if !supported(active)
        || tail.len() != 11
        || tail[0] != b'0'
        || tail[7] != b'_'
        || !tail[..7].iter().all(u8::is_ascii_digit)
        || tail[8..] != path[..3]
    {
        return false;
    }
    let lang = &path[..3];
    matches!(lang, b"fre" | b"ger" | b"ita" | b"spa" | b"chS" | b"chT")
        && lang != LANGS[active as usize]
}
