//! The pace of agent work: how many agents are running, and how many
//! actions they took over the last minute.
//!
//! Pure, and fed by the reducer: the worker reports actions as
//! [`polywright_core::Event::Actions`] counts, and the shell owns the clock,
//! so every reading takes the time it is for. Public so the shell's views
//! can read it from wherever they are drawn.

use polywright_core::task::TaskRecord;

/// How many seconds of actions are kept: one minute.
pub const WINDOW_SECS: usize = 60;

/// Actions over the last [`WINDOW_SECS`] seconds, one count per second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pace {
    /// The count for each second, at that second's place modulo
    /// [`WINDOW_SECS`].
    buckets: [u32; WINDOW_SECS],
    /// The second the newest count landed in, once there is one.
    latest: Option<i64>,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            buckets: [0; WINDOW_SECS],
            latest: None,
        }
    }
}

/// The whole second `now` falls in.
fn second(now: f64) -> i64 {
    now.floor() as i64
}

/// Where `second`'s count is kept.
fn slot(second: i64) -> usize {
    second.rem_euclid(WINDOW_SECS as i64) as usize
}

impl Pace {
    /// Count `count` actions at `now`, in seconds. A time before the newest
    /// count is counted with it.
    pub fn add(&mut self, count: u32, now: f64) {
        let latest = self.latest.unwrap_or(i64::MIN);
        let at = second(now).max(latest);
        // Clear the seconds that passed with nothing counted, at most a
        // window's worth.
        let first = latest.saturating_add(1).max(at - WINDOW_SECS as i64 + 1);
        for passed in first..=at {
            self.buckets[slot(passed)] = 0;
        }
        let bucket = &mut self.buckets[slot(at)];
        *bucket = bucket.saturating_add(count);
        self.latest = Some(at);
    }

    /// The count for each of the last [`WINDOW_SECS`] seconds up to `now`,
    /// oldest first, for a sparkline.
    pub fn recent_buckets(&self, now: f64) -> [u32; WINDOW_SECS] {
        let now = second(now);
        let mut recent = [0; WINDOW_SECS];
        let Some(latest) = self.latest else {
            return recent;
        };
        for (age, count) in recent.iter_mut().rev().enumerate() {
            let at = now - age as i64;
            if at <= latest && latest - at < WINDOW_SECS as i64 {
                *count = self.buckets[slot(at)];
            }
        }
        recent
    }

    /// How many actions there were in the last minute up to `now`.
    pub fn actions_per_min(&self, now: f64) -> u32 {
        self.recent_buckets(now)
            .iter()
            .fold(0, |sum, count| sum.saturating_add(*count))
    }
}

/// How many agents are running: the Project Agent while it takes a turn,
/// and each task that has not ended with each of its sub-agents.
pub fn agents_running(turn_running: bool, tasks: &[TaskRecord]) -> u32 {
    tasks
        .iter()
        .filter(|task| !task.status.is_terminal())
        .fold(u32::from(turn_running), |agents, task| {
            agents.saturating_add(1).saturating_add(task.sub_agents)
        })
}

#[cfg(test)]
mod tests {
    use polywright_core::Event;
    use polywright_core::task::TaskStatus;

    use super::*;
    use crate::tests::fixtures::task;

    #[test]
    fn nothing_counted_reads_as_nothing() {
        let pace = Pace::default();
        assert_eq!(pace.actions_per_min(12.0), 0);
        assert_eq!(pace.recent_buckets(12.0), [0; WINDOW_SECS]);
    }

    #[test]
    fn actions_are_counted_per_second_over_the_last_minute() {
        let mut pace = Pace::default();
        pace.add(2, 100.2);
        pace.add(3, 100.9);
        pace.add(1, 102.5);
        let recent = pace.recent_buckets(102.7);
        assert_eq!(recent[WINDOW_SECS - 1], 1);
        assert_eq!(recent[WINDOW_SECS - 2], 0);
        assert_eq!(recent[WINDOW_SECS - 3], 5);
        assert_eq!(pace.actions_per_min(102.7), 6);
        // Read later, the counts move back and age out.
        assert_eq!(pace.recent_buckets(110.0)[WINDOW_SECS - 11], 5);
        assert_eq!(pace.actions_per_min(159.5), 6);
        assert_eq!(pace.actions_per_min(160.0), 1);
        assert_eq!(pace.actions_per_min(162.0), 0);
        // A read from before the newest count leaves out what came after.
        assert_eq!(pace.actions_per_min(101.0), 5);
    }

    #[test]
    fn a_new_count_clears_the_seconds_that_passed_since_the_last() {
        let mut pace = Pace::default();
        pace.add(4, 10.0);
        pace.add(1, 70.0);
        // Second 70 shares second 10's place, and starts again from 0.
        assert_eq!(pace.actions_per_min(70.0), 1);
        pace.add(7, 500.0);
        assert_eq!(pace.recent_buckets(500.0)[WINDOW_SECS - 1], 7);
        assert_eq!(pace.actions_per_min(500.0), 7);
    }

    #[test]
    fn a_count_from_a_clock_that_went_back_joins_the_newest_second() {
        let mut pace = Pace::default();
        pace.add(1, 50.0);
        pace.add(2, 40.0);
        assert_eq!(pace.recent_buckets(50.0)[WINDOW_SECS - 1], 3);
    }

    #[test]
    fn counts_saturate_rather_than_wrap() {
        let mut pace = Pace::default();
        pace.add(u32::MAX, 1.0);
        pace.add(1, 1.0);
        pace.add(1, 2.0);
        assert_eq!(pace.actions_per_min(2.0), u32::MAX);
    }

    #[test]
    fn running_agents_count_the_turn_each_live_task_and_its_sub_agents() {
        let mut coder = task("t1", "Build it", TaskStatus::Running { stage: None });
        coder.sub_agents = 2;
        let waiting = task(
            "t2",
            "Ask first",
            TaskStatus::NeedsAttention {
                reason: "approve".to_string(),
            },
        );
        let mut done = task("t3", "Done", TaskStatus::Succeeded);
        done.sub_agents = 5;
        let tasks = vec![coder, waiting, done];
        assert_eq!(agents_running(true, &tasks), 5);
        assert_eq!(agents_running(false, &tasks), 4);
        assert_eq!(agents_running(false, &[]), 0);
        assert_eq!(agents_running(true, &[]), 1);
    }

    #[test]
    fn the_model_keeps_the_pace_and_the_sub_agents_it_is_told() {
        let mut model = crate::model::Model::default();
        let mut feedback = crate::widgets::Feedback::default();
        model.apply(Event::Actions(3), 5.5, &mut feedback);
        model.apply(Event::Actions(2), 6.1, &mut feedback);
        assert_eq!(model.pace.actions_per_min(6.5), 5);
        let mut coder = task("t1", "Build it", TaskStatus::Running { stage: None });
        coder.sub_agents = 2;
        model.apply(Event::TaskUpdated(Box::new(coder)), 7.0, &mut feedback);
        let tasks = &model.tasks.records;
        assert_eq!(agents_running(model.conversation.turn.is_some(), tasks), 3);
        assert!(feedback.take().is_empty());
    }
}
