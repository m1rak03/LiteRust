//! Bounded local sheet copy. Values remain typed strings; no formula execution
//! or network access takes place during the native save.
use crate::office_document::{create_without_replacing, selected_path, SAVE_GATE};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    version: u8,
    rows: Vec<Vec<Cell>>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Cell {
    kind: Kind,
    value: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Text,
    Number,
    Formula,
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid or oversized local sheet",
    )
}
impl Sheet {
    pub fn validate(&self) -> io::Result<()> {
        if self.version != 1 || self.rows.is_empty() || self.rows.len() > 128 {
            return Err(invalid());
        }
        let cols = self.rows[0].len();
        if cols == 0 || cols > 26 {
            return Err(invalid());
        }
        let mut size = 0;
        for row in &self.rows {
            if row.len() != cols {
                return Err(invalid());
            }
            for cell in row {
                size += cell.value.len();
                if size > 256 * 1024
                    || cell.value.encode_utf16().count() > 2048
                    || cell.value.contains('\0')
                {
                    return Err(invalid());
                }
                match cell.kind {
                    Kind::Formula if !cell.value.starts_with('=') => return Err(invalid()),
                    Kind::Number if !cell.value.parse::<f64>().is_ok_and(f64::is_finite) => {
                        return Err(invalid())
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
    /// Explicit Save Copy only. Never replace an unrelated file selected by mistake.
    pub fn save_copy(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        let path = selected_path(path)?;
        let _gate = SAVE_GATE
            .lock()
            .map_err(|_| io::Error::other("Office save unavailable"))?;
        let bytes = serde_json::to_vec(self).map_err(|_| invalid())?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err(invalid());
        }
        create_without_replacing(&path, &bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_copy_round_trip_preserves_formula_and_does_not_clobber() {
        let path = std::env::temp_dir().join(format!(
            "literust-sheet-{}.json",
            crate::profile::unique_id().unwrap()
        ));
        let sheet:Sheet=serde_json::from_str(r#"{"version":1,"rows":[[{"kind":"text","value":"Итого"},{"kind":"formula","value":"=SUM(A1:A2)"}]]}"#).unwrap();
        assert!(sheet.save_copy(&path).is_ok());
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(serde_json::from_slice::<Sheet>(&bytes).unwrap(), sheet);
        assert!(sheet.save_copy(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn invalid_sheet_rejected() {
        let sheet: Sheet = serde_json::from_str(
            r#"{"version":1,"rows":[[{"kind":"formula","value":"SUM(A1:A2)"}]]}"#,
        )
        .unwrap();
        assert!(sheet.validate().is_err());
    }
}
