//! Pasting onto a phone.

use super::*;

/// Copies `items` into the phone folder over MTP (the way that was about
/// 4.6 times faster than Explorer in the phone test).
pub(super) fn copy_to_phone(target: &darter::phone::ShellTarget, items: &[PathBuf], err_asker: &ErrAsker) {
    let a = app();
    let t = &a.text;
    let stats = Arc::new(Stats::default());
    *a.cur.lock().unwrap() = Some(stats.clone());
    match darter::phone::open_target(target) {
        Ok(opened) => {
            let asker = PhoneAsker::default();
            let mut job = darter::phone::PhoneCopy::new(&opened.fs, &stats, &a.stop);
            job.on_conflict = Some(&asker);
            job.on_error = Some(err_asker);
            let sum = job.run(items, opened.folder, &opened.folder_name);
            let mut cur = a.cur.lock().unwrap();
            a.base_files.fetch_add(sum.files, Ordering::Relaxed);
            a.base_bytes.fetch_add(sum.bytes, Ordering::Relaxed);
            a.base_other.fetch_add(sum.skipped + sum.errors.len() as u64, Ordering::Relaxed);
            a.errors.lock().unwrap().extend(sum.errors);
            *cur = None;
        }
        Err(e) => {
            let message = if t.tr {
                format!(
                    "Telefona bağlanılamadı ({e}). Telefonun kilidi açık olsun ve USB ayarı \"Dosya aktarımı\" seçili olsun."
                )
            } else {
                format!("Could not connect to the phone ({e}). Unlock the phone and set USB to \"File transfer\".")
            };
            *a.cur.lock().unwrap() = None;
            a.errors.lock().unwrap().push(ErrorItem {
                path: PathBuf::from(&target.device_name),
                message,
            });
        }
    }
}

/// Copies the items copied on the phone into the folder `dest`.
pub(super) fn copy_from_phone(items: &[darter::phone::ShellTarget], dest: &std::path::Path, err_asker: &ErrAsker) {
    let a = app();
    let t = &a.text;
    let stats = Arc::new(Stats::default());
    *a.cur.lock().unwrap() = Some(stats.clone());
    match darter::phone::open_items(items) {
        Ok(opened) => {
            let missing = opened.missing.len() as u64;
            {
                let mut errs = a.errors.lock().unwrap();
                for name in &opened.missing {
                    errs.push(ErrorItem {
                        path: PathBuf::from(name),
                        message: t
                            .t("telefonda bulunamadı (taşınmış ya da silinmiş olabilir)", "not found on the phone (it may have been moved or deleted)")
                            .into(),
                    });
                }
            }
            a.base_other.fetch_add(missing, Ordering::Relaxed);
            let asker = PullAsker::default();
            let mut job = darter::phone::PhonePull::new(&opened.fs, &stats, &a.stop);
            job.on_conflict = Some(&asker);
            job.on_error = Some(err_asker);
            let sum = job.run(&opened.items, dest, &|files, bytes| {
                a.total_files.store(files + missing, Ordering::Relaxed);
                a.total_bytes.store(bytes, Ordering::Relaxed);
                a.counted.store(true, Ordering::Relaxed);
            });
            let mut cur = a.cur.lock().unwrap();
            a.base_files.fetch_add(sum.files, Ordering::Relaxed);
            a.base_bytes.fetch_add(sum.bytes, Ordering::Relaxed);
            a.base_other.fetch_add(sum.skipped + sum.errors.len() as u64, Ordering::Relaxed);
            a.errors.lock().unwrap().extend(sum.errors);
            *cur = None;
        }
        Err(e) => {
            let device = items.first().map(|i| i.device_name.clone()).unwrap_or_default();
            let message = if e.kind() == std::io::ErrorKind::InvalidInput {
                if t.tr {
                    format!("Telefonda kopyalananlar okunamadı ({e}). Bir klasörün içindeki dosya ya da klasörleri kopyalayın.")
                } else {
                    format!("Could not read what was copied on the phone ({e}). Copy files or folders inside a folder.")
                }
            } else if t.tr {
                format!(
                    "Telefona bağlanılamadı ({e}). Telefonun kilidi açık olsun ve USB ayarı \"Dosya aktarımı\" seçili olsun."
                )
            } else {
                format!("Could not connect to the phone ({e}). Unlock the phone and set USB to \"File transfer\".")
            };
            *a.cur.lock().unwrap() = None;
            a.errors.lock().unwrap().push(ErrorItem {
                path: PathBuf::from(device),
                message,
            });
        }
    }
}

/// The same-name question for a file copied from the phone into a folder on the PC.
#[derive(Default)]
pub(super) struct PullAsker {
    pub(super) for_all: Mutex<Option<darter::Conflict>>,
}

impl darter::phone::PullConflictAsk for PullAsker {
    fn ask(
        &self,
        dst: &std::path::Path,
        src_size: u64,
        src_modified: Option<std::time::SystemTime>,
        dst_meta: &std::fs::Metadata,
    ) -> darter::Conflict {
        let _one = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.for_all.lock().unwrap();
        if let Some(c) = *all {
            return c;
        }
        if app().stop.load(Ordering::Relaxed) {
            return darter::Conflict::Cancel;
        }
        let (answer, same_for_rest) = conflict_dialog(dst, (src_size, src_modified), dst_meta);
        if answer == darter::Conflict::Cancel {
            on_button();
        } else if same_for_rest {
            *all = Some(answer);
        }
        answer
    }
}

/// The same-name question for a file on the phone.
#[derive(Default)]
pub(super) struct PhoneAsker {
    pub(super) for_all: Mutex<Option<darter::Conflict>>,
}

impl darter::phone::PhoneConflictAsk for PhoneAsker {
    fn ask(
        &self,
        _src: &std::path::Path,
        folder: &str,
        name: &str,
        other: &str,
        src_size: u64,
        dst_size: u64,
    ) -> darter::Conflict {
        let _one = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.for_all.lock().unwrap();
        if let Some(c) = *all {
            return c;
        }
        if app().stop.load(Ordering::Relaxed) {
            return darter::Conflict::Cancel;
        }
        let (answer, same_for_rest) =
            conflict_dialog_parts(name, folder, other, (src_size, false), (dst_size, false));
        if answer == darter::Conflict::Cancel {
            on_button();
        } else if same_for_rest {
            *all = Some(answer);
        }
        answer
    }
}
