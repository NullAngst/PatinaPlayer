//! Printing to the terminal the app was started from. A program with a
//! window of its own has nowhere to print unless it asks, so `--version`,
//! `--help` and a mistake on the command line would say nothing.

use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};

/// Print where the program that started this one does, if it has a console.
pub fn attach() {
    // Sent to a file or another program: that's already where it goes.
    // SAFETY: both only look at, or change, this process's own handles.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_err() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
