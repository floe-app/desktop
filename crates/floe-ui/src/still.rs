//! Background jobs where only the newest one matters. The still is decoded one at a
//! time with only the newest ask waiting: while a frame is read, the playhead or the
//! look may change many times, and only the last of those is worth reading next.
//! Take reads run side by side, and only the one started last applies.

#[derive(Debug)]
pub(super) struct Latest<T> {
    running: Option<T>,
    waiting: Option<T>,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self {
            running: None,
            waiting: None,
        }
    }
}

impl<T: Clone + PartialEq> Latest<T> {
    /// A worker is still responsible for the current job and any waiting one.
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// Ask for `job`. Returns it when it should start now. Otherwise it waits in place of
    /// any job already waiting, or is dropped when it repeats the one running.
    pub fn ask(&mut self, job: T) -> Option<T> {
        match &self.running {
            None => {
                self.running = Some(job.clone());
                Some(job)
            }
            Some(running) => {
                self.waiting = (*running != job).then_some(job);
                None
            }
        }
    }

    /// The running job finished. Returns the waiting one, now running, if any.
    pub fn done(&mut self) -> Option<T> {
        self.running = None;
        let next = self.waiting.take()?;
        self.ask(next)
    }

    /// Drop the waiting job; the running one still finishes.
    pub fn forget(&mut self) {
        self.waiting = None;
    }
}

/// Numbers jobs that may finish out of order, so only the one started last applies
/// its result. Opening a take works this way: a slow read must not land over a later
/// one, even one for the same take.
#[derive(Debug, Default)]
pub(super) struct Newest(u64);

impl Newest {
    /// Start a job. Every job started before it is now stale.
    pub fn start(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// Whether `job` is still the one started last.
    pub fn is(&self, job: u64) -> bool {
        self.0 == job
    }
}

#[cfg(test)]
mod tests {
    use super::{Latest, Newest};

    #[test]
    fn a_slow_settings_write_only_yields_to_the_last_choice() {
        use floe_capture::Settings;
        let mut writes = Latest::default();
        let mut settings = Settings::default();
        assert!(writes.ask(settings.clone()).is_some());
        for fps in [60, 24] {
            settings.fps = fps;
            assert!(writes.ask(settings.clone()).is_none());
        }
        assert!(writes.busy());
        assert_eq!(writes.done(), Some(settings));
        assert!(writes.busy());
        assert!(writes.done().is_none());
        assert!(!writes.busy());
    }

    #[test]
    fn only_the_job_started_last_is_current() {
        let mut jobs = Newest::default();
        let first = jobs.start();
        assert!(jobs.is(first));
        let second = jobs.start();
        assert!(!jobs.is(first), "a later job makes the first one stale");
        assert!(jobs.is(second));
        // The same take asked for again is a new job, and the old read stays stale.
        let again = jobs.start();
        assert!(!jobs.is(second) && jobs.is(again));
    }

    #[test]
    fn an_idle_queue_starts_the_job_and_a_running_one_holds_the_next() {
        let mut q = Latest::default();
        assert_eq!(q.ask(1), Some(1));
        assert_eq!(q.ask(2), None);
        assert_eq!(q.done(), Some(2));
        assert_eq!(q.done(), None);
        assert_eq!(q.ask(3), Some(3));
    }

    #[test]
    fn only_the_newest_job_waits() {
        let mut q = Latest::default();
        q.ask(1);
        for job in 2..=9 {
            assert_eq!(q.ask(job), None);
        }
        assert_eq!(q.done(), Some(9));
        assert_eq!(q.ask(10), None);
        assert_eq!(q.done(), Some(10));
        assert_eq!(q.done(), None);
    }

    #[test]
    fn asking_again_for_the_running_job_cancels_the_waiting_one() {
        let mut q = Latest::default();
        q.ask(1);
        q.ask(2);
        assert_eq!(q.ask(1), None);
        assert_eq!(q.done(), None);
    }

    #[test]
    fn a_forgotten_job_is_not_started() {
        let mut q = Latest::default();
        q.ask(1);
        q.ask(2);
        q.forget();
        assert_eq!(q.done(), None);
    }
}
