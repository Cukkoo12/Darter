//! darterw.exe: the copy window used by the "Paste with Darter" menu.
//! Same engine as darter.exe, but shows a window with progress, speed,
//! the current file and a Cancel button instead of a console.
//!
//! Usage: darterw --paste FOLDER
//!        darterw --paste-item %I   (the item Explorer's menu was opened on: a
//!        folder, a drive or a folder inside a phone)
//!        Files copied in a phone folder (Ctrl+C there puts no file paths on the clipboard)
//!        are pulled from the phone into the folder.
//!        darterw --paste FOLDER --admin ITEM...   (run again with administrator
//!        permission: copies ITEM... and skips what is already there unchanged;
//!        --admin-off instead of --admin also turns the PC off when done)

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("darterw is the Windows copy window; use darter on this system.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(windows)]
mod win;
