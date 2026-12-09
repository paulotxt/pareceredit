//! Operating-system specific code. Nothing outside this module calls OS APIs.

#[cfg(windows)]
mod windows;

use std::io;
use std::process::Child;

/// Makes `child` die when this process dies, however this process ends.
pub fn kill_with_parent(child: &Child) -> io::Result<()> {
    #[cfg(windows)]
    {
        windows::assign_to_kill_on_close_job(child)
    }
    #[cfg(not(windows))]
    {
        // Linux and macOS support comes after Windows (docs/ESPECIFICACAO.md section 1).
        let _ = child;
        Ok(())
    }
}
