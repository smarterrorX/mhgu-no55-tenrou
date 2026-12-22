// Run on the host with rustc --test --edition 2024 tests/filter.rs.
#[path = "../src/filter.rs"]
mod filter;

use std::{env, fs, path::Path};
const SUFFIXES: [&str; 9] = ["jpn","eng","fre","spa","ger","ita","kor","chT","chS"];

#[test]
fn scope() {
    for n in ["vq","gq","gq2"] {
        assert_eq!(filter::lobby(format!(r"loc\arc\quest\{n}").as_bytes()), Some(n));
    }
    for n in ["",r"loc\arc\quest\gq3",r"loc\arc\quest\q0010101",r"arc\frontier\sa",r"eng\arc\quest\gq"] {
        assert!(filter::lobby(n.as_bytes()).is_none());
    }
    for name in [
        "", "fre", r"fre\quest\questData\questData_0000137_ger",
        r"ger\quest\questData\questData_11010017_ger",
        r"ita\quest\questData\questData_41400085_ita",
        r"fre\quest\questData\questData_1011009_fre",
        r"ita\quest\questData\questData_0000001_ita.bak",
        r"fre\quest\questData\questData_00102x1_fre",
        r"spa\quest\questLink\questLink_0010101_spa",
        r"zzz\quest\questData\questData_0010101_zzz",
        r"loc\quest\questData\questData_0010101",
    ] {
        for slot in 0..=255 {
            assert!(!filter::omit(name.as_bytes(), slot), "{name} slot={slot}");
        }
    }
}

#[test]
fn all_language_settings() {
    for (ix,lang) in SUFFIXES.iter().enumerate() {
        let path = format!(r"{lang}\quest\questData\questData_0010101_{lang}");
        for slot in 0u8..=255 {
            let should = [1,2,3,4,5,7,8].contains(&slot)
                && [2,3,4,5,7,8].contains(&ix) && ix != slot as usize;
            assert_eq!(filter::omit(path.as_bytes(), slot), should, "{path}, slot={slot}");
        }
    }
}

#[test]
fn native_archives() {
    let Some(folder) = env::var_os("GU_INDEX_TEST_DIR") else {return};
    for (file, expected) in [("vq.arc",488),("gq.arc",584),("gq2.arc",230)] {
        let data = fs::read(Path::new(&folder).join(file)).unwrap();
        assert_eq!(&data[..6], b"ARC\0\x11\0");
        let count=u16::from_le_bytes(data[6..8].try_into().unwrap()) as usize;
        assert_eq!(count, expected * 8);
        let mut names = std::collections::HashSet::new();
        for r in data[12..12+80*count].chunks_exact(80) {
            let path = &r[..r[..64].iter().position(|&b| b==0).unwrap()];
            assert!(names.insert(path));
        }
        for slot in 0u8..=255 {
            let mut omitted=0;
            for &path in &names {
                let tag = &path[..3];
                let target = SUFFIXES.get(slot as usize).map(|x| x.as_bytes());
                let keep = !(matches!(slot, 1..=5 | 7 | 8))
                    || tag==b"eng" || tag==b"loc" || Some(tag)==target;
                assert_eq!(filter::omit(path,slot),!keep);
                if !keep {
                    let mut fallback=path.to_vec();
                    let n=fallback.len();
                    fallback[..3].copy_from_slice(b"eng");
                    fallback[n-3..].copy_from_slice(b"eng");
                    assert!(names.contains(fallback.as_slice()));
                    omitted+=1;
                }
            }
            let q = match slot {1=>6,2..=5 | 7 | 8=>5,_=>0};
            assert_eq!(omitted,expected*q);
        }
        println!("{file} verified {count} entries x 256 slots including every English reference");
    }
}
