use anyhow::{Context, Result};
use hidapi::HidApi;

const ELGATO_VID: u16 = 0x0fd9;
const PEDAL_PID: u16 = 0x0086;

pub fn run() -> Result<()> {
    let api = HidApi::new().context("initializing hidapi")?;
    let device = api
        .open(ELGATO_VID, PEDAL_PID)
        .context("opening Stream Deck Pedal (is the Stream Deck app running?)")?;
    println!("Opened pedal. Press pedals; Ctrl-C to quit.");

    let mut buf = [0u8; 64];
    loop {
        let n = device.read(&mut buf).context("reading HID report")?;
        let hex: Vec<String> = buf[..n].iter().map(|b| format!("{b:02x}")).collect();
        println!("{n:>2} bytes: {}", hex.join(" "));
    }
}
