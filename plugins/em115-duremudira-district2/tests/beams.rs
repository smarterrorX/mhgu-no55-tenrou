//! rustc --edition 2024 --test tests/beams.rs
#[path = "../src/combat/beams.rs"]
mod beams;

#[test]
fn beam_rows_are_distinct_across_the_three_source_families() {
    use beams::Beam::*;
    assert_eq!(
        [Frontal, Side, Sweep, Plunge, Breath].map(|ray| ray.source()),
        [(132, 4), (132, 9), (132, 39), (145, 1), (62, 328)]
    );
}
