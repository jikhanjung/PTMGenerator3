//! Sequencing a capture run, one tick per second.
//!
//! Each slot goes `idle -> preparing -> polling -> (recorded | retake) -> next slot` and the
//! run ends when the queue drains. Firing the shutter and looking for the file are passed in,
//! so the policy can be tested without a controller, a camera or a clock.

use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Preparing,
    Polling,
}

/// What one tick did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepEvent {
    Preparing,
    Waiting,
    Captured,
    Retaking,
    GaveUp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepResult<T> {
    pub event: StepEvent,
    /// Set when a slot was decided: the LED, and its image or `None` for a missing shot.
    pub recorded: Option<(usize, Option<T>)>,
    /// True once the queue has drained and the run is over.
    pub finished: bool,
}

impl<T> StepResult<T> {
    fn going_on(event: StepEvent) -> Self {
        Self {
            event,
            recorded: None,
            finished: false,
        }
    }
}

/// The LEDs still to shoot, and the state of the current one.
#[derive(Debug)]
pub struct CaptureSession {
    queue: VecDeque<usize>,
    /// Ticks to let the camera settle after the shutter before looking for a file.
    preparation_ticks: u32,
    /// The tick, counted from the shutter, after which a shot is given up on.
    polling_timeout: u32,
    max_retakes: u32,
    status: Status,
    ticks: u32,
    retakes: u32,
    current: Option<usize>,
}

impl CaptureSession {
    pub fn new(
        indices: impl IntoIterator<Item = usize>,
        preparation_ticks: u32,
        polling_timeout: u32,
        max_retakes: u32,
    ) -> Self {
        let mut queue: VecDeque<usize> = indices.into_iter().collect();
        let current = queue.pop_front();
        Self {
            queue,
            preparation_ticks,
            polling_timeout,
            max_retakes,
            status: Status::Idle,
            ticks: 0,
            retakes: 0,
            current,
        }
    }

    /// The LED being shot, or `None` once the run is over.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// Advances one tick.
    ///
    /// `shoot(led)` lights the LED and fires. If it fails the session has not moved: the
    /// same tick can be tried again once the controller is back.
    pub fn step<T, E>(
        &mut self,
        shoot: impl FnOnce(usize) -> Result<(), E>,
        poll: impl FnOnce() -> Option<T>,
    ) -> Result<StepResult<T>, E> {
        let Some(led) = self.current else {
            return Ok(StepResult {
                finished: true,
                ..StepResult::going_on(StepEvent::GaveUp)
            });
        };
        match self.status {
            Status::Idle => {
                shoot(led)?;
                self.status = Status::Preparing;
                self.ticks += 1;
                Ok(StepResult::going_on(StepEvent::Preparing))
            }
            Status::Preparing => {
                if self.ticks >= self.preparation_ticks {
                    self.status = Status::Polling;
                }
                self.ticks += 1;
                Ok(StepResult::going_on(StepEvent::Preparing))
            }
            Status::Polling => {
                if let Some(image) = poll() {
                    return Ok(self.finish_slot(StepEvent::Captured, led, Some(image)));
                }
                if self.ticks < self.polling_timeout {
                    self.ticks += 1;
                    return Ok(StepResult::going_on(StepEvent::Waiting));
                }
                if self.retakes < self.max_retakes {
                    self.retakes += 1;
                    self.ticks = 0;
                    self.status = Status::Idle;
                    return Ok(StepResult::going_on(StepEvent::Retaking));
                }
                Ok(self.finish_slot(StepEvent::GaveUp, led, None))
            }
        }
    }

