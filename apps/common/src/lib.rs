//! Pieces shared by the XeeonOS apps (apps/assistant, apps/update-notifier).

/// The message of an xctl error, without its name in front: the last line
/// xctl wrote on its error output ("xctl: <message>"). None when it wrote
/// nothing (each app then shows its own words).
pub fn xctl_message(errors: &str) -> Option<String> {
    let msg = errors
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())?
        .trim()
        .trim_start_matches("xctl: ")
        .to_string();
    (!msg.is_empty()).then_some(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_line_without_name() {
        assert_eq!(
            xctl_message("Checking...\nxctl: no network\n\n").as_deref(),
            Some("no network")
        );
        assert_eq!(xctl_message("  \n"), None);
        assert_eq!(xctl_message(""), None);
    }
}
