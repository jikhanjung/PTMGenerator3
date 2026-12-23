//! Drives a capture on its own thread: the serial port, the clock and the watched folder.
//!
//! PTMGenerator2 did this in a one-second timer of the window and slept there, up to several
//! seconds at a time. Here the window sends [`Command`]s and renders [`Event`]s, and every
//! wait ends early when a command arrives. The schedule of a run is the same.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crate::capture_session::{CaptureSession, Status, StepEvent};
use crate::images::find_newest_image;
use crate::logging::log;
use crate::serial::SerialController;
use crate::settings::{POLLING_TIMEOUT, PREPARATION_TICKS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    /// A new table from the first LED on.
    All,
    /// Rows of the present table again.
    Retake,
    /// LED 1 once; nothing is recorded.
    Test,
}

/// Everything a run needs to know, fixed when it starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub kind: RunKind,
    pub leds: Vec<usize>,
    pub port: Option<String>,
    /// Go ahead when there is no controller: the user has been asked.
    pub without_controller: bool,
    /// The folder the user chose. Watched with everything beneath it until a shot lands.
    pub monitor_root: PathBuf,
    /// The folder the shots arrive in, once one has.
    pub capture_directory: Option<PathBuf>,
    pub max_retakes: u32,
    /// How long to wait before each look for a new photograph.
    pub post_shutter_polling: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Start(Plan),
    Pause,
    Continue,
    Stop,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The run did not start. `reason` is `None` when no port is configured. To go ahead,
    /// send the plan back with `without_controller`.
    ControllerUnavailable {
        plan: Plan,
        reason: Option<String>,
    },
    Started(RunKind),
    /// The folder the shots are arriving in has been found.
    Adopted(PathBuf),
    Step {
        led: usize,
        event: StepEvent,
    },
    Recorded {
        led: usize,
        path: Option<PathBuf>,
    },
    Paused,
    Continued,
    /// The controller has gone; the run is paused, and Continue opens the port again.
    ControllerLost(String),
    Stopped,
    Finished,
    TestShot(Option<PathBuf>),
}

/// The waits, shortened by tests.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub tick: Duration,
    /// Before the first look after a test shot, and between looks.
    pub test_settle: Duration,
    pub test_interval: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(1),
            test_settle: Duration::from_secs(1),
            test_interval: Duration::from_secs(3),
        }
    }
}

const TEST_LOOKS: u32 = 5;

