use literust_browser::checkpoint_scroll::{Target, Ticket};
fn main() {
    println!(
        "{}",
        Target::new(
            Ticket {
                capture: 1,
                window: 2,
                workspace: 0,
                tab: 3,
                generation: 4,
                navigation: 5
            },
            "https://scroll.test/document"
        )
        .unwrap()
        .script()
    )
}
