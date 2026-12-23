//! Talking to the Arduino LED-dome controller.
//!
//! The firmware (PTMController in the PTMGenerator repository) reads messages framed with
//! angle brackets and split on commas (`<ON,7>`, `<SHOOT,7>`, `<OFF>`) at 9600 baud. It
//! echoes status lines that nothing parses.
//!
//! Every method tolerates there being no port: a run can be started without a controller,
//! after the user has been asked.

use std::io::Write;
use std::time::Duration;

use crate::logging::log;

const BAUD_RATE: u32 = 9600;
const TIMEOUT: Duration = Duration::from_secs(2);
/// The Arduino resets when the port opens and cannot be talked to until its bootloader
/// has handed over.
pub const RESET_DELAY: Duration = Duration::from_secs(2);

pub type Connection = Box<dyn Write + Send>;
/// Opens a port by name; replaced by tests.
pub type Opener = Box<dyn FnMut(&str) -> Result<Connection, String> + Send>;

pub struct SerialController {
    connection: Option<Connection>,
    opener: Opener,
    reset_delay: Duration,
}

impl Default for SerialController {
    fn default() -> Self {
        Self::new(Box::new(open_port), RESET_DELAY)
    }
}

fn open_port(name: &str) -> Result<Connection, String> {
    let mut port = serialport::new(name, BAUD_RATE)
        .timeout(TIMEOUT)
        // pyserial raises DTR and RTS on every OS, and the rig has only ever been run that
        // way. This crate leaves DTR low on Windows unless told: the board would not reset.
        .dtr_on_open(true)
        .open()
        .map_err(|e| e.to_string())?;
    if let Err(e) = port.write_request_to_send(true) {
        log(&format!("Could not raise RTS on {name}: {e}"));
    }
    Ok(Box::new(port))
}

impl SerialController {
    pub fn new(opener: Opener, reset_delay: Duration) -> Self {
        Self {
            connection: None,
            opener,
            reset_delay,
        }
    }

    pub fn is_open(&self) -> bool {
        self.connection.is_some()
    }

    /// Opens `port`, unless one is open already. The board may be unplugged, held by another
    /// program or renumbered, so failing is ordinary and the reason is for the user to read.
    pub fn open(&mut self, port: &str) -> Result<(), String> {
        if self.is_open() {
            return Ok(());
        }
        log(&format!("Opening serial port {port}"));
        match (self.opener)(port) {
            Ok(connection) => {
                self.connection = Some(connection);
                std::thread::sleep(self.reset_delay);
                Ok(())
            }
            Err(reason) => {
                log(&format!("Could not open {port}: {reason}"));
                Err(reason)
            }
        }
    }

    /// Turns the LEDs off and releases the port. Safe when never opened.
    pub fn close(&mut self) {
        if self.is_open() {
            // The run is over either way; a board that has gone cannot be told.
            let _ = self.send("OFF");
            if let Some(mut connection) = self.connection.take() {
                let _ = connection.flush();
            }
        }
    }

    /// Lights an LED (0-based here, 1-based on the wire) and fires the shutter.
    pub fn shoot(&mut self, led: usize) -> Result<(), String> {
        self.send(&format!("SHOOT,{}", led + 1))
    }

    /// Frames and writes a message; discarded, with a note, if there is no port. After a
    /// failed write the port is released, so that it can be opened again.
    fn send(&mut self, message: &str) -> Result<(), String> {
        let framed = format!("<{message}>");
        let Some(connection) = &mut self.connection else {
            log(&format!("No serial port open, discarding: {framed}"));
            return Ok(());
        };
        log(&framed);
        connection.write_all(framed.as_bytes()).map_err(|e| {
            self.connection = None;
            log(&format!("Could not write {framed}: {e}"));
            e.to_string()
        })
    }
}

impl Drop for SerialController {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    /// What to open: `COM3`, `/dev/ttyACM0`.
    pub name: String,
    /// What the user recognises it by.
    pub description: String,
}

/// The serial ports currently present.
pub fn available_ports() -> Vec<PortInfo> {
    let ports = serialport::available_ports().unwrap_or_else(|e| {
        log(&format!("Could not list serial ports: {e}"));
        Vec::new()
    });
    ports
        .into_iter()
        .map(|port| PortInfo {
            description: match port.port_type {
                serialport::SerialPortType::UsbPort(usb) => usb
                    .product
                    .unwrap_or_else(|| format!("USB {:04x}:{:04x}", usb.vid, usb.pid)),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".to_owned(),
                _ => String::new(),
            },
            name: port.port_name,
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A port that records what is written, or refuses.
    #[derive(Clone, Default)]
    pub struct FakePort {
        pub sent: Arc<Mutex<String>>,
        /// Set to make opening, or an open port's writes, fail with this reason.
        pub broken: Arc<Mutex<Option<String>>>,
    }

    impl FakePort {
        pub fn controller(&self) -> SerialController {
            let port = self.clone();
            SerialController::new(
                Box::new(move |_| match &*port.broken.lock().unwrap() {
                    Some(reason) => Err(reason.clone()),
                    None => Ok(Box::new(port.clone())),
                }),
                Duration::ZERO,
            )
        }

        pub fn break_with(&self, reason: Option<&str>) {
            *self.broken.lock().unwrap() = reason.map(str::to_owned);
        }

        pub fn sent(&self) -> String {
            self.sent.lock().unwrap().clone()
        }
    }

    impl Write for FakePort {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if let Some(reason) = &*self.broken.lock().unwrap() {
                return Err(std::io::Error::other(reason.clone()));
            }
            self.sent
                .lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(bytes));
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakePort;

    #[test]
    fn messages_are_framed_and_leds_count_from_one() {
        let port = FakePort::default();
        let mut serial = port.controller();
        serial.open("COM3").unwrap();
        serial.shoot(0).unwrap();
        serial.shoot(49).unwrap();
        serial.close();
        assert_eq!(port.sent(), "<SHOOT,1><SHOOT,50><OFF>");
        assert!(!serial.is_open());
    }

    #[test]
    fn without_a_port_messages_are_discarded() {
        let port = FakePort::default();
        let mut serial = port.controller();
        assert_eq!(serial.shoot(3), Ok(()));
        serial.close();
        assert_eq!(port.sent(), "");
    }

    #[test]
    fn a_port_that_will_not_open_says_why() {
        let port = FakePort::default();
        port.break_with(Some("Access is denied."));
        assert_eq!(
            port.controller().open("COM3"),
            Err("Access is denied.".to_owned())
        );
    }

    #[test]
    fn a_lost_port_is_released_so_it_can_be_opened_again() {
        let port = FakePort::default();
        let mut serial = port.controller();
        serial.open("COM3").unwrap();
        port.break_with(Some("unplugged"));
        assert!(serial.shoot(0).is_err());
        assert!(!serial.is_open());
        port.break_with(None);
        serial.open("COM3").unwrap();
        serial.shoot(0).unwrap();
        assert_eq!(port.sent(), "<SHOOT,1>");
    }

    #[test]
    fn dropping_an_open_controller_turns_the_leds_off() {
        let port = FakePort::default();
        let mut serial = port.controller();
        serial.open("COM3").unwrap();
        drop(serial);
        assert_eq!(port.sent(), "<OFF>");
    }
}
