//! The window driven as a user would, with a pretend dome, camera and file dialogs.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ptmgenerator3_core::lights::light_vectors;
use ptmgenerator3_core::ptm::Ptm;
use serde_json::json;

use super::*;

/// A controller whose shutter puts a photograph, lit from the LED's direction, in `folder`.
struct Camera {
    folder: PathBuf,
    sent: Arc<Mutex<Vec<String>>>,
}

impl Write for Camera {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let message = String::from_utf8_lossy(bytes).into_owned();
        let mut sent = self.sent.lock().unwrap();
        if let Some(led) = message
            .strip_prefix("<SHOOT,")
            .and_then(|m| m.strip_suffix('>'))
        {
            let led = led.parse::<usize>().unwrap() - 1;
            let number = sent.len() + 1;
            std::fs::create_dir_all(&self.folder)?;
            let path = self.folder.join(format!("IMG_{number:04}.PNG"));
            let shade = (light_vectors(0)[led][2] * 200.0) as u8;
            let photograph = image::RgbImage::from_pixel(30, 20, image::Rgb([shade; 3]));
            photograph.save(&path).map_err(std::io::Error::other)?;
            let time = SystemTime::now() + Duration::from_secs(number as u64);
            std::fs::File::options()
                .write(true)
                .open(path)?
                .set_modified(time)?;
        }
        sent.push(message);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Rig {
    root: tempfile::TempDir,
    sent: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            sent: Arc::default(),
        }
    }

    fn dated(&self) -> PathBuf {
        self.root.path().join("2026_12_23")
    }

    fn output(&self) -> PathBuf {
        self.root.path().join("표본 1.ptm")
    }

    fn preferences_file(&self) -> PathBuf {
        self.root.path().join("config/preferences.json")
    }

    fn sent(&self) -> String {
        self.sent.lock().unwrap().concat()
    }

    /// The window, with the given preferences and the folder already chosen.
    fn window(&self, preferences: serde_json::Value) -> Harness<'static, App> {
        let file = self.preferences_file();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, preferences.to_string()).unwrap();
        let (root, output) = (self.root.path().to_owned(), self.output());
        let (folder, sent) = (self.dated(), self.sent.clone());
        let millisecond = Duration::from_millis(1);
        let parts = Parts {
            preferences: Preferences::open_at(&file, &[]),
            make_serial: Box::new(move || {
                let (folder, sent) = (folder.clone(), sent.clone());
                let open = move |port: &str| match port {
                    "COM3" => Ok(Box::new(Camera {
                        folder: folder.clone(),
                        sent: sent.clone(),
                    }) as Box<dyn Write + Send>),
                    _ => Err("Access is denied.".to_owned()),
                };
                SerialController::new(Box::new(open), Duration::ZERO)
            }),
            list_ports: Box::new(|| {
                vec![PortInfo {
                    name: "COM3".into(),
                    description: "Arduino Uno".into(),
                }]
            }),
            timing: Timing {
                tick: millisecond,
                test_settle: millisecond,
                test_interval: millisecond,
            },
            dialogs: FileDialogs {
                pick_folder: Box::new(move |_, _| Some(root.clone())),
                save_ptm: Box::new(move |_, _| Some(output.clone())),
            },
        };
        let mut window = Harness::builder()
            .with_size(egui::vec2(1200.0, 700.0))
            .allow_missing_glyphs()
            .build_eframe(|cc| App::new(cc, parts));
        window.state_mut().open_directory();
        window.state_mut().status = None;
        window.step();
        window
    }
}

fn wait(window: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    let give_up = Instant::now() + Duration::from_secs(20);
    while !done(window.state()) {
        assert!(Instant::now() < give_up, "waited in vain for: {what}");
        std::thread::sleep(Duration::from_millis(2));
        window.step();
    }
    window.run_steps(2);
}

fn click(window: &mut Harness<'_, App>, label: &str) {
    window
        .get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    window.run_steps(3);
}

fn filenames(app: &App) -> Vec<&str> {
    app.slots.iter().map(|s| s.filename.as_str()).collect()
}

