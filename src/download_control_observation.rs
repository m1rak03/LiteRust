//! Native download property reads. An explicit control uses only live
//! capability getters; telemetry has its own complete byte observations.
use crate::storage::{DownloadAction, DownloadProgress, DownloadStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Completed,
    Interrupted,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    UserPaused,
    UserCancelled,
    Other,
}
/// The native implementation prepares the same initialized out parameters and
/// preserves the existing getter/HRESULT interpretation. No cached facts.
pub trait Properties {
    type Error;
    fn state(&self) -> Result<State, Self::Error>;
    fn bytes_received(&self) -> i64;
    fn total_bytes(&self) -> i64;
    fn interrupt_reason(&self) -> Reason;
    fn can_resume(&self) -> bool;
}
#[derive(Clone, Copy)]
struct Controls {
    status: DownloadStatus,
    can_pause: bool,
    can_resume: bool,
    can_cancel: bool,
}
fn observe<P: Properties, B>(
    properties: &P,
    measurement: impl FnOnce(&P) -> B,
) -> Result<(Controls, B), P::Error> {
    // Preserve the status/read ordering of the legacy full observation.
    let state = properties.state()?;
    let measurement = measurement(properties);
    let (reason, can_resume) = if state == State::Interrupted {
        (properties.interrupt_reason(), properties.can_resume())
    } else {
        (Reason::Other, false)
    };
    let status = match state {
        State::Running => DownloadStatus::Running,
        State::Completed => DownloadStatus::Completed,
        _ if reason == Reason::UserPaused => DownloadStatus::Paused,
        _ if reason == Reason::UserCancelled => DownloadStatus::Cancelled,
        _ => DownloadStatus::Interrupted,
    };
    let can_pause = status == DownloadStatus::Running;
    let controls = Controls {
        status,
        can_pause,
        can_resume,
        can_cancel: can_pause || can_resume || status == DownloadStatus::Paused,
    };
    Ok((controls, measurement))
}
pub fn telemetry<P: Properties>(
    properties: &P,
) -> Result<(DownloadStatus, DownloadProgress), P::Error> {
    let (controls, (received, total)) =
        observe(properties, |op| (op.bytes_received(), op.total_bytes()))?;
    Ok((
        controls.status,
        DownloadProgress {
            received: received.max(0) as u64,
            total: u64::try_from(total).ok(),
            can_pause: controls.can_pause,
            can_resume: controls.can_resume,
            can_cancel: controls.can_cancel,
        },
    ))
}
/// The owner still performs the native action and checks its HRESULT.
/// This is a fresh capability observation, not a permission ticket.
pub fn allowed<P: Properties>(properties: &P, action: DownloadAction) -> Result<bool, P::Error> {
    // The byte counters have no input to any control guard. Do not issue
    // their COM getters for a click that only consumes capabilities.
    let (controls, ()) = observe(properties, |_| ())?;
    Ok(match action {
        DownloadAction::Pause => controls.can_pause,
        DownloadAction::Resume => controls.can_resume,
        DownloadAction::Cancel => controls.can_cancel,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Read {
        State,
        Received,
        Total,
        Reason,
        Resume,
    }
    struct Fixture {
        state: Cell<Result<State, &'static str>>,
        reason: Cell<Reason>,
        resume: Cell<bool>,
        received: i64,
        total: i64,
        trace: RefCell<Vec<Read>>,
    }
    impl Fixture {
        fn new(
            state: Result<State, &'static str>,
            reason: Reason,
            resume: bool,
            received: i64,
            total: i64,
        ) -> Self {
            Self {
                state: Cell::new(state),
                reason: Cell::new(reason),
                resume: Cell::new(resume),
                received,
                total,
                trace: RefCell::new(Vec::new()),
            }
        }
        fn take_trace(&self) -> Vec<Read> {
            std::mem::take(&mut *self.trace.borrow_mut())
        }
    }
    impl Properties for Fixture {
        type Error = &'static str;
        fn state(&self) -> Result<State, Self::Error> {
            self.trace.borrow_mut().push(Read::State);
            self.state.get()
        }
        fn bytes_received(&self) -> i64 {
            self.trace.borrow_mut().push(Read::Received);
            self.received
        }
        fn total_bytes(&self) -> i64 {
            self.trace.borrow_mut().push(Read::Total);
            self.total
        }
        fn interrupt_reason(&self) -> Reason {
            self.trace.borrow_mut().push(Read::Reason);
            self.reason.get()
        }
        fn can_resume(&self) -> bool {
            self.trace.borrow_mut().push(Read::Resume);
            self.resume.get()
        }
    }

    // Independent exact old algorithm, including getter sequence, error gate,
    // default out values, unknown enum and all control flags.
    fn legacy(f: &Fixture) -> Result<(DownloadStatus, DownloadProgress), &'static str> {
        let state = f.state()?;
        let received = f.bytes_received();
        let total = f.total_bytes();
        let mut reason = Reason::Other;
        let mut resumable = false;
        if state == State::Interrupted {
            reason = f.interrupt_reason();
            resumable = f.can_resume();
        }
        let status = if state == State::Running {
            DownloadStatus::Running
        } else if state == State::Completed {
            DownloadStatus::Completed
        } else if reason == Reason::UserPaused {
            DownloadStatus::Paused
        } else if reason == Reason::UserCancelled {
            DownloadStatus::Cancelled
        } else {
            DownloadStatus::Interrupted
        };
        let running = status == DownloadStatus::Running;
        Ok((
            status,
            DownloadProgress {
                received: received.max(0) as u64,
                total: u64::try_from(total).ok(),
                can_pause: running,
                can_resume: resumable,
                can_cancel: running || resumable || status == DownloadStatus::Paused,
            },
        ))
    }
    fn expected(p: DownloadProgress, a: DownloadAction) -> bool {
        match a {
            DownloadAction::Pause => p.can_pause,
            DownloadAction::Resume => p.can_resume,
            DownloadAction::Cancel => p.can_cancel,
        }
    }
    #[test]
    fn control_strictly_removes_only_telemetry_calls() {
        for state in [
            Ok(State::Running),
            Ok(State::Completed),
            Ok(State::Interrupted),
            Ok(State::Other),
            Err("HRESULT"),
        ] {
            for reason in [Reason::UserPaused, Reason::UserCancelled, Reason::Other] {
                for resume in [true, false] {
                    for received in [i64::MIN, -1, 0, 42, i64::MAX] {
                        for total in [i64::MIN, -1, 0, 42, i64::MAX] {
                            for action in [
                                DownloadAction::Pause,
                                DownloadAction::Resume,
                                DownloadAction::Cancel,
                            ] {
                                let f = Fixture::new(state, reason, resume, received, total);
                                let expected = legacy(&f).map(|(_, p)| expected(p, action));
                                let old = f.take_trace();
                                assert_eq!(allowed(&f, action), expected);
                                let new = f.take_trace();
                                assert_eq!(
                                    new,
                                    old.iter()
                                        .copied()
                                        .filter(|op| !matches!(op, Read::Received | Read::Total))
                                        .collect::<Vec<_>>()
                                );
                                assert_eq!(
                                    old.len() - new.len(),
                                    if state.is_ok() { 2 } else { 0 }
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn telemetry_values_and_native_read_order_unchanged() {
        for state in [
            Ok(State::Running),
            Ok(State::Completed),
            Ok(State::Interrupted),
            Ok(State::Other),
            Err("HRESULT"),
        ] {
            for reason in [Reason::UserPaused, Reason::UserCancelled, Reason::Other] {
                for resume in [true, false] {
                    for received in [i64::MIN, -1, 0, 42, i64::MAX] {
                        for total in [i64::MIN, -1, 0, 42, i64::MAX] {
                            let f = Fixture::new(state, reason, resume, received, total);
                            let old = legacy(&f);
                            let trace = f.take_trace();
                            assert_eq!(telemetry(&f), old);
                            assert_eq!(f.take_trace(), trace);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn fresh_reads_and_state_failure_never_reuse_old_guard() {
        let f = Fixture::new(Ok(State::Running), Reason::Other, false, 17, -1);
        assert_eq!(allowed(&f, DownloadAction::Pause), Ok(true));
        f.state.set(Ok(State::Interrupted));
        f.reason.set(Reason::UserPaused);
        f.resume.set(true);
        assert_eq!(allowed(&f, DownloadAction::Pause), Ok(false));
        assert_eq!(allowed(&f, DownloadAction::Resume), Ok(true));
        f.resume.set(false);
        assert_eq!(allowed(&f, DownloadAction::Resume), Ok(false));
        f.state.set(Ok(State::Completed));
        assert_eq!(allowed(&f, DownloadAction::Cancel), Ok(false));
        f.state.set(Err("HRESULT"));
        f.take_trace();
        assert_eq!(allowed(&f, DownloadAction::Pause), Err("HRESULT"));
        assert_eq!(f.take_trace(), [Read::State]);
    }
}
