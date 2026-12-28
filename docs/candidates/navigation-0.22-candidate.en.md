# LiteRust 0.22.0: navigation and picking up where you left off

**Tester draft, not a release announcement.** These tools are not included in 0.21.0. This guide describes the local combined tree `0b9af9d`; neither an installer nor Windows acceptance of all its features has been verified. Three of the 71 roadmap ideas have shipped in a stable release. Two of the 16 items below are partial.

In a regular window, open **Tools → Work center**. Switch between **Tasks and reading** and **Task checkpoints**. To keep text from a page, use **Tools → Quotes and snapshots**. Regular work records are unavailable in private windows.

### Returning to a page

- **#1 · History tree.** Open History and switch from List to Tree. Try visiting A → B, returning to A, then opening C: B and C can appear on separate branches. Use the arrows to expand a branch, Enter to open a page or search by title or address. The view choice is remembered. Old linear history is not retroactively turned into a tree; private browsing and history-off browsing do not add normal visits.
- **#2 · Task checkpoint.** In Task checkpoints, expand the list of tabs, enter a reason, optionally add notes and save. The checkpoint keeps the available layout, groups, selected tab and known scroll positions, not form contents. Choose **Restore separately**, then confirm to open a separate window without replacing this one. Sites may load. A shortened address cannot restore omitted parameters or fragments.
- **#5 · Why I returned.** In checkpoint Details, choose **Open this page with task context** on an eligible entry. The **Why I returned** chip shows the reason and notes you wrote, not a browser-generated explanation.
- **#32 · Last observed.** In Details, record a current observation on an eligible open page. Its age tells you when you observed the page, not whether the site has changed since. You may explicitly reload only the returned page from its card. No background check runs.
- **#22 · Group tabs from a source.** On two links on the same top-level page, use the special context-menu command to open each link with a connection to that page. In either child tab’s menu choose **Group tabs from the same page…**, review the list, name it and save. Matching URLs, ordinary popups and links in frames do not establish this link. The source relationship is temporary; a group you save is an ordinary tab group.
- **#24 · Align sections (partial).** In Split View, turn on **Link headings in Split View**, move to the section you want in the active pane and choose **Align panes to the current heading**. A match must be unique; ambiguous or missing headings stop alignment. Ordinary mouse-wheel scrolling is not continuously mirrored.

### Text worth keeping

In Quotes and snapshots, choose an operation, return to the source, select text if needed and press the dedicated toolbar button. Review the **exact text and address** before saving. These tools work on eligible text in the main page, not form values, embedded frames or screenshots.

- **#3 · Live bookmark.** Save a selection, for example a price with its currency. Later, prepare a comparison on the same source and select the current text. The bookmark reports a literal difference; it neither monitors prices nor interprets them automatically.
- **#4 · Compare a snapshot.** Choose **Visible text snapshot**, review the text and confirm. Reopen the source and prepare a comparison. The saved and current text are shown as two labelled versions with changed passages marked. For a complex change the tool marks one larger block. This is not an offline copy of the page. A snapshot is limited to 32 KiB of eligible text; an incomplete capture is not presented as complete.
- **#26 · Return to a quote.** On the saved record choose **Open in new tab and locate quote** when available. Only a unique exact match counts. If text has changed, appears more than once or the address was shortened, use Ctrl+F and search for part of it yourself. A hint about the first words is not a confirmed match. This is a local record, not a shareable link that works in every browser.
- **#27 · Annotate a passage (partial).** Type into **Separate local annotation** on the saved record and choose **Save annotation**. The note is stored separately and does not edit the website. This tree does not have a drawing layer over the page.

### Work center

- **#21 · Active goal near the address bar.** Create a task, add checklist steps, save it and choose **Make active goal**. Explicitly link the current tab if it belongs to the goal. The toolbar chip takes you back; visiting a site does not mark it automatically.
- **#23 · Review before closing.** Closing a live website tab shows whether edits were observed or its state is unknown. **Keep** leaves the tab open. Closing a window also checks its tabs and pending operations. Unknown does not mean saved. The review does not copy field values or back up your form.
- **#25 · Defer a page.** Choose **New deferred item**, enter the URL and a local date/time or some context, then save. While the browser is open a toolbar count can mark due items; the page never opens by itself. You can quiet reminders until restart.
- **#28 · Compare options.** In Decisions, create a card and enter a row for each option, criterion, value and optional source. Save it and use each row’s own source button. You supply the judgments; the site is not independently verified.
- **#29 · Fit reading into the time you have.** Give each reading item an estimated duration and set a total budget. With 5-, 12- and 9-minute items and 15 minutes available, the queue picks 5 and 9 in saved order, skipping items that do not fit. Remaining articles stay available in Outside available time: open, edit or complete them there. Unknown estimates and completed articles stay separate. With an invalid budget, articles with known durations stay under Not planned. Nothing opens automatically.
- **#30 · Unfinished work.** Open Unfinished to search work items, mark one complete or follow a local record link to a saved annotation without loading the website. This is a list of recorded work, not a scan of every open form.

When a work item offers the current page, review the suggested address: removing its query or fragment can change the destination. Explicitly accept the shortened address or review a full address yourself. [Checking the candidate and the 0.21.0 upgrade](navigation-0.22-acceptance.md).