#[test]
fn from_the_first_shot_to_the_ptm() {
    let rig = Rig::new();
    let mut window =
        rig.window(json!({"serial_port": "COM3", "Number_of_LEDs": 8, "post_shutter_polling": 0}));
    click(&mut window, "Take All Pictures");
    wait(&mut window, "the run", |app| {
        app.slots.len() == 8 && app.run == Run::Idle
    });
    assert!(rig.sent().starts_with("<SHOOT,1><SHOOT,2>"));
    assert!(rig.sent().ends_with("<SHOOT,8><OFF>"));
    assert_eq!(window.state().capture_directory, Some(rig.dated()));
    // In the table and under the photograph.
    assert_eq!(window.query_all_by_label("IMG_0008.PNG").count(), 2);

    // The table is where the photographs are, and opening the folder shows it again.
    let saved = read_csv(&rig.dated().join(CSV_NAME)).unwrap();
    assert_eq!(saved, window.state().slots);

    click(&mut window, "Generate PTM");
    wait(&mut window, "the fit", |app| app.fit.is_none());
    let ptm = Ptm::open(&rig.output()).unwrap();
    assert_eq!((ptm.width, ptm.height), (30, 20));
    assert!(window.state().dialogs.is_empty());
    assert!(rig.dated().join("2026_12_23.lp").exists());
}

#[test]
fn a_refused_port_asks_and_cancel_keeps_the_table() {
    let rig = Rig::new();
    let mut window = rig.window(json!({"serial_port": "COM9", "post_shutter_polling": 0}));
    window.state_mut().slots = vec![CaptureSlot::missing(0)];
    click(&mut window, "Take All Pictures");
    wait(&mut window, "the question", |app| !app.dialogs.is_empty());
    assert!(
        window
            .query_by_label_contains("Access is denied.")
            .is_some()
    );
    click(&mut window, "Cancel");
    assert_eq!(
        (window.state().run, window.state().slots.len()),
        (Run::Idle, 1)
    );
}

#[test]
fn trying_it_without_hardware_leaves_no_table_behind() {
    let rig = Rig::new();
    let mut window =
        rig.window(json!({"Number_of_LEDs": 2, "RetryCount": 0, "post_shutter_polling": 0}));
    click(&mut window, "Take All Pictures");
    wait(&mut window, "the question", |app| !app.dialogs.is_empty());
    click(&mut window, "Continue anyway");
    wait(&mut window, "the run", |app| {
        app.slots.len() == 2 && app.run == Run::Idle
    });
    assert_eq!(filenames(window.state()), ["-", "-"]);
    assert!(!rig.root.path().join(CSV_NAME).exists());
    let generate = window.get_by_role_and_label(egui::accesskit::Role::Button, "Generate PTM");
    assert!(
        generate.accesskit_node().is_disabled(),
        "there is nothing to fit"
    );
}

#[test]
fn only_the_selected_rows_are_retaken() {
    let rig = Rig::new();
    let old: Vec<_> = (0..5)
        .map(|led| CaptureSlot::captured_at(led, &rig.dated().join(format!("old{led}.jpg"))))
        .collect();
    write_csv(&rig.root.path().join(CSV_NAME), &old).unwrap();
    let mut window = rig.window(json!({"serial_port": "COM3", "post_shutter_polling": 0}));
    assert_eq!(window.state().slots, old);

    window.get_by_label("old1.jpg").click();
    window.run_steps(2);
    window
        .get_by_label("old3.jpg")
        .click_modifiers(Modifiers::COMMAND);
    window.run_steps(2);
    assert_eq!(window.state().selected, BTreeSet::from([1, 3]));
    click(&mut window, "Retake Picture");
    wait(&mut window, "the retake", |app| {
        app.run == Run::Idle && app.slots[3].filename.starts_with("IMG")
    });
    let expected = [
        "old0.jpg",
        "IMG_0001.PNG",
        "old2.jpg",
        "IMG_0002.PNG",
        "old4.jpg",
    ];
    assert_eq!(filenames(window.state()), expected);
    assert_eq!(rig.sent(), "<SHOOT,2><SHOOT,4><OFF>");
}

#[test]
fn rows_are_selected_like_in_any_list() {
    let rig = Rig::new();
    let mut window = rig.window(json!({}));
    let app = window.state_mut();
    app.slots = (0..6).map(CaptureSlot::missing).collect();
    app.select(1, Modifiers::NONE);
    app.select(4, Modifiers::SHIFT);
    assert_eq!(app.selected, BTreeSet::from([1, 2, 3, 4]));
    app.select(2, Modifiers::COMMAND);
    assert_eq!(app.selected, BTreeSet::from([1, 3, 4]));
    window.key_press(Key::ArrowDown);
    window.run_steps(2);
    assert_eq!(window.state().selected, BTreeSet::from([3]));
}

