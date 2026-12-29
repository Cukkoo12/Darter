//! The Windows copy window, split by what each part does.


use darter::engine::{ErrorItem, Stats};
use darter::{report::human_bytes, shell, shutdown, walk};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontIndirectW, GetDC, GetDeviceCaps, GetSysColor, GetSysColorBrush, ReleaseDC,
    SetBkColor, COLOR_WINDOW, HDC, LOGPIXELSY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod text;
mod state;
mod entry;
mod phone_paste;
mod window;
mod conflict;
mod errors;
mod admin;
mod off;

use text::*;
use state::*;
use phone_paste::*;
use window::*;
use conflict::*;
use errors::*;
use admin::*;
use off::*;

pub use entry::main;
