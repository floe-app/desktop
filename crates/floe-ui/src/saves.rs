//! Scene writes outlive the selection. The first entry is being written; later
//! edits replace only waiting entries, never the snapshot being written.
use floe_core::Scene;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

type Write = (PathBuf, Scene);

#[derive(Default)]
pub(super) struct SceneSaves {
    queue: VecDeque<Write>,
    failed: BTreeMap<PathBuf, Scene>,
}

impl SceneSaves {
    pub fn busy(&self) -> bool {
        !self.queue.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        !self.failed.is_empty()
    }

    /// Return a snapshot only when the caller should start a worker.
    pub fn enqueue(&mut self, dir: PathBuf, scene: Scene) -> Option<Write> {
        self.failed.remove(&dir);
        let idle = !self.busy();
        if let Some((_, waiting)) = self.queue.iter_mut().skip(1).find(|(d, _)| *d == dir) {
            *waiting = scene;
        } else {
            self.queue.push_back((dir, scene));
        }
        if idle {
            self.queue.front().cloned()
        } else {
            None
        }
    }

    /// A failed write must not make an older disk copy authoritative again.
    pub fn finish(&mut self, success: bool) -> Option<Write> {
        let (dir, scene) = self.queue.pop_front()?;
        if !success && self.latest(&dir).is_none() {
            self.failed.insert(dir, scene);
        }
        self.queue.front().cloned()
    }

    pub fn latest(&self, dir: &Path) -> Option<&Scene> {
        self.queue
            .iter()
            .rev()
            .find(|(d, _)| d == dir)
            .map(|(_, scene)| scene)
            .or_else(|| self.failed.get(dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floe_core::CutRange;

    #[test]
    fn closing_waits_for_the_last_edit_and_remembers_a_failure() {
        let mut saves = SceneSaves::default();
        let a = PathBuf::from("a");
        assert!(saves.enqueue(a.clone(), Scene::default()).is_some());
        for padding in [0.1, 0.2] {
            assert!(
                saves
                    .enqueue(
                        a.clone(),
                        Scene {
                            padding,
                            ..Scene::default()
                        }
                    )
                    .is_none()
            );
        }
        assert!(saves.busy());
        assert_eq!(saves.finish(true).unwrap().1.padding, 0.2);
        assert!(saves.busy());
        assert!(saves.finish(false).is_none());
        assert!(!saves.busy() && saves.has_errors());
        let latest = saves.latest(&a).unwrap().clone();
        assert_eq!(latest.padding, 0.2);
        assert!(saves.enqueue(a, latest).is_some());
        saves.finish(true);
        assert!(!saves.busy() && !saves.has_errors());
    }

    #[test]
    fn returning_to_a_take_keeps_its_cut_even_when_the_write_beats_the_read() {
        let mut saves = SceneSaves::default();
        let a = PathBuf::from("a");
        let cut = CutRange { start: 1., end: 2. };
        saves.enqueue(a.clone(), Scene::default());
        saves.enqueue(
            a.clone(),
            Scene {
                cuts: vec![cut],
                ..Scene::default()
            },
        );
        saves.enqueue("b".into(), Scene::default());
        let mut reopened = saves.latest(&a).unwrap().clone();
        saves.finish(true);
        saves.finish(true);
        assert!(saves.latest(&a).is_none());
        reopened.padding = 0.2;
        saves.enqueue(a.clone(), reopened);
        let (dir, saved) = saves.finish(true).unwrap();
        assert_eq!(dir, a);
        assert_eq!(saved.cuts, [cut]);
        assert_eq!(saved.padding, 0.2);
    }
}
