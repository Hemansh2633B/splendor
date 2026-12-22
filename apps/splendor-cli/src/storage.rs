//! Offline maintenance of a data directory: verification, garbage collection, backup, restore.

use std::path::{Path, PathBuf};
use std::time::Duration;

use splendor_storage::SplendorStore;

pub const HELP: &str = "Usage: splendor-cli storage <action>\n  verify                              check the database and every referenced file\n  gc [--apply] [--min-age-seconds N]  list (or with --apply, delete) unreferenced files\n  backup DIR                          write a verified copy into an empty directory\n  restore BACKUP_DIR TARGET_DIR       restore a verified backup into an empty directory\nverify, gc and backup use SPLENDOR_DATA_DIR. gc keeps files newer than one hour by default.";

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// Run a `storage` action and print its JSON report. Returns `false` if problems were found.
pub fn run(mut args: impl Iterator<Item = String>, data_dir: &Path) -> Result<bool, Failure> {
    let action = args.next().ok_or(HELP)?;
    let open = || -> Result<SplendorStore, Failure> {
        // Opening creates a missing store, which would make an empty check look successful.
        if !data_dir.join("splendor.sqlite").is_file() {
            return Err(format!("No Splendor data at '{}'", data_dir.display()).into());
        }
        Ok(SplendorStore::open(data_dir)?)
    };
    let (report, ok) = match action.as_str() {
        "verify" => {
            no_more(args)?;
            let report = open()?.verify_integrity()?;
            (serde_json::to_value(&report)?, report.ok)
        }
        "gc" => {
            let mut apply = false;
            let mut min_age = Duration::from_secs(3600);
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--apply" => apply = true,
                    "--min-age-seconds" => {
                        let value = args.next().ok_or(HELP)?;
                        min_age = Duration::from_secs(value.parse()?);
                    }
                    _ => return Err(HELP.into()),
                }
            }
            let report = open()?.gc(min_age, !apply)?;
            (serde_json::to_value(&report)?, true)
        }
        "backup" => {
            let target = PathBuf::from(args.next().ok_or(HELP)?);
            no_more(args)?;
            let report = open()?.backup_to(&target)?;
            (serde_json::to_value(&report)?, report.ok)
        }
        "restore" => {
            let source = PathBuf::from(args.next().ok_or(HELP)?);
            let target = PathBuf::from(args.next().ok_or(HELP)?);
            no_more(args)?;
            let report = SplendorStore::restore(&source, &target)?;
            (serde_json::to_value(&report)?, report.ok)
        }
        _ => return Err(HELP.into()),
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(ok)
}

fn no_more(mut args: impl Iterator<Item = String>) -> Result<(), Failure> {
    match args.next() {
        Some(extra) => Err(format!("Unexpected argument '{extra}'\n{HELP}").into()),
        None => Ok(()),
    }
}
