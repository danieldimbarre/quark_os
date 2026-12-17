//! USB Serial/JTAG: the port that carries the log and the console.
//!
//! The log and the console share one transmitter. The async halves of the driver cannot be sent
//! across threads, which the logger requires, so the port stays in blocking mode and the console
//! polls the receiver.

use core::{cell::RefCell, convert::Infallible, fmt};

use critical_section::Mutex;
use embedded_io::{ErrorType, Write};
use esp_hal::{
    Blocking,
    peripherals::USB_DEVICE,
    usb::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagPin, UsbSerialJtagRx, UsbSerialJtagTx},
};
use static_cell::StaticCell;

type Tx = UsbSerialJtagTx<'static, Blocking>;

static TX: Mutex<RefCell<Option<Tx>>> = Mutex::new(RefCell::new(None));

/// Runs `f` with the transmitter.
///
/// Does nothing before [`init`], or when a fault interrupted the driver in the middle of a write.
fn with_tx(f: impl FnOnce(&mut Tx)) {
    critical_section::with(|cs| {
        if let Ok(mut tx) = TX.borrow(cs).try_borrow_mut()
            && let Some(tx) = tx.as_mut()
        {
            f(tx);
        }
    });
}

/// Writer handed to the logger. A host that is not reading is not an error.
struct Output;

impl ErrorType for Output {
    type Error = Infallible;
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> Result<usize, Infallible> {
        with_tx(|tx| _ = Write::write_all(tx, bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> Result<(), Infallible> {
        with_tx(|tx| _ = tx.flush());
        Ok(())
    }
}

/// Console side of the serial port.
pub struct Serial {
    rx: UsbSerialJtagRx<'static, Blocking>,
}

impl Serial {
    /// Takes what the host has sent, without waiting. Returns the number of bytes read.
    pub fn read(&mut self, buffer: &mut [u8]) -> usize {
        self.rx.read_buffered(buffer).unwrap_or(0)
    }

    /// Queues bytes for the host. They leave on [`Self::flush`] or when a packet fills up.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        _ = Output.write(bytes);
    }

    /// Sends the queued bytes.
    pub fn flush(&mut self) {
        _ = Output.flush();
    }
}

impl fmt::Write for Serial {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.write_bytes(text.as_bytes());
        Ok(())
    }
}

/// Installs the logger on the port and returns the console side. Called once, at start-up.
#[expect(
    clippy::expect_used,
    reason = "start-up only, and the board passes the fixed USB pins"
)]
pub(crate) fn init(
    usb: USB_DEVICE<'static>,
    dp: impl UsbSerialJtagPin + 'static,
    dm: impl UsbSerialJtagPin + 'static,
) -> Serial {
    static OUTPUT: StaticCell<Output> = StaticCell::new();

    let (rx, tx) = UsbSerialJtag::new(usb, dp, dm, Default::default())
        .expect("USB Serial/JTAG configuration")
        .split();
    critical_section::with(|cs| TX.borrow(cs).replace(Some(tx)));
    esp_log::init(OUTPUT.init(Output));

    Serial { rx }
}
