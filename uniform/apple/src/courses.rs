//! How far what a state changes has come, where a `transition` takes its time over it.
use exact_motion::{Easing, TimingFunction, Transition};
use exact_uniform::{Look, State};

/// One look on its way.
struct Course {
    of: Look,
    from: f64,
    to: f64,
    /// In seconds.
    start: f64,
    duration: f64,
    easing: Easing,
}

impl Course {
    fn at(&self, now: f64) -> f64 {
        let part = (now - self.start) / self.duration;
        self.from + (self.to - self.from) * self.easing.progress(part)
    }

    fn is_over(&self, now: f64) -> bool {
        now >= self.start + self.duration
    }
}

/// The looks that are on their way. Any other is where its state has it.
#[derive(Default)]
pub struct Courses(Vec<Course>);

impl Courses {
    /// Has a look come, or go, from `now` on, a time in seconds, as `timing` says. Without one it is there
    /// at once. One that turns back takes as long as it has come so far (CSS Transitions §3.2).
    pub fn turn(&mut self, look: &Look, on: bool, timing: Option<Transition>, now: f64) {
        let to = f64::from(on);
        let known = self.0.iter().position(|course| course.of == *look);
        let from = known.map(|at| self.0.swap_remove(at).at(now));
        let from = from.unwrap_or(1. - to);
        let Some(timing) = timing.filter(Transition::starts) else {
            return;
        };
        let TimingFunction::Easing(easing) = timing.timing else {
            return;
        };
        let way = (to - from).abs();
        let delay = timing.delay * if timing.delay < 0. { way } else { 1. };
        self.0.push(Course {
            of: *look,
            from,
            to,
            start: now + delay,
            duration: timing.duration * way,
            easing,
        });
    }

    /// How far a look has come, from 0 to 1, if it is on its way.
    pub fn by(&self, look: &Look, now: f64) -> Option<f32> {
        let course = self.0.iter().find(|course| course.of == *look)?;
        Some(course.at(now) as f32)
    }

    /// Forgets those that have come.
    pub fn settle(&mut self, now: f64) {
        self.0.retain(|course| !course.is_over(now));
    }

    /// Those that no state brings about.
    pub fn played(&self) -> impl Iterator<Item = Look> {
        let looks = self.0.iter().map(|course| course.of);
        looks.filter(|look| look.state == State::Played)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_motion::TransitionProperty;
    use exact_uniform::{Other, State};

    #[test]
    fn a_look_that_turns_back_takes_as_long_as_it_has_come() {
        let look = |node| Look {
            node,
            state: State::Over,
            element: 3,
            other: Other::Background([1, 2]),
        };
        let timing = |duration, delay| {
            let timing = TimingFunction::Easing(Easing::Linear);
            let timing = Transition::new(TransitionProperty::All, duration, timing);
            Some(Transition { delay, ..timing })
        };
        let mut courses = Courses::default();
        let by = |courses: &Courses, now| {
            let by = courses.by(&look(7), now);
            by.map(|by| (by * 1000.).round())
        };
        courses.turn(&look(7), true, timing(0.4, 0.1), 10.);
        let way = [10., 10.1, 10.2, 10.5, 11.].map(|now| by(&courses, now).unwrap());
        assert_eq!(way, [0., 0., 250., 1000., 1000.]);
        assert_eq!(courses.by(&look(8), 10.2), None);
        // A quarter of the way, and so a quarter of the time.
        courses.turn(&look(7), false, timing(0.4, 0.), 10.2);
        let way = [10.2, 10.25, 10.3].map(|now| by(&courses, now).unwrap());
        assert_eq!(way, [250., 125., 0.]);
        courses.settle(10.29);
        assert_eq!(by(&courses, 10.29), Some(25.));
        courses.settle(10.31);
        assert_eq!(by(&courses, 10.31), None);
        // Without a time, or with one of no length, it is there.
        courses.turn(&look(7), true, None, 11.);
        courses.turn(&look(7), true, timing(0., 0.), 11.);
        assert_eq!(by(&courses, 11.), None);
        let played = Look::played(7, Other::Arrival(1.));
        courses.turn(&played, true, timing(0.4, 0.), 11.);
        assert!(courses.played().eq([played]));
    }
}
