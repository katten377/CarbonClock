use std::sync::atomic::{AtomicBool, Ordering};

// Native guard: only one user-selected backup operation may be in flight.
// A cancelled dialog or failed read/write must release the gate immediately.
pub struct FileOpGuard<'a>(&'a AtomicBool);
impl<'a> FileOpGuard<'a> {
    pub fn acquire(gate: &'a AtomicBool) -> Result<Self, String> {
        gate.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(gate))
            .map_err(|_| "fileBusy".into())
    }
}
impl Drop for FileOpGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{atomic::AtomicUsize, Arc, Barrier},
        thread,
    };

    #[test]
    fn duplicate_operation_rejected_then_reacquired() {
        let gate = AtomicBool::new(false);
        let first = FileOpGuard::acquire(&gate).unwrap();
        assert_eq!(
            FileOpGuard::acquire(&gate).err().as_deref(),
            Some("fileBusy")
        );
        drop(first);
        {
            let _second = FileOpGuard::acquire(&gate).unwrap();
        }
        assert!(!gate.load(Ordering::Acquire));
    }

    fn simulated_dialog(gate: &AtomicBool, outcome: u8) -> Result<Option<()>, String> {
        let _guard = FileOpGuard::acquire(gate)?;
        match outcome {
            0 => Ok(None), // cancel
            1 => Err("disk".into()),
            _ => Ok(Some(())),
        }
    }

    #[test]
    fn cancellation_failure_success_and_unwind_release_gate() {
        let gate = AtomicBool::new(false);
        assert_eq!(simulated_dialog(&gate, 0), Ok(None));
        assert_eq!(simulated_dialog(&gate, 1), Err("disk".into()));
        assert_eq!(simulated_dialog(&gate, 2), Ok(Some(())));
        assert!(!gate.load(Ordering::Acquire));
        let _ = std::panic::catch_unwind(|| {
            let _guard = FileOpGuard::acquire(&gate).unwrap();
            panic!("synthetic chooser panic");
        });
        assert!(!gate.load(Ordering::Acquire));
    }

    #[test]
    fn simultaneous_requests_have_exactly_one_winner() {
        const N: usize = 32;
        let gate = Arc::new(AtomicBool::new(false));
        let barrier = Arc::new(Barrier::new(N));
        let acquired = Arc::new(AtomicUsize::new(0));
        let mut threads = Vec::new();
        for _ in 0..N {
            let (barrier, gate, acquired) = (barrier.clone(), gate.clone(), acquired.clone());
            threads.push(thread::spawn(move || {
                barrier.wait();
                let guard = FileOpGuard::acquire(&gate);
                if guard.is_ok() {
                    acquired.fetch_add(1, Ordering::SeqCst);
                }
                barrier.wait(); // keep winning guard until all tried
                drop(guard);
            }));
        }
        for handle in threads {
            handle.join().unwrap();
        }
        assert_eq!(acquired.load(Ordering::SeqCst), 1);
        assert!(!gate.load(Ordering::Acquire));
    }
}
