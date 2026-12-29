/// The Windows Browser owner supplies the invariant, not the sampler:
/// both actual UI views always remain candidates (even if their environments
/// differ); every live page created with the stored page environment shares
/// that pointer. An unknown common environment falls back to the full walk.
/// No retained environment is used when the set of live pages is empty.
pub fn lab_representatives<'a, T: 'a>(
    toolbar: &'a T,
    dock: &'a T,
    pages: impl Iterator<Item = &'a T>,
    shared_page_environment: bool,
) -> impl Iterator<Item = &'a T> {
    [toolbar, dock]
        .into_iter()
        .chain(pages.take(if shared_page_environment {
            1
        } else {
            usize::MAX
        }))
}
