//! The files waiting to be copied, folder by folder. Windows lets only one file at a
//! time into a folder's index, so the workers are kept in different folders if they can be.

use crate::engine::Job;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

struct Folder {
    id: u64,
    jobs: VecDeque<Job>,
    /// Workers copying a file of this folder.
    busy: usize,
}

#[derive(Default)]
struct State {
    folders: Vec<Folder>,
    waiting: usize,
    closed: bool,
}

impl State {
    /// The first folder without a worker, else the one with the fewest.
    fn pick(&self) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, f) in self.folders.iter().enumerate().filter(|(_, f)| !f.jobs.is_empty()) {
            if f.busy == 0 {
                return Some(i);
            }
            if best.is_none_or(|b| f.busy < self.folders[b].busy) {
                best = Some(i);
            }
        }
        best
    }
}

pub struct Queue {
    state: Mutex<State>,
    more: Condvar,
    room: Condvar,
    limit: usize,
    spread: bool,
}

impl Queue {
    pub fn new(limit: usize, spread: bool) -> Queue {
        Queue { state: Mutex::default(), more: Condvar::new(), room: Condvar::new(), limit, spread }
    }

    /// `folder`: a number for the destination folder, whose files all come in a row. Waits while the queue is full.
    pub fn send(&self, folder: u64, job: Job) {
        let folder = if self.spread { folder } else { 0 };
        let mut s = self.state.lock().unwrap();
        while s.waiting >= self.limit && !s.closed {
            s = self.room.wait(s).unwrap();
        }
        // The files of a folder come one after another, so it can only be the last one.
        match s.folders.last_mut().filter(|f| f.id == folder) {
            Some(f) => f.jobs.push_back(job),
            None => s.folders.push(Folder { id: folder, jobs: VecDeque::from([job]), busy: 0 }),
        }
        s.waiting += 1;
        drop(s);
        self.more.notify_one();
    }

    /// No more files come. Workers get what is left, then None.
    pub fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.more.notify_all();
        self.room.notify_all();
    }

    /// The next file, from the folder with the fewest workers. `last`: the folder of the
    /// file this worker has just finished.
    pub fn next(&self, last: Option<u64>) -> Option<(u64, Job)> {
        let mut s = self.state.lock().unwrap();
        if let Some(i) = last.and_then(|id| s.folders.iter().position(|f| f.id == id)) {
            s.folders[i].busy -= 1;
            if s.folders[i].busy == 0 && s.folders[i].jobs.is_empty() {
                s.folders.remove(i);
            }
        }
        loop {
            if let Some(i) = s.pick() {
                let f = &mut s.folders[i];
                f.busy += 1;
                let got = (f.id, f.jobs.pop_front().unwrap());
                s.waiting -= 1;
                drop(s);
                self.room.notify_one();
                return Some(got);
            }
            if s.closed {
                return None;
            }
            s = self.more.wait(s).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn job(name: &str) -> Job {
        Job { src: name.into(), dst: name.into(), meta: std::fs::metadata(".").unwrap(), fresh: true }
    }
    fn names(q: &Queue, n: usize) -> Vec<String> {
        (0..n).map(|_| q.next(None).unwrap().1.src.display().to_string()).collect()
    }

    #[test]
    fn workers_go_to_different_folders() {
        let q = Queue::new(100, true);
        for (f, n) in [(1, "a1"), (1, "a2"), (1, "a3"), (2, "b1"), (2, "b2"), (3, "c1")] {
            q.send(f, job(n));
        }
        assert_eq!(names(&q, 5), ["a1", "b1", "c1", "a2", "b2"]);
        // Folder 3 has no files left, so the last one comes from folder 1.
        assert_eq!(q.next(Some(3)).unwrap().1.src.to_str(), Some("a3"));
        q.close();
        assert!(q.next(Some(1)).is_none());
    }

    #[test]
    fn without_spreading_the_order_stays() {
        let q = Queue::new(100, false);
        for (f, n) in [(1, "a1"), (1, "a2"), (2, "b1")] {
            q.send(f, job(n));
        }
        assert_eq!(names(&q, 3), ["a1", "a2", "b1"]);
    }

    #[test]
    fn every_file_comes_out_once_through_a_small_queue() {
        let q = Queue::new(3, true);
        let got = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    let mut last = None;
                    while let Some((f, _)) = q.next(last) {
                        last = Some(f);
                        got.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
            for i in 0..5000 {
                q.send(i / 7, job("x"));
            }
            q.close();
        });
        assert_eq!(got.load(Ordering::Relaxed), 5000);
        assert!(q.state.lock().unwrap().folders.is_empty());
    }

    #[test]
    fn a_closed_queue_never_holds_up_the_scanner() {
        let q = Queue::new(1, true);
        q.close();
        q.send(1, job("a"));
        q.send(1, job("b"));
    }
}
