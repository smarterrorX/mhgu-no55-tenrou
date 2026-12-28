//! Only GU's current controller may send. No stale role, active battle or
//! already-used slot can turn an introductory offer into a second handoff.
#[derive(Default)]
pub(super) struct Notices {
    status_age: f32,
    pose_age: f32,
    last: Option<u8>,
    candidate: Option<u8>,
    waiting: f32,
    handed_off: bool,
}

/// GU can be in its pre-EMC neutral 0:0 while the actor is already high
/// in the room. Only that exact native idle and the scripted first wait
/// may hand off. A later idle, a flinch or an airborne attack cannot.
pub(super) fn intro_wait(group: u8, slot: u8, opened: bool) -> bool {
    !opened && matches!((group, slot), (0, 0) | (3, crate::brain::IDLE))
}

fn progress(dt: f32) -> f32 {
    if dt.is_finite() { dt.clamp(0., 4.) } else { 0. }
}

impl Notices {
    pub fn status(&mut self, can_send: bool, changed: bool, dt: f32) -> bool {
        if !can_send {
            self.status_age = 0.;
            return false;
        }
        self.status_age += progress(dt);
        if !changed && self.status_age < 30. {
            return false;
        }
        self.status_age = 0.;
        true
    }

    pub fn sample(&mut self, slot: u8, dt: f32) -> bool {
        self.pose_age += progress(dt);
        if self.last == Some(slot) && self.pose_age < 6. {
            return false;
        }
        self.last = Some(slot);
        self.pose_age = 0.;
        true
    }

    pub fn new_action(&mut self) {
        self.last = None;
    }

    pub fn role_change(&mut self, transferred: bool) {
        self.new_action();
        self.candidate = None;
        self.waiting = 0.;
        self.handed_off |= transferred;
    }

    pub fn offer(&mut self, nominee: Option<u8>, dt: f32) -> Option<u8> {
        let Some(seat) = nominee.filter(|&n| n < 4 && !self.handed_off) else {
            self.waiting = 0.;
            self.candidate = None;
            return None;
        };
        if self.candidate != Some(seat) {
            self.candidate = Some(seat);
            self.waiting = 0.;
        }
        self.waiting += progress(dt);
        if self.waiting < 12. {
            return None;
        }
        self.waiting = 0.;
        Some(seat)
    }

    pub fn transferred(&mut self) {
        self.handed_off = true;
    }
}
