//! One job at a time with only the newest one waiting. The still is decoded this way:
//! while a frame is read, the playhead or the look may change many times, and only the
//! last of those is worth reading next.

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

#[cfg(test)]
mod tests {
    use super::Latest;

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
