//! Explicit local work items. This module does not inspect tabs, navigate or schedule work.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckStep {
    pub text: String,
    pub checked: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionRow {
    pub option: String,
    pub criterion: String,
    pub value: String,
    pub source_url: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkData {
    Task {
        title: String,
        checklist: Vec<CheckStep>,
    },
    Deferred {
        title: String,
        url: String,
        context: String,
        due_at: Option<u64>,
    },
    Decision {
        title: String,
        rows: Vec<DecisionRow>,
    },
    Reading {
        title: String,
        url: String,
        minutes: Option<u16>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkItem {
    pub id: u64,
    pub revision: u64,
    pub done: bool,
    pub data: WorkData,
}
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct WorkItems {
    high_water: u64,
    entries: Vec<WorkItem>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkError {
    Invalid,
    Limit,
    Missing,
    Stale,
    Exhausted,
}
pub struct ReadingMatches<'a> {
    pub fits: Vec<&'a WorkItem>,
    pub unknown: Vec<&'a WorkItem>,
    pub total_minutes: u16,
}
const MAX_ITEMS: usize = 128;
const MAX_BYTES: usize = 256 * 1024;
const MAX_SAFE: u64 = (1 << 53) - 1;
const MAX_TIME: u64 = 253402300799; // Unix seconds, 9999-12-31T23:59:59Z.
const MAX_TITLE: usize = 512;

pub(crate) fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}
fn text_ok(s: &str, limit: usize) -> bool {
    s.len() <= limit && !s.chars().any(unsafe_char)
}
fn required(s: &str, limit: usize) -> bool {
    text_ok(s, limit) && !s.trim().is_empty()
}
pub(crate) fn web_url(s: &str) -> bool {
    if s.len() > crate::storage::MAX_URL_LEN
        || s.chars()
            .any(|c| unsafe_char(c) || c.is_whitespace() || c == '\\')
    {
        return false;
    }
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !authority.is_empty()
        && !authority.contains('@')
        && crate::storage::valid_web_url(s)
        && crate::security::safe_top_level_navigation(s)
}

impl WorkData {
    fn valid(&self) -> bool {
        match self {
            Self::Task { title, checklist } => {
                required(title, MAX_TITLE)
                    && checklist.len() <= 32
                    && checklist.iter().all(|s| required(&s.text, 512))
            }
            Self::Deferred {
                title,
                url,
                context,
                due_at,
            } => {
                required(title, MAX_TITLE)
                    && web_url(url)
                    && text_ok(context, 2048)
                    && (!context.trim().is_empty() || due_at.is_some())
                    && due_at.is_none_or(|t| t <= MAX_TIME)
            }
            Self::Decision { title, rows } => {
                required(title, MAX_TITLE)
                    && !rows.is_empty()
                    && rows.len() <= 64
                    && rows.iter().all(|r| {
                        required(&r.option, 256)
                            && required(&r.criterion, 256)
                            && required(&r.value, 1024)
                            && r.source_url.as_deref().is_none_or(web_url)
                    })
            }
            Self::Reading {
                title,
                url,
                minutes,
            } => required(title, MAX_TITLE) && web_url(url) && *minutes != Some(0),
        }
    }
    /// Literal case-insensitive substring search of explicit fields; never interpret a regex, URL or markup.
    fn matches(&self, needle: &str) -> bool {
        let has = |s: &str| needle.is_empty() || s.to_lowercase().contains(needle);
        match self {
            Self::Task { title, checklist } => has(title) || checklist.iter().any(|s| has(&s.text)),
            Self::Deferred {
                title,
                url,
                context,
                ..
            } => has(title) || has(url) || has(context),
            Self::Decision { title, rows } => {
                has(title)
                    || rows.iter().any(|r| {
                        has(&r.option)
                            || has(&r.criterion)
                            || has(&r.value)
                            || r.source_url.as_deref().is_some_and(has)
                    })
            }
            Self::Reading { title, url, .. } => has(title) || has(url),
        }
    }
}

// Compact serde_json is the format used by the profile writer. Count escaped bytes, not characters.
fn encoded_len(value: &impl Serialize) -> usize {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut c = Counter(0);
    if serde_json::to_writer(&mut c, value).is_err() {
        usize::MAX
    } else {
        c.0
    }
}

impl WorkItems {
    pub fn is_pristine(&self) -> bool {
        self.high_water == 0 && self.entries.is_empty()
    }
    pub fn entries(&self) -> &[WorkItem] {
        &self.entries
    }
    pub fn get(&self, id: u64) -> Option<&WorkItem> {
        self.entries.iter().find(|r| r.id == id)
    }
    pub fn create(&mut self, data: WorkData) -> Result<u64, WorkError> {
        if self.entries.len() >= MAX_ITEMS {
            return Err(WorkError::Limit);
        }
        if !data.valid() {
            return Err(WorkError::Invalid);
        }
        if self.high_water >= MAX_SAFE {
            return Err(WorkError::Exhausted);
        }
        self.high_water += 1;
        self.entries.push(WorkItem {
            id: self.high_water,
            revision: 1,
            done: false,
            data,
        });
        if encoded_len(self) > MAX_BYTES {
            self.entries.pop();
            self.high_water -= 1;
            return Err(WorkError::Limit);
        }
        Ok(self.high_water)
    }
    fn find_revision(&self, id: u64, revision: u64) -> Result<usize, WorkError> {
        let pos = self
            .entries
            .iter()
            .position(|r| r.id == id)
            .ok_or(WorkError::Missing)?;
        if self.entries[pos].revision != revision {
            return Err(WorkError::Stale);
        }
        Ok(pos)
    }
    fn commit(&mut self, pos: usize, mut next: WorkItem) -> Result<(), WorkError> {
        if self.entries[pos] == next {
            return Ok(());
        }
        if next.revision >= MAX_SAFE {
            return Err(WorkError::Exhausted);
        }
        next.revision += 1;
        let old = std::mem::replace(&mut self.entries[pos], next);
        if encoded_len(self) > MAX_BYTES {
            self.entries[pos] = old;
            return Err(WorkError::Limit);
        }
        Ok(())
    }
    pub fn replace(&mut self, id: u64, revision: u64, data: WorkData) -> Result<(), WorkError> {
        let pos = self.find_revision(id, revision)?;
        let old = &self.entries[pos];
        if !data.valid() || std::mem::discriminant(&old.data) != std::mem::discriminant(&data) {
            return Err(WorkError::Invalid);
        }
        self.commit(
            pos,
            WorkItem {
                id,
                revision,
                done: old.done,
                data,
            },
        )
    }
    pub fn set_done(&mut self, id: u64, revision: u64, done: bool) -> Result<(), WorkError> {
        let pos = self.find_revision(id, revision)?;
        self.commit(
            pos,
            WorkItem {
                done,
                ..self.entries[pos].clone()
            },
        )
    }
    pub fn remove(&mut self, id: u64, revision: u64) -> Result<(), WorkError> {
        let pos = self.find_revision(id, revision)?;
        self.entries.remove(pos);
        Ok(())
    }
    pub fn unfinished(&self, query: &str) -> Vec<&WorkItem> {
        if !text_ok(query, 512) {
            return Vec::new();
        }
        let needle = query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|r| !r.done && r.data.matches(&needle))
            .collect()
    }
    /// Filtering is read-only, including when called repeatedly after the due time.
    pub fn due(&self, now: u64) -> Vec<&WorkItem> {
        self.entries
            .iter()
            .filter(|r| !r.done && matches!(r.data,WorkData::Deferred{due_at:Some(t),..} if t<=now))
            .collect()
    }
    /// First fit in saved order against remaining minutes. Unknown estimates never consume time.
    pub fn reading_for(&self, budget: u16) -> ReadingMatches<'_> {
        let mut m = ReadingMatches {
            fits: vec![],
            unknown: vec![],
            total_minutes: 0,
        };
        for r in self.entries.iter().filter(|r| !r.done) {
            match r.data {
                WorkData::Reading { minutes: None, .. } => m.unknown.push(r),
                WorkData::Reading {
                    minutes: Some(n), ..
                } if n <= budget - m.total_minutes => {
                    m.total_minutes += n;
                    m.fits.push(r);
                }
                _ => (),
            }
        }
        m
    }
}

