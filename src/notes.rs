//! Local profile notes. Field-level changes keep separate edits independent.

use std::{collections::HashSet, rc::Rc};

use serde::{Deserialize, Serialize};

use crate::storage::{compact_title, valid_web_url};

const MAX_NOTES: usize = 64;
const MAX_BODY: usize = 20_000;
const MAX_NOTE_BYTES: usize = 768 * 1024;
const MAX_ID: u64 = (1 << 52) - 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub edited_at: u64,
}

impl Note {
    fn bytes(&self) -> usize {
        self.title.len() + self.body.len() + self.url.as_ref().map_or(0, String::len)
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Notebook {
    last_id: u64,
    entries: Vec<Rc<Note>>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Edit {
    Title { value: String },
    Body { value: String },
}

impl Notebook {
    pub fn entries(&self) -> &[Rc<Note>] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Only an unused notebook can be omitted from the saved profile. The
    /// last allocated ID stays reserved after the final entry is removed.
    pub fn is_pristine(&self) -> bool {
        self.last_id == 0 && self.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<&Note> {
        self.entries
            .iter()
            .find(|note| note.id == id)
            .map(Rc::as_ref)
    }

    pub fn create(&mut self, now: u64) -> Option<u64> {
        self.add(String::new(), String::new(), now)
    }

    fn add(&mut self, title: String, body: String, now: u64) -> Option<u64> {
        if self.entries.len() >= MAX_NOTES
            || self.last_id >= MAX_ID
            || self.bytes().saturating_add(title.len() + body.len()) > MAX_NOTE_BYTES
        {
            return None;
        }
        self.last_id += 1;
        self.entries.push(Rc::new(Note {
            id: self.last_id,
            title,
            body,
            url: None,
            edited_at: now,
        }));
        Some(self.last_id)
    }

    pub fn edit(&mut self, id: u64, edit: Edit, now: u64) -> bool {
        let Some(note) = self.get(id) else {
            return false;
        };
        let mut replacement = note.clone();
        match edit {
            Edit::Title { value } => replacement.title = compact_title(value.trim()),
            Edit::Body { value } => replacement.body = value.chars().take(MAX_BODY).collect(),
        }
        self.replace(replacement, now)
    }

    pub fn set_link(&mut self, id: u64, url: Option<&str>, now: u64) -> bool {
        let Some(note) = self.get(id) else {
            return false;
        };
        if url.is_some_and(|url| !valid_web_url(url)) {
            return false;
        }
        let mut replacement = note.clone();
        replacement.url = url.map(str::to_owned);
        self.replace(replacement, now)
    }

    fn replace(&mut self, mut note: Note, now: u64) -> bool {
        let Some(index) = self.entries.iter().position(|item| item.id == note.id) else {
            return false;
        };
        if self.bytes() - self.entries[index].bytes() + note.bytes() > MAX_NOTE_BYTES {
            return false;
        }
        if self.entries[index].as_ref() != &note {
            note.edited_at = now;
            self.entries[index] = Rc::new(note);
        }
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let old_len = self.entries.len();
        self.entries.retain(|note| note.id != id);
        self.entries.len() != old_len
    }

    fn bytes(&self) -> usize {
        self.entries.iter().map(|note| note.bytes()).sum()
    }

    pub fn clean(&mut self, legacy: &mut String) {
        let mut ids = HashSet::new();
        let mut total = 0;
        let mut highest = self.last_id.min(MAX_ID);
        self.entries.retain_mut(|item| {
            if !(1..=MAX_ID).contains(&item.id) {
                return false;
            }
            highest = highest.max(item.id);
            if ids.len() >= MAX_NOTES || ids.contains(&item.id) {
                return false;
            }
            let note = Rc::make_mut(item);
            note.title = compact_title(note.title.trim());
            note.body = note.body.chars().take(MAX_BODY).collect();
            note.url = note.url.take().filter(|url| valid_web_url(url));
            // Migrate whole notes only: a later smaller note can still fit.
            let size = note.bytes();
            if size > MAX_NOTE_BYTES - total {
                return false;
            }
            total += size;
            ids.insert(note.id);
            true
        });
        self.last_id = highest;
        if !legacy.is_empty() {
            let body: String = legacy.chars().take(MAX_BODY).collect();
            if self.entries.iter().any(|note| note.body == body)
                || self.add(String::new(), body, 0).is_some()
            {
                legacy.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_used_notebook_reserves_ids_across_profile_save_and_reload() {
        use crate::storage::BrowserData;
        let mut data = BrowserData::default();
        let pristine = serde_json::to_value(&data).unwrap();
        assert!(pristine.get("notebook").is_none());
        let mut legacy: BrowserData = serde_json::from_value(pristine).unwrap();
        assert_eq!(legacy.notebook.create(1), Some(1));

        let id = data.notebook.create(1).unwrap();
        assert!(data.notebook.remove(id));
        let dir = std::env::temp_dir().join(crate::profile::unique_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("profile.json");
        data.save(&path).unwrap();
        let mut reloaded = BrowserData::load(&path).unwrap();
        std::fs::remove_dir_all(dir).unwrap();

        assert!(reloaded.notebook.entries().is_empty());
        let next = reloaded.notebook.create(2).unwrap();
        assert_eq!(next, id + 1);
        assert!(!reloaded.notebook.edit(
            id,
            Edit::Body {
                value: "old edit".into()
            },
            3,
        ));
        assert_eq!(reloaded.notebook.get(next).unwrap().body, "");
    }

    #[test]
    fn restored_notebook_obeys_entry_limit_after_rejecting_invalid_ids() {
        let mut entries = vec![serde_json::json!({"id":0,"title":"","body":""})];
        entries.extend(
            (1..=MAX_NOTES + 2)
                .map(|id| serde_json::json!({"id":id,"title":"kept","body":"ordinary text"})),
        );
        let mut notebook: Notebook =
            serde_json::from_value(serde_json::json!({"entries":entries})).unwrap();
        notebook.clean(&mut String::new());
        assert_eq!(notebook.entries().len(), MAX_NOTES);
        assert_eq!(notebook.entries().last().unwrap().id, MAX_NOTES as u64);
        assert!(notebook.create(1).is_none());
        let once = notebook.clone();
        notebook.clean(&mut String::new());
        assert_eq!(notebook, once);
        assert!(notebook.remove(1));
        assert_eq!(notebook.create(1), Some((MAX_NOTES + 3) as u64));
    }

    #[test]
    fn restored_notebook_enforces_total_utf8_budget_without_splitting_notes() {
        let body = "📝".repeat(MAX_BODY);
        let fit = MAX_NOTE_BYTES / body.len();
        let mut entries: Vec<_> = (1..=fit + 1)
            .map(|id| serde_json::json!({"id":id,"title":"","body":body}))
            .collect();
        entries.push(serde_json::json!({"id":50,"title":"later","body":"short"}));
        let mut notebook: Notebook =
            serde_json::from_value(serde_json::json!({"entries":entries})).unwrap();
        notebook.clean(&mut String::new());
        assert!(notebook.bytes() <= MAX_NOTE_BYTES);
        assert_eq!(notebook.entries().len(), fit + 1);
        assert!(notebook.get((fit + 1) as u64).is_none());
        assert_eq!(notebook.get(1).unwrap().body, body);
        assert_eq!(notebook.get(50).unwrap().body, "short");
    }

    #[test]
    fn migration_keeps_exact_legacy_content_once() {
        let mut notebook = Notebook::default();
        let mut legacy = "  Старые заметки\nstripped?  ".into();
        let expected = String::clone(&legacy);
        notebook.clean(&mut legacy);
        assert!(legacy.is_empty());
        assert_eq!(notebook.entries()[0].body, expected);
        legacy = expected;
        notebook.clean(&mut legacy);
        assert!(legacy.is_empty());
        assert_eq!(notebook.entries().len(), 1);
    }

    #[test]
    fn field_edits_keep_other_fields_and_ids_are_never_reused() {
        let mut notebook = Notebook::default();
        let id = notebook.create(1).unwrap();
        assert!(notebook.edit(
            id,
            Edit::Body {
                value: "Body".into()
            },
            2
        ));
        assert!(notebook.set_link(id, Some("https://site.example/"), 3));
        assert!(notebook.edit(
            id,
            Edit::Title {
                value: "Title".into()
            },
            4
        ));
        assert!(!notebook.set_link(id, Some("file:///invalid"), 5));
        assert_eq!(notebook.get(id).unwrap().body, "Body");
        assert_eq!(
            notebook.get(id).unwrap().url.as_deref(),
            Some("https://site.example/")
        );
        assert_eq!(notebook.get(id).unwrap().edited_at, 4);
        assert!(notebook.remove(id));
        assert!(!notebook.edit(
            id,
            Edit::Body {
                value: "Stale".into()
            },
            6
        ));
        assert_ne!(notebook.create(7), Some(id));
    }
}
