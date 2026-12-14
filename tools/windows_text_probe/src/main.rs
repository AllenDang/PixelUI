//! Diagnostic only: DirectWrite layout and a software-only WIC target.
#[cfg(windows)]
mod dwrite;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    dwrite::exercise()
}

#[cfg(not(windows))]
fn main() -> Result<(), &'static str> {
    Err("build this probe for a Windows target")
}
