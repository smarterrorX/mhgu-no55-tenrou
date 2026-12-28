//! MOT events are sampled in their source order. Cache only timestamps,
//! never game model, sound or emitter pointers, and release on last actor.
use crate::{brain, combat, effects, movement, with_state};
use alloc::{collections::BTreeMap, sync::Arc, vec};
use mhgu_sdk::{
    monster::context::{MonsterContext, MotionSegment},
    sync::Shared,
};

static MARKS: Shared<BTreeMap<u16, Arc<[u32]>>> = Shared::new(BTreeMap::new());

pub fn segment(clip: u16) -> Arc<[u32]> {
    MARKS.with(|markers| {
        Arc::clone(markers.entry(clip).or_insert_with(|| {
            let mut stamps = vec![0];
            combat::markers(clip, &mut stamps);
            effects::marks(clip, &mut stamps);
            stamps.sort_unstable();
            stamps.dedup();
            stamps.into()
        }))
    })
}

pub fn release() {
    MARKS.with(BTreeMap::clear);
}

fn event(ctx: &mut MonsterContext<'_>, clip: u16, stamp: u32, sample: f32) {
    let Some(life) = crate::Instance::of(ctx) else {
        return;
    };
    if stamp == 0 {
        let slot = ctx.current_action().slot;
        let speed = with_state(ctx, |s| {
            s.clip = clip;
            s.sample = 0.;
            s.pursuit.start(slot, clip, s.elapsed);
            if clip == 109 {
                1.3
            } else {
                s.brain.speed(slot)
            }
        });
        movement::start(ctx, clip);
        ctx.set_motion_speed(speed);
    }
    if ctx.in_active_area() {
        effects::event(ctx, clip, stamp, sample);
        if !life.current() {
            return;
        }
        combat::event(ctx, clip, stamp);
    }
    // 10DD7160 fires at the final charged marker of 93 before resetting it.
    if life.current() {
        with_state(ctx, |s| s.brain.progress(clip, stamp as f32));
    }
}

pub fn play(ctx: &mut MonsterContext<'_>, slot: u8) -> bool {
    let clips = brain::clips(slot);
    if clips.is_empty() {
        // A timed phase holds the previous pose. Never reset that motion or
        // replay the end of the feigned-death sequence on a second frame.
        ctx.take_action_entry();
        if slot == brain::STORM {
            with_state(ctx, |s| s.brain.progress(0, s.elapsed));
        }
        return true;
    }
    // 10DD5420 decrements the 120-tick timer in the 129 substep.
    // Keep the original cursor on this prefix. Extending it on expiry
    // proceeds to 130 without replaying 110, 129 or an earlier marker.
    if slot == brain::capture::MISS && !with_state(ctx, |s| s.pursuit.expired(slot, s.elapsed)) {
        run(ctx, &clips[..2], 0);
        return false;
    }
    let action = ctx.current_action();
    let Some(owner) = crate::Instance::of(ctx) else {
        return false;
    };
    let done = run(ctx, clips, 0);
    if slot != brain::AIR_WAIT || !done || !owner.current() || ctx.current_action() != action {
        return done;
    }
    // PC and Vita MOT 98 repeat the suffix at sample 188. Keep the GU
    // LMT non-looping so the last end is observable after the 210-tick hold.
    let (elapsed, speed) = with_state(ctx, |s| (s.elapsed, s.brain.speed(slot)));
    if elapsed >= f32::from(brain::hold_frames(slot)) {
        return true;
    }
    ctx.restart_motion_sequence();
    // The same action, seed, orientation and timer survive this restart.
    run(ctx, clips, 188);
    if owner.current() && ctx.current_action() == action {
        ctx.set_motion_speed(speed);
    }
    false
}

pub fn sky(ctx: &mut MonsterContext<'_>) -> bool {
    run(ctx, &[brain::SKY_WAIT], 0)
}

fn run(ctx: &mut MonsterContext<'_>, clips: &[u16], first: u32) -> bool {
    // The action table and the GU cursor both have hard limits. This avoids
    // an allocation on every animation tick while keeping the cache borrow
    // outside GU callbacks which can synchronously trigger destruction.
    const MAX: usize = 8;
    if clips.len() > MAX {
        return false;
    }
    let marks: [_; MAX] = core::array::from_fn(|i| clips.get(i).copied().map(segment));
    let segments: [_; MAX] = core::array::from_fn(|i| MotionSegment {
        clip: clips.get(i).copied().unwrap_or(31),
        markers: marks[i].as_deref().unwrap_or_default(),
        transition: MotionSegment::ON_END,
    });
    let Some(life) = crate::Instance::of(ctx) else {
        return false;
    };
    let done = ctx.tick_motion_sequence_checked(
        first,
        &segments[..clips.len()],
        |_, clip| match clip {
            98 if first == 188 => 0.,
            11 | 31 => 1.,
            120 => 0.,
            _ => 2.,
        },
        event,
        || life.current(),
    );
    if !life.current() {
        return false;
    }
    let frame = ctx.character().motion_sample();
    if frame.is_finite() {
        with_state(ctx, |s| {
            s.sample = frame;
            s.brain.progress(s.clip, frame);
        });
    }
    done
}

pub fn reaction(ctx: &mut MonsterContext<'_>, clip: u16, looping: bool) -> bool {
    let Some(life) = crate::Instance::of(ctx) else {
        return false;
    };
    let marks = segment(clip);
    if looping {
        // Keep the onset cues out of the repeating suffix of MOT 102.
        let first = ctx.take_action_entry();
        if first {
            ctx.play_clip_blended(clip, 0, 2.);
            if !life.current() {
                return false;
            }
        }
        let sample = if first {
            0.
        } else {
            ctx.character().motion_sample()
        };
        if !sample.is_finite() {
            return false;
        }
        let last = with_state(ctx, |s| {
            let p = s.sample;
            s.clip = clip;
            s.sample = sample;
            p
        });
        if ctx.in_active_area() {
            let lower = if first {
                -1.
            } else if sample < last {
                57.
            } else {
                last
            };
            for &key in marks
                .iter()
                .filter(|&&key| key as f32 > lower && key as f32 <= sample)
            {
                effects::event(ctx, clip, key, sample);
                if !life.current() {
                    return false;
                }
            }
        }
        return false;
    }
    let piece = MotionSegment {
        clip,
        markers: &marks,
        transition: MotionSegment::ON_END,
    };
    ctx.tick_motion_sequence_checked(
        0,
        &[piece],
        |_, _| 2.,
        |ctx, clip, stamp, sample| {
            if ctx.in_active_area() {
                effects::event(ctx, clip, stamp, sample);
            }
        },
        || life.current(),
    )
}
