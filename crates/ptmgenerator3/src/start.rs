//! Opening the window with whatever graphics the computer has. The order of what is tried comes
//! from Modan3, where the default of wgpu did not open a window on a real Windows computer.

use std::sync::Arc;

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu::{Adapter, Backends, DeviceType, Surface};
use ptmgenerator3_core::logging;

/// One way to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Graphics {
    backends: Backends,
    /// Whether drawing without a graphics card will do.
    software: bool,
}

/// What to try, one after the other. `asked` is what the variable `WGPU_BACKEND` says.
///
/// wgpu would load everything there is and prefer Vulkan. On Windows that ends some programs
/// without an error: wgpu 30.0.2 crashes in the Vulkan drivers of older Intel graphics
/// (gfx-rs/wgpu#9845, fixed in 31), and OpenGL beside Vulkan in some of AMD (#9760). So Vulkan is
/// not tried there. wgpu refuses some old cards for Direct3D 12 and would draw in software; most
/// of these cards can do OpenGL.
fn attempts(asked: Option<Backends>, windows: bool) -> Vec<Graphics> {
    let any = |backends| Graphics {
        backends,
        software: true,
    };
    let card = |backends| Graphics {
        backends,
        software: false,
    };
    match asked {
        Some(backends) => vec![any(backends)],
        None if windows => vec![
            card(Backends::DX12),
            card(Backends::GL),
            any(Backends::DX12),
        ],
        None => vec![any(Backends::PRIMARY | Backends::GL)],
    }
}

fn configuration(graphics: Graphics) -> WgpuConfiguration {
    let mut new = WgpuSetupCreateNew::without_display_handle();
    new.instance_descriptor.backends = graphics.backends;
    if !graphics.software {
        new.native_adapter_selector = Some(Arc::new(best_card));
    }
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(new),
        ..Default::default()
    }
}

fn best_card(all: &[Adapter], surface: Option<&Surface<'_>>) -> Result<Adapter, String> {
    all.iter()
        .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
        .filter_map(|a| Some((rank(a.get_info().device_type)?, a)))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, a)| a.clone())
        .ok_or_else(|| "no graphics card can be used".to_owned())
}

/// Lower is better, `None` is drawing in software.
fn rank(device: DeviceType) -> Option<u8> {
    match device {
        DeviceType::DiscreteGpu => Some(0),
        DeviceType::IntegratedGpu => Some(1),
        DeviceType::VirtualGpu => Some(2),
        DeviceType::Other => Some(3),
        DeviceType::Cpu => None,
    }
}

/// Calls `open` until a window has opened, which `opened` tells, and returns when it has been
/// closed. The error says what went wrong with each way to draw.
pub fn run(
    opened: impl Fn() -> bool,
    open: impl FnMut(WgpuConfiguration) -> eframe::Result,
) -> Result<(), String> {
    forward_library_messages();
    try_each(&attempts(Backends::from_env(), cfg!(windows)), opened, open)
}

fn try_each(
    all: &[Graphics],
    opened: impl Fn() -> bool,
    mut open: impl FnMut(WgpuConfiguration) -> eframe::Result,
) -> Result<(), String> {
    let mut problems = Vec::new();
    for graphics in all {
        // Written before the driver is touched: one that crashes ends the program at once, and
        // this line is then the last in the log.
        logging::log(&format!("Opening the window with {graphics:?}"));
        match open(configuration(*graphics)) {
            Ok(()) => return Ok(()),
            Err(e) => {
                logging::log(&format!("That failed: {e}"));
                problems.push(format!("{:?}: {e}", graphics.backends));
            }
        }
        if opened() {
            break;
        }
    }
    Err(problems.join("\n"))
}

/// Sends what eframe and wgpu report to the log file.
struct Forward;

impl log::Log for Forward {
    fn enabled(&self, about: &log::Metadata) -> bool {
        let start = ["eframe", "egui_wgpu"];
        let talks = start.iter().any(|name| about.target().starts_with(name));
        about.level()
            <= if talks {
                log::Level::Info
            } else {
                log::Level::Warn
            }
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            logging::log(&format!(
                "{} {}: {}",
                record.level(),
                record.target(),
                record.args()
            ));
        }
    }

    fn flush(&self) {}
}

fn forward_library_messages() {
    if log::set_logger(&Forward).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn windows_tries_the_card_first_and_never_vulkan() {
        let all = attempts(None, true);
        assert!(all.iter().all(|g| !g.backends.contains(Backends::VULKAN)));
        let software: Vec<bool> = all.iter().map(|g| g.software).collect();
        assert_eq!(software, [false, false, true]);
        assert_eq!(all[0].backends, Backends::DX12);
    }

    #[test]
    fn what_the_user_asks_for_is_the_only_thing_tried() {
        let asked = attempts(Some(Backends::VULKAN), true);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].backends, Backends::VULKAN);
    }

    fn refused() -> eframe::Error {
        eframe::Error::AppCreation("refused".into())
    }

    #[test]
    fn goes_on_until_a_window_opens() {
        let calls = Cell::new(0);
        let result = try_each(
            &attempts(None, true),
            || false,
            |_| {
                calls.set(calls.get() + 1);
                if calls.get() < 3 {
                    Err(refused())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!((result, calls.get()), (Ok(()), 3));
    }

    #[test]
    fn does_not_open_a_second_window_after_one_failed_while_open() {
        let calls = Cell::new(0);
        let result = try_each(
            &attempts(None, true),
            || true,
            |_| {
                calls.set(calls.get() + 1);
                Err(refused())
            },
        );
        assert_eq!(calls.get(), 1);
        assert!(result.is_err_and(|e| e.contains("refused")));
    }
}
