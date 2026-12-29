//! Opt-in only for the explicit Windows Split fixture, not the browser itself.
pub(super) fn enabled(value: Option<&std::ffi::OsStr>) -> Result<bool, &'static str> {
    match value.map(std::ffi::OsStr::to_str) {
        None | Some(Some("0")) => Ok(false),
        Some(Some("1")) => Ok(true),
        _ => Err("Invalid LITERUST_SPLIT_LAB_REPRESENTATIVES"),
    }
}
