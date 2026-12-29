#[path = "../src/session_self_test/split_lab_gate.rs"]
mod split_lab_gate;

use std::ffi::OsStr;

#[test]
fn existing_native_split_tests_default_to_original_checks() {
    for value in [None, Some(OsStr::new("0"))] {
        assert_eq!(split_lab_gate::enabled(value), Ok(false));
    }
}

#[test]
fn only_exact_one_enables_representative_assertions() {
    assert_eq!(split_lab_gate::enabled(Some(OsStr::new("1"))), Ok(true));
    for value in ["", "2", "01", "true", "false", " 1", "1 ", "1\n", "０"] {
        assert!(split_lab_gate::enabled(Some(OsStr::new(value))).is_err());
    }
}

#[cfg(unix)]
#[test]
fn malformed_native_flag_is_not_treated_as_unset() {
    use std::os::unix::ffi::OsStrExt;
    assert!(split_lab_gate::enabled(Some(OsStr::from_bytes(&[0xff]))).is_err());
}

#[cfg(windows)]
#[test]
fn malformed_native_flag_is_not_treated_as_unset() {
    use std::os::windows::ffi::OsStringExt;
    let invalid = std::ffi::OsString::from_wide(&[0xd800]);
    assert!(split_lab_gate::enabled(Some(&invalid)).is_err());
}