    fn finish_slot<T>(&mut self, event: StepEvent, led: usize, image: Option<T>) -> StepResult<T> {
        self.ticks = 0;
        self.retakes = 0;
        self.status = Status::Idle;
        self.current = self.queue.pop_front();
        StepResult {
            event,
            recorded: Some((led, image)),
            finished: self.current.is_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps `ticks` times with canned poll results; returns the results and the shots fired.
    fn drive(
        session: &mut CaptureSession,
        polls: &[Option<&'static str>],
        ticks: usize,
    ) -> (Vec<StepResult<&'static str>>, Vec<usize>, usize) {
        let mut canned = polls.iter().copied();
        let (mut shots, mut polled) = (Vec::new(), 0);
        let results = (0..ticks)
            .map(|_| {
                session
                    .step::<_, ()>(
                        |led| {
                            shots.push(led);
                            Ok(())
                        },
                        || {
                            polled += 1;
                            canned.next().flatten()
                        },
                    )
                    .unwrap()
            })
            .collect();
        (results, shots, polled)
    }

    fn count(results: &[StepResult<&str>], event: StepEvent) -> usize {
        results.iter().filter(|r| r.event == event).count()
    }

    #[test]
    fn an_empty_run_is_already_over() {
        let mut session = CaptureSession::new([], 2, 5, 0);
        assert_eq!(session.current(), None);
        let (results, shots, _) = drive(&mut session, &[], 1);
        assert!(results[0].finished && shots.is_empty());
    }

    #[test]
    fn the_camera_settles_before_anything_looks_for_a_file() {
        let mut session = CaptureSession::new([0], 2, 5, 0);
        let (_, shots, polled) = drive(&mut session, &[], 3);
        assert_eq!((shots, polled), (vec![0], 0));
        assert_eq!(session.status(), Status::Polling);
    }

    #[test]
    fn an_image_records_the_slot_and_moves_on() {
        let mut session = CaptureSession::new([3, 7], 1, 5, 0);
        let (results, ..) = drive(&mut session, &[Some("a.jpg")], 3);
        assert_eq!(results[2].recorded, Some((3, Some("a.jpg"))));
        assert_eq!(
            (session.current(), session.status()),
            (Some(7), Status::Idle)
        );
        assert_eq!((session.ticks, session.retakes), (0, 0));
    }

    #[test]
    fn a_shot_that_never_arrives_is_recorded_as_missing() {
        let mut session = CaptureSession::new([0, 1], 1, 2, 0);
        let (results, ..) = drive(&mut session, &[], 3);
        assert_eq!(results[2].event, StepEvent::GaveUp);
        assert_eq!(results[2].recorded, Some((0, None)));
        assert!(!results[2].finished);
    }

    #[test]
    fn retakes_fire_once_per_attempt_up_to_the_limit() {
        let mut session = CaptureSession::new([0], 1, 1, 2);
        let (results, shots, _) = drive(&mut session, &[], 20);
        assert_eq!(count(&results, StepEvent::Retaking), 2);
        assert_eq!(shots, [0, 0, 0]);
    }

    #[test]
    fn a_retake_that_succeeds_records_the_image() {
        let mut session = CaptureSession::new([0], 1, 1, 1);
        let (results, ..) = drive(&mut session, &[None, Some("late.jpg")], 6);
        assert_eq!(results[5].recorded, Some((0, Some("late.jpg"))));
        assert!(results[5].finished);
    }

    #[test]
    fn a_failed_shutter_leaves_the_session_where_it_was() {
        let mut session = CaptureSession::new([4], 1, 5, 0);
        assert_eq!(
            session.step::<(), _>(|_| Err("unplugged"), || None),
            Err("unplugged")
        );
        assert_eq!(
            (session.status(), session.current()),
            (Status::Idle, Some(4))
        );
        let (_, shots, _) = drive(&mut session, &[], 1);
        assert_eq!(shots, [4]);
    }

    /// The tick on which PTMGenerator2 polls and gives up, with the values the app uses.
    #[test]
    fn the_schedule_matches_ptmgenerator2() {
        let mut session = CaptureSession::new([0], 2, 5, 0);
        let (results, _, polled) = drive(&mut session, &[], 6);
        let events: Vec<_> = results.iter().map(|r| r.event).collect();
        use StepEvent::*;
        assert_eq!(
            events,
            [Preparing, Preparing, Preparing, Waiting, Waiting, GaveUp]
        );
        assert_eq!(polled, 3);
    }
}
