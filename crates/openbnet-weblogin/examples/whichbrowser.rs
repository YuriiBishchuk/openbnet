// Prints the browser openbnet would use for signing in, and why it has none
// when it does. A probe for a machine where sign-in opens no window: run it in
// the session the launcher runs in, because browsers are found through the
// desktop's own settings.
use openbnet_weblogin::Browser;

fn main() {
    match Browser::detect() {
        Ok(browser) => println!(
            "{} ({:?}) at {}",
            browser.name,
            browser.family,
            browser.program.display()
        ),
        Err(error) => println!("none: {error}"),
    }
}