#[test]
fn pause_continue_and_stop() {
    let rig = Rig::new();
    // Slow enough to act on: every look for a photograph waits a minute.
    let mut window = rig.window(json!({"serial_port": "COM3", "post_shutter_polling": 60}));
    click(&mut window, "Take All Pictures");
    wait(&mut window, "the start", |app| {
        app.run == Run::Running(RunKind::All)
    });
    click(&mut window, "Pause");
    wait(&mut window, "the pause", |app| {
        app.run == Run::Paused(RunKind::All)
    });
    click(&mut window, "Continue");
    wait(&mut window, "going on", |app| {
        app.run == Run::Running(RunKind::All)
    });

    // Closing the window now asks first.
    let viewport = window.input_mut().viewports.values_mut().next().unwrap();
    viewport.events.push(egui::ViewportEvent::Close);
    window.step();
    window
        .input_mut()
        .viewports
        .values_mut()
        .next()
        .unwrap()
        .events
        .clear();
    window.run_steps(2);
    assert!(
        window
            .query_by_label("A capture is running. Stop it and quit?")
            .is_some()
    );
    let cancel = window.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel");
    assert!(cancel.is_focused(), "Enter must not end the capture");
    click(&mut window, "Cancel");

    click(&mut window, "Stop");
    wait(&mut window, "the stop", |app| app.run == Run::Idle);
    assert!(rig.sent().ends_with("<OFF>"));
}

#[test]
fn preferences_are_kept_and_an_absent_port_is_not_forgotten() {
    let rig = Rig::new();
    let mut window = rig.window(json!({"serial_port": "COM7", "language": "ko"}));
    assert!(window.query_by_label("전체 촬영").is_some());
    window.state_mut().open_preferences();
    window.run_steps(3);
    let Some(Dialog::Preferences(form)) = window.state_mut().dialogs.last_mut() else {
        panic!("no preferences")
    };
    form.settings.language = Language::English;
    form.settings.retry_count = 7;
    click(&mut window, "확인");
    assert!(window.query_by_label("Take All Pictures").is_some());
    let kept = Settings::load(&Preferences::open_at(&rig.preferences_file(), &[]));
    assert_eq!(
        (kept.retry_count, kept.serial_port.as_deref()),
        (7, Some("COM7"))
    );
}

#[test]
fn a_test_shot_shows_the_photograph_and_records_nothing() {
    let rig = Rig::new();
    let mut window = rig.window(json!({"serial_port": "COM3", "post_shutter_polling": 0}));
    click(&mut window, "Test Shot");
    wait(&mut window, "the photograph", |app| {
        app.preview.is_ready() && app.run == Run::Idle
    });
    assert!(window.state().slots.is_empty());
    assert_eq!(rig.sent(), "<SHOOT,1><OFF>");
}

#[test]
fn about_can_be_opened_and_closed() {
    let rig = Rig::new();
    let mut window = rig.window(json!({}));
    window.get_by_label("Help").click();
    window.run_steps(3);
    window.get_by_label("About").click();
    window.run_steps(3);
    assert!(window.query_by_label(&build_info::summary()).is_some());
    click(&mut window, "Copy diagnostics");
    assert!(
        !window.state().dialogs.is_empty(),
        "copying does not close it"
    );
    click(&mut window, "OK");
    assert!(window.state().dialogs.is_empty());
}

#[test]
fn a_lamp_on_the_dome_selects_its_shot() {
    let rig = Rig::new();
    let mut window = rig.window(json!({}));
    window.state_mut().slots = (0..50).map(CaptureSlot::missing).collect();
    window.run_steps(2);
    let dome = window.get_by_label("Dome").rect();
    let radius = dome.width() / 2.0 - dome.width() / 30.0 * 1.6;
    let lamp = dome.center() + dome::positions(0)[17] * radius;
    window.hover_at(lamp);
    window.run_steps(2);
    window.drag_at(lamp);
    window.step();
    window.drop_at(lamp);
    window.run_steps(2);
    assert_eq!(window.state().selected, BTreeSet::from([17]));
}

#[test]
fn the_dome_shows_what_became_of_each_shot() {
    let rig = Rig::new();
    let mut window = rig.window(json!({"Number_of_LEDs": 5}));
    let app = window.state_mut();
    let photograph = |led| CaptureSlot::captured_at(led, Path::new("/d/a.jpg"));
    app.slots = vec![photograph(0), CaptureSlot::missing(1), photograph(2)];
    app.slots[2].include = false;
    app.handle(Event::Step {
        led: 3,
        event: StepEvent::Waiting,
    });
    let expected = [
        Lamp::Captured,
        Lamp::Missing,
        Lamp::LeftOut,
        Lamp::Firing,
        Lamp::Waiting,
    ];
    assert_eq!(app.lamps(), expected);
    app.handle(Event::Stopped);
    assert_eq!(app.lamps()[3], Lamp::Waiting);
}