// Old profiles omit the field (Default). Only this extension is recovered on malformed data;
// ProfileData's other members are neither required nor touched. Reserve even skipped IDs.
impl From<serde_json::Value> for WorkItems {
    fn from(mut v: serde_json::Value) -> Self {
        use std::collections::HashSet;
        let mut s = Self {
            high_water: v
                .get("high_water")
                .and_then(|a| a.as_u64())
                .unwrap_or(MAX_SAFE)
                .min(MAX_SAFE),
            entries: Vec::new(),
        };
        let Some(rows) = v.get_mut("entries").and_then(|r| r.as_array_mut()) else {
            // With a damaged collection the recorded allocator may be stale.
            // Unlike an absent legacy field, this cannot prove IDs are unused.
            s.high_water = MAX_SAFE;
            return s;
        };
        let id_of = |row: &serde_json::Value| {
            row.get("id")?
                .as_u64()
                .filter(|id| (1..=MAX_SAFE).contains(id))
        };
        let mut seen = HashSet::new();
        let mut ambiguous = HashSet::new();
        for row in rows.iter() {
            // Reserve even a numerically identifiable but out-of-range ID.
            // It is not a valid row, and cannot justify reissuing a lower ID.
            if let Some(id) = row.get("id").and_then(|v| v.as_u64()) {
                s.high_water = s.high_water.max(id.min(MAX_SAFE));
            }
            let Some(id) = id_of(row) else { continue };
            if !seen.insert(id) {
                ambiguous.insert(id);
            }
        }
        let mut size = encoded_len(&s);
        for mut row in rows.drain(..) {
            if s.entries.len() == MAX_ITEMS {
                break;
            }
            let Some(id) = id_of(&row) else { continue };
            if ambiguous.contains(&id) {
                continue;
            }
            if let Some(data) = row.get_mut("data").and_then(|d| d.as_object_mut()) {
                // Damaged optional evidence does not turn into a known estimate, due date or URL.
                match data.get("kind").and_then(|k| k.as_str()) {
                    Some("deferred") => {
                        if data
                            .get("due_at")
                            .is_some_and(|t| t.as_u64().is_none_or(|n| n > MAX_TIME))
                        {
                            data.remove("due_at");
                        }
                    }
                    Some("reading") => {
                        if data.get("minutes").is_some_and(|t| {
                            t.as_u64()
                                .is_none_or(|n| !(1..=u16::MAX as u64).contains(&n))
                        }) {
                            data.remove("minutes");
                        }
                    }
                    Some("decision") => {
                        if let Some(cells) = data.get_mut("rows").and_then(|r| r.as_array_mut()) {
                            if cells.len() > 64 {
                                continue;
                            }
                            for fields in cells.iter_mut().filter_map(|r| r.as_object_mut()) {
                                if fields
                                    .get("source_url")
                                    .is_some_and(|t| t.as_str().is_none_or(|u| !web_url(u)))
                                {
                                    fields.remove("source_url");
                                }
                            }
                        }
                    }
                    _ => (),
                }
            }
            let Ok(item) = serde_json::from_value::<WorkItem>(row) else {
                continue;
            };
            if !(1..=MAX_SAFE).contains(&item.revision) || !item.data.valid() {
                continue;
            }
            let used = encoded_len(&item).saturating_add(usize::from(!s.entries.is_empty()));
            if used <= MAX_BYTES - size {
                size += used;
                s.entries.push(item);
            }
        }
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn task(title: &str) -> WorkData {
        WorkData::Task {
            title: title.into(),
            checklist: vec![CheckStep {
                text: "Карта [цены]".into(),
                checked: false,
            }],
        }
    }
    fn defer(title: &str, context: &str, due_at: Option<u64>) -> WorkData {
        WorkData::Deferred {
            title: title.into(),
            url: "https://example.org/d".into(),
            context: context.into(),
            due_at,
        }
    }
    fn reading(title: &str, url: &str, minutes: Option<u16>) -> WorkData {
        WorkData::Reading {
            title: title.into(),
            url: url.into(),
            minutes,
        }
    }
    fn row(option: &str, criterion: &str, value: &str, url: Option<&str>) -> DecisionRow {
        DecisionRow {
            option: option.into(),
            criterion: criterion.into(),
            value: value.into(),
            source_url: url.map(str::to_owned),
        }
    }
    fn ids(rows: &[&WorkItem]) -> Vec<u64> {
        rows.iter().map(|r| r.id).collect()
    }
    fn encoded(s: &WorkItems) -> Vec<u8> {
        serde_json::to_vec(s).unwrap()
    }
    #[test]
    fn goal_checklist_is_literal_and_explicitly_completed() {
        let mut s = WorkItems::default();
        let id = s.create(task("<b>Цель</b>")).unwrap();
        let mut changed = task("<b>Цель</b>");
        if let WorkData::Task { checklist, .. } = &mut changed {
            checklist[0].checked = true
        }
        s.replace(id, 1, changed).unwrap();
        assert_eq!(ids(&s.unfinished("КАРТА [ЦЕНЫ]")), vec![id]);
        assert_eq!(ids(&s.unfinished("<b>")), vec![id]);
        assert!(s.unfinished(".*").is_empty());
        assert!(s.unfinished(&"x".repeat(513)).is_empty());
        assert!(!s.get(id).unwrap().done);
        s.set_done(id, 2, true).unwrap();
        assert!(s.unfinished("").is_empty());
        assert_eq!(s.entries()[0].revision, 3);
        s.set_done(id, 3, false).unwrap();
        assert_eq!(ids(&s.unfinished("")), vec![id]);
    }
    #[test]
    fn stale_edit_cannot_retarget_another_revision_or_deleted_item() {
        let mut s = WorkItems::default();
        let id = s.create(task("first")).unwrap();
        s.replace(id, 1, task("second")).unwrap();
        let before = encoded(&s);
        assert_eq!(s.replace(id, 1, task("stale")), Err(WorkError::Stale));
        assert_eq!(s.set_done(id, 1, true), Err(WorkError::Stale));
        assert_eq!(s.remove(id, 1), Err(WorkError::Stale));
        assert_eq!(before, encoded(&s));
        s.remove(id, 2).unwrap();
        assert!(!s.is_pristine());
        let mut s: WorkItems = serde_json::from_slice(&encoded(&s)).unwrap();
        let next = s.create(task("third")).unwrap();
        assert!(next > id);
        assert_eq!(s.remove(id, 2), Err(WorkError::Missing));
        assert_eq!(s.get(next).unwrap().data, task("third"));
    }
    #[test]
    fn due_context_and_time_are_display_only_and_do_not_mutate_items() {
        let mut s = WorkItems::default();
        let a = s.create(defer("Later today", "", Some(100))).unwrap();
        let b = s.create(defer("Soon", "Review notes", Some(150))).unwrap();
        let c = s.create(defer("When at work", "Office", None)).unwrap();
        assert!(s.create(defer("No condition", "  ", None)).is_err());
        let before = encoded(&s);
        assert!(s.due(99).is_empty());
        assert_eq!(ids(&s.due(100)), vec![a]);
        assert_eq!(ids(&s.due(151)), vec![a, b]);
        assert_eq!(ids(&s.unfinished("office")), vec![c]);
        assert_eq!(before, encoded(&s));
        s.set_done(a, 1, true).unwrap();
        assert_eq!(ids(&s.due(151)), vec![b]);
    }
    #[test]
    fn reading_budget_uses_explicit_estimates_and_separate_unknown_bucket() {
        let mut s = WorkItems::default();
        let url = "https://example.org";
        let normal = s.create(reading("One", url, Some(15))).unwrap();
        let long = s.create(reading("Two", url, Some(16))).unwrap();
        let unknown = s.create(reading("Three", url, None)).unwrap();
        assert_eq!(
            s.create(reading("Zero", url, Some(0))),
            Err(WorkError::Invalid)
        );
        s.create(task("Not a page")).unwrap();
        let m = s.reading_for(15);
        assert_eq!(ids(&m.fits), vec![normal]);
        assert_eq!(ids(&m.unknown), vec![unknown]);
        assert!(s.reading_for(0).fits.is_empty());
        s.set_done(normal, 1, true).unwrap();
        assert_eq!(ids(&s.reading_for(60).fits), vec![long]);
    }
    #[test]
    fn reading_plan_uses_remaining_total_in_saved_order() {
        let mut s = WorkItems::default();
        let ids: Vec<_> = [Some(8), Some(6), None, Some(2), Some(10), Some(1)]
            .into_iter()
            .map(|m| s.create(reading("Page", "https://read.test", m)).unwrap())
            .collect();
        s.set_done(ids[5], 1, true).unwrap();
        let plan = s.reading_for(10);
        assert_eq!(
            plan.fits.iter().map(|e| e.id).collect::<Vec<_>>(),
            [ids[0], ids[3]]
        );
        assert_eq!(plan.total_minutes, 10);
        assert_eq!(
            plan.unknown.iter().map(|e| e.id).collect::<Vec<_>>(),
            [ids[2]]
        );
        assert_eq!(s.reading_for(0).fits.len(), 0);
    }
    #[test]
    fn decision_rows_keep_comparison_values_and_source_links_distinct() {
        let mut s = WorkItems::default();
        let d = WorkData::Decision {
            title: "Bike".into(),
            rows: vec![
                row(
                    "City",
                    "Weight",
                    "12 kg",
                    Some("https://example.org/details#spec"),
                ),
                row("Tour", "Weight", "18 kg", None),
            ],
        };
        let id = s.create(d.clone()).unwrap();
        let loaded: WorkItems = serde_json::from_slice(&encoded(&s)).unwrap();
        assert_eq!(loaded.get(id).unwrap().data, d);
        for q in ["Weight", "Tour", "12 KG", "details#spec"] {
            assert_eq!(ids(&loaded.unfinished(q)), vec![id]);
        }
        let bad = WorkData::Decision {
            title: "Bike".into(),
            rows: vec![row("City", "Weight", "12 kg", Some("file:///c:/temp"))],
        };
        assert_eq!(s.replace(id, 1, bad), Err(WorkError::Invalid));
        assert_eq!(s.get(id).unwrap().data, d);
    }
    #[test]
    fn invalid_links_labels_counts_and_times_leave_state_unchanged() {
        let mut s = WorkItems::default();
        let id = s.create(task("kept")).unwrap();
        let before = encoded(&s);
        for url in [
            "file:///D:/p",
            "about:blank",
            "javascript:1",
            "https://name:pass@example.org",
            "https://@example.org",
            "https:example.org",
            " https://example.org",
            "https://example.org/\n",
            "https://example.org\\@host",
        ] {
            assert_eq!(
                s.create(reading("page", url, Some(1))),
                Err(WorkError::Invalid),
                "{url}"
            );
        }
        for title in ["  ", "a\u{202e}b", "a\u{0000}b", &"я".repeat(257)] {
            assert_eq!(s.create(task(title)), Err(WorkError::Invalid));
        }
        assert!(s.create(defer("Later", "x", Some(1 << 53))).is_err());
        let oversteps = WorkData::Task {
            title: "Count".into(),
            checklist: vec![
                CheckStep {
                    text: "text".into(),
                    checked: true
                };
                33
            ],
        };
        assert!(s.create(oversteps).is_err());
        let overrows = WorkData::Decision {
            title: "Rows".into(),
            rows: vec![row("o", "c", "v", None); 65],
        };
        assert!(s.create(overrows).is_err());
        assert_eq!(s.entries()[0].id, id);
        assert_eq!(before, encoded(&s));
    }
    #[test]
    fn full_count_and_exact_escaped_utf8_budget_reject_without_evicting_prior_work() {
        let mut count = WorkItems::default();
        for i in 0..128 {
            count.create(task(&format!("t{i}"))).unwrap();
        }
        let old = encoded(&count);
        assert_eq!(count.create(task("overflow")), Err(WorkError::Limit));
        assert_eq!(encoded(&count), old);
        let data = WorkData::Decision {
            title: "Bound".into(),
            rows: vec![row("Choice", "criterion", &"\\".repeat(512), None); 64],
        };
        let mut s = WorkItems::default();
        let small_data = WorkData::Decision {
            title: "small".into(),
            rows: vec![row("a", "b", "c", None)],
        };
        let small = s.create(small_data.clone()).unwrap();
        let mut n = 0;
        loop {
            let old = encoded(&s);
            match s.create(data.clone()) {
                Ok(_) => {
                    n += 1;
                    assert!(encoded(&s).len() <= 262144);
                    assert!(n < 128);
                }
                Err(WorkError::Limit) => {
                    assert!(n > 0);
                    assert_eq!(encoded(&s), old);
                    break;
                }
                r => panic!("unexpected {r:?}"),
            }
        }
        assert_eq!(s.replace(small, 1, data), Err(WorkError::Limit));
        assert_eq!(s.get(small).unwrap().data, small_data);
    }
    #[test]
    fn old_malformed_and_partially_damaged_profile_extensions_are_isolated() {
        #[derive(Deserialize, Serialize)]
        struct Profile {
            bookmarks: Value,
            #[serde(default, skip_serializing_if = "WorkItems::is_pristine")]
            work: WorkItems,
        }
        let old = json!({"bookmarks":["untouched"]});
        let p: Profile = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(p).unwrap(), old);
        for damaged in [json!(false), json!(["not state"]), Value::Null] {
            let p: Profile =
                serde_json::from_value(json!({"bookmarks":[1,2],"work":damaged})).unwrap();
            assert_eq!(p.bookmarks, json!([1, 2]));
            assert!(p.work.entries().is_empty());
        }
        let mut s = WorkItems::default();
        s.create(task("intact")).unwrap();
        s.create(reading("length", "https://example.org", Some(4)))
            .unwrap();
        s.create(defer("future", "at home", Some(200))).unwrap();
        s.create(WorkData::Decision {
            title: "Table".into(),
            rows: vec![row("one", "mass", "few", Some("https://example.org"))],
        })
        .unwrap();
        let mut v = serde_json::to_value(&s).unwrap();
        let rows = v["entries"].as_array_mut().unwrap();
        rows[1]["data"]["minutes"] = json!("unreadable");
        rows[2]["data"]["due_at"] = json!(-2);
        rows[3]["data"]["rows"][0]["source_url"] = json!("javascript:1");
        rows.push(json!({"id":30,"revision":1,"done":false,"data":{"kind":"reading","title":"bad","url":"file:///tmp"}}));
        let mut p: Profile =
            serde_json::from_value(json!({"bookmarks":["still here"],"work":v})).unwrap();
        assert_eq!(p.bookmarks, json!(["still here"]));
        assert_eq!(p.work.entries().len(), 4);
        assert_eq!(ids(&p.work.reading_for(5).unknown), vec![2]);
        assert!(p.work.due(500).is_empty());
        assert_eq!(
            p.work.get(3).unwrap().data,
            defer("future", "at home", None)
        );
        assert_eq!(
            p.work.get(4).unwrap().data,
            WorkData::Decision {
                title: "Table".into(),
                rows: vec![row("one", "mass", "few", None)]
            }
        );
        assert_eq!(p.work.create(task("new")).unwrap(), 31);
    }
    #[test]
    fn duplicate_ids_and_broken_allocators_never_allow_an_old_handle_to_alias() {
        let mut s = WorkItems::default();
        s.create(task("a")).unwrap();
        s.create(task("b")).unwrap();
        let mut v = serde_json::to_value(s).unwrap();
        let a = v["entries"][0].clone();
        v["entries"].as_array_mut().unwrap().push(a);
        let mut restored: WorkItems = serde_json::from_value(v.clone()).unwrap();
        assert!(restored.get(1).is_none());
        assert_eq!(restored.entries().len(), 1);
        assert!(restored.create(task("c")).unwrap() > 2);
        for broken in [Value::Null, json!("bad"), json!(1u64 << 53)] {
            v["high_water"] = broken;
            let mut restored: WorkItems = serde_json::from_value(v.clone()).unwrap();
            assert!(restored.get(2).is_some());
            assert_eq!(
                restored.create(task("cannot alias")),
                Err(WorkError::Exhausted)
            );
        }
    }

