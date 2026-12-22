//! em167 short controllers with a moving origin or a changing selector.
//! The porter's static loops already cover the other active PAC tracks.
use anyhow::{Context, Result, ensure};
use mhfz_monster_port::ParticleBank;
use mhfz_resource::effects::native::ChildLoop;

pub(super) fn prepare(banks: &mut [ParticleBank]) -> Result<()> {
    // PC HD 113CDD70 updates position (113CECF0) before 113D01F0
    // samples the integer track. Bake the sampled heights into the
    // ordinary SDK child clock. All these emitters have zero XZ offset.
    for (bank, id, tracks) in [
        (1400, 4, wave(8, 3, &[-50., 0.])),
        (1400, 7, wave(8, 9, &RIDGE)),
        (1400, 17, fracture(26, 120)),
        (1400, 20, fracture(21, 90)),
        (1400, 22, wave(24, 23, &RIDGE)),
        (1400, 25, fracture(26, 120)),
        // Bank 1401, track 8. The key at 20 is the wrap point.
        (1401, 25, vec![track(26, 0, 10, 240, 0.), track(27, 4, 20, 236, 0.)]),
    ] {
        let bank = banks.iter_mut().find(|b| b.id == bank).context("missing FX bank")?;
        ensure!(tracks.iter().all(|t| bank.emitters.contains_key(&t.selector)), "missing child");
        let e = bank.emitters.get_mut(&id).context("missing controller")?;
        ensure!(e.children.is_empty(), "controller already generated for {}/{id}", bank.id);
        e.children = tracks;
    }
    Ok(())
}

fn track(selector: u16, delay: u32, interval: u32, life: u32, y: f32) -> ChildLoop {
    ChildLoop { selector, delay, interval, life, offset: [0., y, 0.] }
}

// Vector 6 at 0/10/20/30/40/50. The non-looping sibling at 0 has
// its next key at 1000, outside both parents' lifetimes.
const RIDGE: [f32; 6] = [-100., 0., 0., 0., -10., -20.];

fn wave(main: u16, once: u16, heights: &[f32]) -> Vec<ChildLoop> {
    let mut tracks: Vec<_> = heights.iter().enumerate()
        .map(|(i, &y)| track(main, i as u32 * 10, 2, 2, y))
        .collect();
    tracks.push(track(once, 0, 2, 2, heights[0]));
    tracks
}

fn fracture(child: u16, life: u32) -> Vec<ChildLoop> {
    // Vector 21 goes from -200 at 0 to 0 at 6 and -10 at 120.
    (0..life).step_by(10).map(|t| {
        let y = if t == 0 { -200. } else { -10. * (t - 6) as f32 / 114. };
        track(child, t, 2, 2, y)
    }).collect()
}
