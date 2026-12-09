//! Event-driven access to the pedal through `IOHIDManager`.
//!
//! The manager only matches the pedal's vendor and product IDs, so other HID
//! devices are never enumerated. Plugging, unplugging and input reports all
//! arrive as run loop callbacks, so the thread sleeps until something happens.
//! The one exception is a pedal that is present but can't be opened (usually
//! because another app holds it); that state is retried every second.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_foundation::{
    CFDictionary, CFIndex, CFNumber, CFRetained, CFRunLoop, CFRunLoopRunResult, CFString,
    kCFRunLoopDefaultMode,
};
use objc2_io_kit::{
    IOHIDDevice, IOHIDManager, IOHIDReportType, IOReturn, kIOHIDOptionsTypeNone,
    kIOHIDOptionsTypeSeizeDevice, kIOReturnExclusiveAccess, kIOReturnNotPermitted,
    kIOReturnSuccess,
};

const ELGATO_VID: u16 = 0x0fd9;
const PEDAL_PID: u16 = 0x0086;

const NOT_FOUND: &str = "Stream Deck Pedal not found";
const REPORT_LEN: usize = 64;
const RETRY_INTERVAL_SECS: f64 = 1.0;
/// Effectively forever; what `CFRunLoopRun` itself uses.
const FOREVER_SECS: f64 = 1.0e10;

pub enum HidEvent<'a> {
    /// The pedal was opened; reports will follow.
    Opened,
    /// The pedal is missing or unusable, with a human-readable reason.
    Unavailable(String),
    /// A raw input report, starting with the report ID.
    Report(&'a [u8]),
}

struct State<H> {
    handler: H,
    device: Option<CFRetained<IOHIDDevice>>,
    opened: bool,
    last_error: Option<String>,
    stopped: bool,
    report: Box<[u8; REPORT_LEN]>,
}

impl<H: FnMut(HidEvent) -> bool> State<H> {
    fn emit(&mut self, event: HidEvent) {
        if !(self.handler)(event) {
            self.stopped = true;
        }
    }

    fn unavailable(&mut self, reason: String) {
        if self.last_error.as_ref() != Some(&reason) {
            self.emit(HidEvent::Unavailable(reason.clone()));
            self.last_error = Some(reason);
        }
    }

    /// Tries to open the current device. Leaves it closed on failure so the
    /// caller can retry.
    fn try_open(&mut self) {
        let Some(device) = self.device.clone() else {
            return;
        };
        let result = device.open(kIOHIDOptionsTypeSeizeDevice);
        if result != kIOReturnSuccess {
            self.unavailable(open_error(result));
            return;
        }
        let context = ptr::from_mut(self).cast::<c_void>();
        // SAFETY: the report buffer and `self` live until `run` returns, and
        // the device is closed before that.
        unsafe {
            device.register_input_report_callback(
                NonNull::new_unchecked(self.report.as_mut_ptr()),
                REPORT_LEN.cast_signed(),
                Some(on_report::<H>),
                context,
            );
        }
        self.opened = true;
        self.last_error = None;
        self.emit(HidEvent::Opened);
    }

    fn close(&mut self) {
        if let Some(device) = self.device.take()
            && self.opened
        {
            device.close(kIOHIDOptionsTypeNone);
        }
        self.opened = false;
    }
}

fn open_error(result: IOReturn) -> String {
    let code = result.cast_unsigned();
    if code == kIOReturnExclusiveAccess {
        "pedal is in use by another app (quit the Stream Deck app or another laminar-terrace)"
            .to_string()
    } else if code == kIOReturnNotPermitted {
        "not permitted to open the pedal".to_string()
    } else {
        format!("opening pedal failed (IOReturn {code:#x})")
    }
}

