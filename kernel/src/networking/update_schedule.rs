use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use common::networking::subscription_objects::SubscribeTopic;

/// The minimum time between two updates of the same topic. Changes in between are combined.
pub(super) const MIN_UPDATE_INTERVAL: Duration = Duration::from_millis(50);

/// Decides when a changed topic is sent, so many changes in a short time don't flood the clients. The first change is
/// sent immediately, and the last one is never lost.
#[derive(Default)]
pub(super) struct UpdateSchedule {
    /// Topics with changes that weren't sent yet.
    changed: HashSet<SubscribeTopic>,
    /// When a topic may be sent again. Topics that were never sent are missing.
    next_allowed: HashMap<SubscribeTopic, Instant>,
}

impl UpdateSchedule {
    pub fn mark_changed(&mut self, topic: SubscribeTopic) {
        self.changed.insert(topic);
    }

    /// Returns all topics that have to be sent now.
    pub fn take_due(&mut self, now: Instant) -> Vec<SubscribeTopic> {
        let next_allowed = &mut self.next_allowed;
        let due: Vec<_> = self.changed
            .extract_if(|topic| next_allowed.get(topic).is_none_or(|time| *time <= now))
            .collect();

        next_allowed.extend(due.iter().map(|topic| (*topic, now + MIN_UPDATE_INTERVAL)));
        due
    }

    /// How long nothing has to be sent, or `None` if there are no changes.
    pub fn waiting_time(&self, now: Instant) -> Option<Duration> {
        self.changed.iter()
            .map(|topic| self.next_allowed.get(topic).copied().unwrap_or(now).saturating_duration_since(now))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SubscribeTopic::{Fixtures, Programmer};

    #[test]
    fn first_change_is_sent_immediately_and_others_are_combined() {
        let mut schedule = UpdateSchedule::default();
        let start = Instant::now();
        assert_eq!(schedule.waiting_time(start), None);

        schedule.mark_changed(Programmer);
        assert_eq!(schedule.waiting_time(start), Some(Duration::ZERO));
        assert_eq!(schedule.take_due(start), [Programmer]);

        schedule.mark_changed(Programmer);
        schedule.mark_changed(Programmer);
        assert!(schedule.take_due(start).is_empty());
        assert_eq!(schedule.waiting_time(start), Some(MIN_UPDATE_INTERVAL));

        assert_eq!(schedule.take_due(start + MIN_UPDATE_INTERVAL), [Programmer]);
        assert_eq!(schedule.waiting_time(start), None);
    }

    #[test]
    fn topics_dont_delay_each_other() {
        let mut schedule = UpdateSchedule::default();
        let start = Instant::now();
        schedule.mark_changed(Programmer);
        schedule.take_due(start);

        schedule.mark_changed(Programmer);
        schedule.mark_changed(Fixtures);
        assert_eq!(schedule.take_due(start), [Fixtures]);
    }
}