    #[test]
    fn oversized_identity_preserves_valid_siblings_but_exhausts_allocator() {
        let mut s = WorkItems::default();
        let id = s.create(task("still readable")).unwrap();
        let mut wire = serde_json::to_value(&s).unwrap();
        wire["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":u64::MAX}));
        let mut restored: WorkItems = serde_json::from_value(wire).unwrap();
        assert_eq!(restored.entries(), s.entries());
        assert_eq!(
            restored.create(task("no reused ID")),
            Err(WorkError::Exhausted)
        );
        restored.set_done(id, 1, true).unwrap();
        assert!(restored.get(id).unwrap().done);
    }

    #[test]
    fn replacing_different_kind_fails_and_exhausted_revision_will_not_wrap() {
        let mut s = WorkItems::default();
        let id = s.create(task("title")).unwrap();
        assert_eq!(
            s.replace(id, 1, defer("different", "here", None)),
            Err(WorkError::Invalid)
        );
        let mut v = serde_json::to_value(&s).unwrap();
        v["entries"][0]["revision"] = json!((1u64 << 53) - 1);
        let mut s: WorkItems = serde_json::from_value(v).unwrap();
        let before = encoded(&s);
        assert_eq!(
            s.set_done(id, (1u64 << 53) - 1, true),
            Err(WorkError::Exhausted)
        );
        assert_eq!(before, encoded(&s));
        s.remove(id, (1u64 << 53) - 1).unwrap();
        assert!(s.entries().is_empty());
    }
    #[test]
    fn restored_over_budget_items_do_not_evict_small_entries_and_reserved_ids_are_kept() {
        let data = WorkData::Decision {
            title: "Bound".into(),
            rows: vec![row("Choice", "criterion", &"\\".repeat(512), None); 64],
        };
        let mut entries: Vec<_> = (1..=8)
            .map(|id| json!({"id":id,"revision":1,"done":false,"data":data}))
            .collect();
        entries.push(json!({"id":9,"revision":1,"done":false,"data":task("still fits")}));
        let mut s: WorkItems =
            serde_json::from_value(json!({"entries":entries,"high_water":8})).unwrap();
        assert!(encoded(&s).len() <= 262144);
        assert!(s.get(1).is_some());
        assert!(s.get(8).is_none());
        assert!(s.get(9).is_some());
        assert_eq!(s.create(task("id reserved outside budget")).unwrap(), 10);
    }
}