/// Watches for the pedal on the current thread's run loop and calls `handler`
/// with each event until it returns `false`. Blocks while doing so.
pub fn run<H: FnMut(HidEvent) -> bool>(handler: H) {
    // Callbacks reach the state through this raw pointer, so all access here
    // goes through it too. Freed at the end.
    let context = Box::into_raw(Box::new(State {
        handler,
        device: None,
        opened: false,
        last_error: None,
        stopped: false,
        report: Box::new([0; REPORT_LEN]),
    }));
    // SAFETY: `context` stays valid until the `Box::from_raw` below, and
    // callbacks never run while one of these short borrows is live.
    let state = || unsafe { &mut *context };

    let manager = IOHIDManager::new(None, kIOHIDOptionsTypeNone);
    let keys = [
        CFString::from_str("VendorID"),
        CFString::from_str("ProductID"),
    ];
    let values = [
        CFNumber::new_i32(ELGATO_VID.into()),
        CFNumber::new_i32(PEDAL_PID.into()),
    ];
    let matching = CFDictionary::from_slices(&[&*keys[0], &*keys[1]], &[&*values[0], &*values[1]]);
    // SAFETY: kCFRunLoopDefaultMode is an immutable static CFString.
    let mode = unsafe { kCFRunLoopDefaultMode }.expect("default run loop mode");
    let run_loop = CFRunLoop::current().expect("current run loop");
    let callback_context = context.cast::<c_void>();
    // SAFETY: the state outlives the manager's callbacks: the manager is
    // unscheduled before the state is freed. Callbacks only fire on this
    // thread's run loop.
    unsafe {
        manager.set_device_matching(Some(matching.as_opaque()));
        manager.register_device_matching_callback(Some(on_matched::<H>), callback_context);
        manager.register_device_removal_callback(Some(on_removed::<H>), callback_context);
        manager.schedule_with_run_loop(&run_loop, mode);
    }
    if manager.devices().is_none_or(|d| d.count() == 0) {
        state().unavailable(NOT_FOUND.to_string());
    }

    while !state().stopped {
        let retrying = state().device.is_some() && !state().opened;
        let timeout = if retrying {
            RETRY_INTERVAL_SECS
        } else {
            FOREVER_SECS
        };
        let result = CFRunLoop::run_in_mode(Some(mode), timeout, true);
        if result == CFRunLoopRunResult::TimedOut && retrying {
            state().try_open();
        }
    }

    state().close();
    // SAFETY: same run loop and mode as scheduled above.
    unsafe { manager.unschedule_from_run_loop(&run_loop, mode) };
    // SAFETY: allocated above; nothing references it any more.
    drop(unsafe { Box::from_raw(context) });
}

/// Recovers the state from a callback context.
///
/// # Safety
///
/// `context` must be the `State<H>` pointer passed by [`run`].
unsafe fn state<'a, H>(context: *mut c_void) -> &'a mut State<H> {
    // SAFETY: guaranteed by the caller.
    unsafe { &mut *context.cast::<State<H>>() }
}

unsafe extern "C-unwind" fn on_matched<H: FnMut(HidEvent) -> bool>(
    context: *mut c_void,
    _result: IOReturn,
    _sender: *mut c_void,
    device: NonNull<IOHIDDevice>,
) {
    // SAFETY: registered with a `State<H>` context in `run`.
    let state = unsafe { state::<H>(context) };
    if state.device.is_some() {
        return;
    }
    // SAFETY: IOKit passes a valid device; retaining keeps it alive.
    state.device = Some(unsafe { CFRetained::retain(device) });
    state.try_open();
}

unsafe extern "C-unwind" fn on_removed<H: FnMut(HidEvent) -> bool>(
    context: *mut c_void,
    _result: IOReturn,
    _sender: *mut c_void,
    device: NonNull<IOHIDDevice>,
) {
    // SAFETY: registered with a `State<H>` context in `run`.
    let state = unsafe { state::<H>(context) };
    if state
        .device
        .as_ref()
        .is_some_and(|d| ptr::eq(&raw const **d, device.as_ptr()))
    {
        // The device is gone; closing it is unnecessary.
        state.device = None;
        state.opened = false;
        state.last_error = None;
        state.unavailable(NOT_FOUND.to_string());
    }
}

unsafe extern "C-unwind" fn on_report<H: FnMut(HidEvent) -> bool>(
    context: *mut c_void,
    _result: IOReturn,
    _sender: *mut c_void,
    _type: IOHIDReportType,
    _report_id: u32,
    report: NonNull<u8>,
    len: CFIndex,
) {
    // SAFETY: registered with a `State<H>` context in `try_open`.
    let state = unsafe { state::<H>(context) };
    let len = usize::try_from(len).unwrap_or(0).min(REPORT_LEN);
    // Copy out of the registered buffer, which `state` owns.
    let mut bytes = [0u8; REPORT_LEN];
    // SAFETY: IOKit filled `report` (our buffer) with `len` bytes.
    unsafe { ptr::copy_nonoverlapping(report.as_ptr(), bytes.as_mut_ptr(), len) };
    state.emit(HidEvent::Report(&bytes[..len]));
}
