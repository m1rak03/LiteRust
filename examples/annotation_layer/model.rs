//! Non-shipping #27 ownership contract. Only application-issued identity and bounded
//! pre-existing local evidence are accepted. No networking, DOM, clock or persistence.
use literust_browser::page_evidence::{Comparison, EvidenceStore, Kind, Page, Read, Selection};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner<'a> {
    pub page: Page<'a>,
    pub frame: &'a str,
    pub loader: &'a str,
    /// Increment on focus loss, hibernation, pane hiding, modal entry, or explicit dismiss,
    /// even if the same page comes back before a callback arrives.
    pub epoch: u64,
    /// Monotonic host-owned entry revision, including write-then-revert (ABA).
    /// Never derived from the text/hash, and never supplied by the page.
    pub evidence_revision: u64,
}

/// A one-shot action. A fresh ticket is a new explicit user choice, not a retry.
pub struct Ticket<'a> {
    owner: Owner<'a>,
    id: u64,
    quote: String,
    note: String,
}

impl<'a> Ticket<'a> {
    pub fn begin(store: &EvidenceStore, id: u64, owner: Owner<'a>) -> Option<Self> {
        let page = owner.page;
        if !page.eligible
            || page.request == 0
            || page.window == 0
            || page.view == 0
            || owner.epoch == 0
            || owner.evidence_revision == 0
            || owner.frame.is_empty()
            || owner.loader.is_empty()
            || owner.frame.len() > 1024
            || owner.loader.len() > 1024
            || owner
                .frame
                .chars()
                .chain(owner.loader.chars())
                .any(char::is_control)
        {
            return None;
        }
        let row = store
            .entries(page.workspace)
            .find(|e| e.id() == id && e.kind() == Kind::Quote && e.source() == page.url)?;
        Some(Self {
            owner,
            id,
            quote: row.literal().to_owned(),
            note: store.annotation(page.workspace, id)?.to_owned(),
        })
    }

    fn current(&self, store: &EvidenceStore, observed: Option<Owner<'_>>) -> bool {
        observed == Some(self.owner)
            && store.annotation(self.owner.page.workspace, self.id) == Some(self.note.as_str())
            && store.entries(self.owner.page.workspace).any(|e| {
                e.id() == self.id
                    && e.kind() == Kind::Quote
                    && e.source() == self.owner.page.url
                    && e.literal() == self.quote
            })
    }

    /// Only a fresh verified visible selection from the isolated top frame; never a
    /// whole-page search or a fallback to main-world JS. Consume even on rejection.
    pub fn verify(
        self,
        store: &EvidenceStore,
        current: Option<Owner<'_>>,
        selected: Selection<'_>,
    ) -> Option<Card<'a>> {
        if !self.current(store, current)
            || !matches!(
                store.compare_selection(
                    Read {
                        requested: self.owner.page,
                        current: current.map(|o| o.page)
                    },
                    self.id,
                    selected
                ),
                Ok(Comparison::Same)
            )
        {
            return None;
        }
        Some(Card(Some(self)))
    }
}

pub struct Card<'a>(Option<Ticket<'a>>);
impl Card<'_> {
    pub fn text<'a>(
        &'a mut self,
        store: &EvidenceStore,
        owner: Option<Owner<'_>>,
    ) -> Option<(&'a str, &'a str)> {
        if !self.0.as_ref()?.current(store, owner) {
            self.0 = None;
            return None;
        }
        let data = self.0.as_ref()?;
        Some((&data.quote, &data.note))
    }
}
