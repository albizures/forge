//! Whether a pane's shell is at its prompt, and nothing else runs under it. No herdr request
//! tells, so the shell's own terminal is asked: a shell that edits a line takes its input
//! unbuffered and echoes it itself. A startup file that does the same is taken for a prompt.
use rustix::{
    fs::OFlags,
    termios::{LocalModes, tcgetattr},
};
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{FileTypeExt, OpenOptionsExt},
};

/// Whether the terminal of this process is in line-editing mode. Where it cannot be read, as on
/// systems without `/proc`, it is not.
pub(super) fn edits_a_line(process: u32) -> bool {
    let input = format!("/proc/{process}/fd/0");
    // Nothing else is opened, since that may do something.
    if !fs::metadata(&input).is_ok_and(|found| found.file_type().is_char_device()) {
        return false;
    }
    let flags = OFlags::NOCTTY | OFlags::NONBLOCK;
    let Ok(terminal) = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits().cast_signed())
        .open(input)
    else {
        return false;
    };
    tcgetattr(terminal).is_ok_and(|settings| {
        !settings
            .local_modes
            .intersects(LocalModes::ICANON | LocalModes::ECHO)
    })
}

/// Whether a process is known to have no children. One that left its session is no child any more.
pub(super) fn has_no_children(process: u32) -> bool {
    fs::read_to_string(format!("/proc/{process}/task/{process}/children"))
        .is_ok_and(|children| children.trim().is_empty())
}
