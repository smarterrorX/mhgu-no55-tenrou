//! MOT 98, family 132:15. Draw from the action seed by emission
//! ordinal so missing a marker on one peer cannot shift later vectors.

fn draw(state: u32) -> u32 {
    176 * state.max(1) % 65363
}

pub(crate) fn velocity(seed: u16, ordinal: u32) -> [f32; 3] {
    // HD 10DD8080 takes consecutive X and Y words for every shot.
    let mut state = u32::from(seed);
    for _ in 0..ordinal {
        state = draw(draw(state));
    }
    let x = draw(state);
    let y = draw(x);
    // 10DD7F2C initializes Y before 10DD80FD adds the second scatter.
    let scatter_y = (y % 220) as f32 - 150.;
    [(x % 100) as f32 - 50., -150. + scatter_y, 450.]
}

#[test]
fn ordinal_and_zero_recovery() {
    assert_eq!(velocity(1234, 0), [45., -268., 450.]);
    assert_eq!(velocity(1234, 1), [-41., -92., 450.]);
    assert_eq!(velocity(1234, 37), [42., -124., 450.]);
    assert_eq!(velocity(1234, 39), [-30., -259., 450.]);
    assert_eq!(velocity(0, 0), [26., -124., 450.]);
    assert_eq!(velocity(65363, 0), [-50., -124., 450.]);
    assert_eq!(velocity(0, 37), velocity(1, 37));
}

/// A repeated animation key is not a new shot. On a late network clock,
/// skip missed ordinals rather than emitting a burst at the current joint.
#[derive(Default)]
pub(crate) struct Clock {
    first: Option<f32>,
    last: Option<u16>,
}

impl Clock {
    pub(crate) fn due(&mut self, sample: f32, elapsed: f32, dt: f32) -> Option<u32> {
        if !sample.is_finite()
            || sample < 160.
            || !elapsed.is_finite()
            || elapsed < 0.
            || !dt.is_finite()
            || dt <= 0.
        {
            return None;
        }
        let first = *self.first.get_or_insert(elapsed);
        let index = ((elapsed - first) * 0.5) as u16;
        if self.last.is_some_and(|last| index <= last) {
            return None;
        }
        self.last = Some(index);
        Some(u32::from(index))
    }
}

#[test]
fn wait_cycles_continue_the_same_stream() {
    let mut c = Clock::default();
    assert_eq!(c.due(159.99, 161., 1.), None);
    assert_eq!(c.due(160., 162., 1.), Some(0));
    assert_eq!(c.due(161., 163., 1.), None);
    assert_eq!(c.due(162., 164., 0.), None);
    assert_eq!(c.due(162., 164., 1.), Some(1));
    assert_eq!(c.due(240., 242., 2.), Some(40));
    assert_eq!(c.due(188., 244., 2.), Some(41));
    assert_eq!(c.due(188., 244., 2.), None);
    assert_eq!(c.due(188., 238., 2.), None);
    assert_eq!(c.due(188., 255., 1.), Some(46));
    assert_eq!(c.due(f32::NAN, 256., 1.), None);
    assert_eq!(c.due(188., 256., 1.), Some(47));
}
