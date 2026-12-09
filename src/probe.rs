use anyhow::Result;

use crate::hid::{self, HidEvent};

pub fn run() -> Result<()> {
    println!("Waiting for the pedal. Press pedals; Ctrl-C to quit.");
    hid::run(|event| {
        match event {
            HidEvent::Opened => println!("Opened pedal."),
            HidEvent::Unavailable(reason) => println!("{reason}"),
            HidEvent::Report(report) => {
                let hex: Vec<String> = report.iter().map(|b| format!("{b:02x}")).collect();
                println!("{:>2} bytes: {}", report.len(), hex.join(" "));
            }
        }
        true
    });
    Ok(())
}