/// The handle the window holds. Dropping it stops the run, turns the LEDs off and waits for
/// the thread.
pub struct CaptureWorker {
    commands: Sender<Command>,
    events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureWorker {
    /// `wake` is called after every event, from the worker's thread.
    pub fn spawn(
        serial: SerialController,
        timing: Timing,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (commands, inbox) = mpsc::channel();
        let (outbox, events) = mpsc::channel();
        let worker = Worker {
            inbox,
            outbox,
            wake: Box::new(wake),
            serial,
            timing,
            newer_than: SystemTime::now(),
        };
        Self {
            commands,
            events,
            thread: Some(std::thread::spawn(move || worker.run())),
        }
    }

    pub fn send(&self, command: Command) {
        // The thread outlives this handle unless it has panicked, which the log then says.
        if self.commands.send(command).is_err() {
            log("The capture thread is gone");
        }
    }

    pub fn try_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// True if the thread has died, which only a panic can cause.
    pub fn is_gone(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    #[cfg(test)]
    fn wait_event(&self) -> Event {
        self.events
            .recv_timeout(Duration::from_secs(20))
            .expect("an event")
    }
}

impl Drop for CaptureWorker {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker {
    inbox: Receiver<Command>,
    outbox: Sender<Event>,
    wake: Box<dyn Fn() + Send>,
    serial: SerialController,
    timing: Timing,
    /// The time of the last photograph accepted, or when the run started.
    newer_than: SystemTime,
}

/// Why a run ended.
#[derive(PartialEq)]
enum End {
    Finished,
    Stopped,
    Shutdown,
}

/// What came of a wait.
enum Wait {
    Elapsed,
    Command(Command),
}

impl Worker {
    fn run(mut self) {
        loop {
            match self.inbox.recv() {
                Ok(Command::Start(plan)) => {
                    if self.start(plan) == End::Shutdown {
                        break;
                    }
                }
                Ok(Command::Shutdown) | Err(_) => break,
                // Left over from a run that ended in the meantime.
                Ok(_) => {}
            }
        }
        self.serial.close();
    }

    fn emit(&self, event: Event) {
        let _ = self.outbox.send(event);
        (self.wake)();
    }

    /// Waits until `deadline` or for a command, whichever is first.
    fn wait_until(&self, deadline: Option<Instant>) -> Wait {
        let received = match deadline {
            None => self
                .inbox
                .recv()
                .map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => self
                .inbox
                .recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match received {
            Ok(command) => Wait::Command(command),
            Err(RecvTimeoutError::Timeout) => Wait::Elapsed,
            Err(RecvTimeoutError::Disconnected) => Wait::Command(Command::Shutdown),
        }
    }

    fn start(&mut self, mut plan: Plan) -> End {
        let opened = match &plan.port {
            Some(port) => self.serial.open(port).map_err(Some),
            None => Err(None),
        };
        if let Err(reason) = opened
            && !plan.without_controller
        {
            self.emit(Event::ControllerUnavailable { plan, reason });
            return End::Stopped;
        }
        log(&format!(
            "Starting: {:?}, {} shots",
            plan.kind,
            plan.leds.len()
        ));
        self.newer_than = SystemTime::now();
        self.emit(Event::Started(plan.kind));
        let end = match plan.kind {
            RunKind::Test => self.test_shot(&mut plan),
            RunKind::All | RunKind::Retake => self.capture(&mut plan),
        };
        self.serial.close();
        match end {
            End::Finished if plan.kind != RunKind::Test => self.emit(Event::Finished),
            End::Stopped => self.emit(Event::Stopped),
            _ => {}
        }
        end
    }

    fn capture(&mut self, plan: &mut Plan) -> End {
        let mut session = CaptureSession::new(
            plan.leds.iter().copied(),
            PREPARATION_TICKS,
            POLLING_TIMEOUT,
            plan.max_retakes,
        );
        if session.current().is_none() {
            return End::Finished;
        }
        let had_controller = self.serial.is_open();
        // While polling, a tick is two waits: until it is due, and then for the photograph.
        let mut due = Instant::now() + self.timing.tick;
        let mut looking: Option<Instant> = None;
        let mut paused = false;
        loop {
            let deadline = (!paused).then_some(looking.unwrap_or(due));
            match self.wait_until(deadline) {
                Wait::Command(Command::Shutdown) => return End::Shutdown,
                Wait::Command(Command::Stop) => return End::Stopped,
                Wait::Command(Command::Pause) => {
                    paused = true;
                    self.emit(Event::Paused);
                    continue;
                }
                Wait::Command(Command::Continue) if paused => {
                    if let (true, Some(port)) = (had_controller, &plan.port)
                        && let Err(reason) = self.serial.open(port)
                    {
                        self.emit(Event::ControllerLost(reason));
                        continue;
                    }
                    paused = false;
                    looking = None;
                    due = Instant::now() + self.timing.tick;
                    self.emit(Event::Continued);
                    continue;
                }
                Wait::Command(_) => continue,
                Wait::Elapsed => {}
            }
            let now = Instant::now();
            if looking.is_none() {
                due = now + self.timing.tick;
                if session.status() == Status::Polling {
                    looking = Some(now + plan.post_shutter_polling);
                    continue;
                }
            }
            looking = None;

            let Some(led) = session.current() else {
                return End::Finished;
            };
            // Looked up here, because stepping borrows the serial port.
            let photograph = match session.status() {
                Status::Polling => self.look(plan),
                _ => None,
            };
            match session.step(|led| self.serial.shoot(led), || photograph) {
                Ok(result) => {
                    self.emit(Event::Step {
                        led,
                        event: result.event,
                    });
                    if let Some((led, path)) = result.recorded {
                        self.emit(Event::Recorded { led, path });
                    }
                    if result.finished {
                        return End::Finished;
                    }
                }
                Err(reason) => {
                    paused = true;
                    self.emit(Event::ControllerLost(reason));
                }
            }
        }
    }

    fn test_shot(&mut self, plan: &mut Plan) -> End {
        if let Err(reason) = self.serial.shoot(0) {
            log(&format!("Test shot failed: {reason}"));
            self.emit(Event::TestShot(None));
            return End::Finished;
        }
        let mut next = Instant::now() + self.timing.test_settle;
        for _ in 0..TEST_LOOKS {
            next += self.timing.test_interval + plan.post_shutter_polling;
            loop {
                match self.wait_until(Some(next)) {
                    Wait::Elapsed => break,
                    Wait::Command(Command::Shutdown) => return End::Shutdown,
                    Wait::Command(Command::Stop) => return End::Stopped,
                    Wait::Command(_) => {}
                }
            }
            if let Some(path) = self.look(plan) {
                self.emit(Event::TestShot(Some(path)));
                return End::Finished;
            }
        }
        self.emit(Event::TestShot(None));
        End::Finished
    }

    /// Looks for a photograph newer than the last one. The first one of a run says which
    /// folder the camera software files them into; from then on only that is searched.
    fn look(&mut self, plan: &mut Plan) -> Option<PathBuf> {
        let (directory, recursive) = match &plan.capture_directory {
            Some(directory) => (directory, false),
            None => (&plan.monitor_root, true),
        };
        let (path, modified) = find_newest_image(directory, self.newer_than, recursive)?;
        self.newer_than = modified;
        if plan.capture_directory.is_none()
            && let Some(parent) = path.parent()
        {
            log(&format!("Capturing into {}", parent.display()));
            plan.capture_directory = Some(parent.to_owned());
            self.emit(Event::Adopted(parent.to_owned()));
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::testing::FakePort;
    use std::io::Write;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    const FAST: Timing = Timing {
        tick: Duration::from_millis(2),
        test_settle: Duration::from_millis(2),
        test_interval: Duration::from_millis(2),
    };

    /// A controller whose shutter leaves a photograph in `folder`, except for the listed shots.
    fn camera(port: &FakePort, folder: PathBuf, fails: &'static [usize]) -> SerialController {
        struct Camera {
            port: FakePort,
            folder: PathBuf,
            fails: &'static [usize],
            shots: Arc<Mutex<usize>>,
        }
        impl Write for Camera {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                let written = self.port.write(bytes)?;
                if bytes.starts_with(b"<SHOOT") {
                    let mut shots = self.shots.lock().unwrap();
                    *shots += 1;
                    if !self.fails.contains(&*shots) {
                        std::fs::create_dir_all(&self.folder)?;
                        let path = self.folder.join(format!("IMG_{:04}.JPG", *shots));
                        // Clearly after the one before, whatever the file system's clock.
                        let time = SystemTime::now() + Duration::from_secs(*shots as u64);
                        std::fs::File::create(path)?.set_modified(time)?;
                    }
                }
                Ok(written)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (port, shots) = (port.clone(), Arc::new(Mutex::new(0)));
        SerialController::new(
            Box::new(move |_| match &*port.broken.lock().unwrap() {
                Some(reason) => Err(reason.clone()),
                None => Ok(Box::new(Camera {
                    port: port.clone(),
                    folder: folder.clone(),
                    fails,
                    shots: shots.clone(),
                })),
            }),
            Duration::ZERO,
        )
    }

    fn plan(kind: RunKind, leds: Vec<usize>, root: &Path) -> Plan {
        Plan {
            kind,
            leds,
            port: Some("COM3".to_owned()),
            without_controller: false,
            monitor_root: root.to_owned(),
            capture_directory: None,
            max_retakes: 1,
            post_shutter_polling: Duration::from_millis(1),
        }
    }

    /// Everything up to and including the event `last` accepts.
    fn events_until(worker: &CaptureWorker, last: impl Fn(&Event) -> bool) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            let event = worker.wait_event();
            let done = last(&event);
            events.push(event);
            if done {
                return events;
            }
        }
    }

    fn recorded(events: &[Event]) -> Vec<(usize, Option<String>)> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Recorded { led, path } => {
                    let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
                    Some((*led, path.as_ref().map(name)))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_whole_run_with_a_retake_and_a_missing_shot() {
        let root = tempfile::tempdir().unwrap();
        let dated = root.path().join("2026_12_23");
        let port = FakePort::default();
        // Shot 2 is lost and retaken; shots 4 and 5 are LED 3 and its only retake.
        let worker = CaptureWorker::spawn(camera(&port, dated.clone(), &[2, 4, 5]), FAST, || {});
        worker.send(Command::Start(plan(
            RunKind::All,
            vec![0, 1, 2, 3],
            root.path(),
        )));
        let events = events_until(&worker, |e| *e == Event::Finished);
        assert_eq!(events[0], Event::Started(RunKind::All));
        assert_eq!(
            events
                .iter()
                .filter(|e| **e == Event::Adopted(dated.clone()))
                .count(),
            1
        );
        let name = |n: usize| Some(format!("IMG_{n:04}.JPG"));
        assert_eq!(
            recorded(&events),
            [(0, name(1)), (1, name(3)), (2, None), (3, name(6))]
        );
        drop(worker);
        let shots = "<SHOOT,1><SHOOT,2><SHOOT,2><SHOOT,3><SHOOT,3><SHOOT,4><OFF>";
        assert_eq!(port.sent(), shots);
    }

    #[test]
    fn without_a_controller_the_user_is_asked_first() {
        let root = tempfile::tempdir().unwrap();
        let port = FakePort::default();
        port.break_with(Some("Access is denied."));
        let worker = CaptureWorker::spawn(port.controller(), FAST, || {});
        let asked = plan(RunKind::Retake, vec![5], root.path());
        worker.send(Command::Start(asked.clone()));
        let reason = Some("Access is denied.".to_owned());
        assert_eq!(
            worker.wait_event(),
            Event::ControllerUnavailable {
                plan: asked.clone(),
                reason
            }
        );

        let unset = Plan {
            port: None,
            ..asked.clone()
        };
        worker.send(Command::Start(unset.clone()));
        let event = worker.wait_event();
        assert_eq!(
            event,
            Event::ControllerUnavailable {
                plan: unset,
                reason: None
            }
        );

        worker.send(Command::Start(Plan {
            without_controller: true,
            ..asked
        }));
        let events = events_until(&worker, |e| *e == Event::Finished);
        assert_eq!(recorded(&events), [(5, None)]);
    }

    #[test]
    fn a_lost_controller_pauses_and_the_same_led_is_shot_after_continuing() {
        let root = tempfile::tempdir().unwrap();
        let port = FakePort::default();
        let worker = CaptureWorker::spawn(camera(&port, root.path().to_owned(), &[]), FAST, || {});
        worker.send(Command::Start(plan(RunKind::All, vec![0, 1], root.path())));
        events_until(&worker, |e| matches!(e, Event::Recorded { led: 0, .. }));
        // May be too late to stop the second shot; then there is nothing left to test.
        port.break_with(Some("unplugged"));
        let ended = |e: &Event| matches!(e, Event::ControllerLost(_) | Event::Finished);
        let events = events_until(&worker, ended);
        if events.last() == Some(&Event::Finished) {
            return;
        }
        worker.send(Command::Continue);
        assert_eq!(
            worker.wait_event(),
            Event::ControllerLost("unplugged".to_owned())
        );
        port.break_with(None);
        worker.send(Command::Continue);
        assert_eq!(worker.wait_event(), Event::Continued);
        let events = events_until(&worker, |e| *e == Event::Finished);
        assert_eq!(recorded(&events), [(1, Some("IMG_0002.JPG".to_owned()))]);
    }

    #[test]
    fn pausing_and_stopping_do_not_wait_for_the_clock() {
        let root = tempfile::tempdir().unwrap();
        let port = FakePort::default();
        let slow = Timing {
            tick: Duration::from_secs(3600),
            ..FAST
        };
        let worker = CaptureWorker::spawn(port.controller(), slow, || {});
        worker.send(Command::Start(plan(RunKind::All, vec![0, 1], root.path())));
        worker.send(Command::Pause);
        worker.send(Command::Continue);
        worker.send(Command::Stop);
        let events = events_until(&worker, |e| *e == Event::Stopped);
        let expected = [
            Event::Started(RunKind::All),
            Event::Paused,
            Event::Continued,
            Event::Stopped,
        ];
        assert_eq!(events, expected);
        // The LEDs go off, and the worker can start again.
        worker.send(Command::Start(plan(RunKind::Retake, vec![], root.path())));
        assert_eq!(worker.wait_event(), Event::Started(RunKind::Retake));
        assert_eq!(worker.wait_event(), Event::Finished);
        assert_eq!(port.sent(), "<OFF><OFF>");
    }

    #[test]
    fn a_test_shot_reports_the_photograph_or_its_absence() {
        let root = tempfile::tempdir().unwrap();
        let port = FakePort::default();
        let serial = camera(&port, root.path().to_owned(), &[2]);
        let worker = CaptureWorker::spawn(serial, FAST, || {});
        for expected in [Some(root.path().join("IMG_0001.JPG")), None] {
            worker.send(Command::Start(plan(RunKind::Test, vec![], root.path())));
            let events = events_until(&worker, |e| matches!(e, Event::TestShot(_)));
            assert_eq!(events.last(), Some(&Event::TestShot(expected)));
            // This camera's clock is ahead: its photograph would count as new again.
            let _ = std::fs::remove_file(root.path().join("IMG_0001.JPG"));
        }
    }

    #[test]
    fn closing_the_window_in_the_middle_turns_the_leds_off() {
        let root = tempfile::tempdir().unwrap();
        let port = FakePort::default();
        let worker = CaptureWorker::spawn(port.controller(), FAST, || {});
        worker.send(Command::Start(plan(RunKind::All, vec![0], root.path())));
        events_until(&worker, |e| matches!(e, Event::Step { .. }));
        drop(worker);
        assert_eq!(port.sent(), "<SHOOT,1><OFF>");
    }
}
