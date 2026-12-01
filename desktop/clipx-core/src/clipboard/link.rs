//! Link material: strict validation and opening in the system browser.
//!
//! A link travels as a plain string, but it is the one clipboard kind that a
//! receiving device can act on, so it is validated on both ends. The sender
//! checks what the user typed; the receiver never trusts the sender and checks
//! again before showing or opening anything.
//!
//! Only `http` and `https` are accepted. Hosts are ASCII only (an
//! internationalised name must be sent in its `xn--` form), which keeps look-alike
//! hosts out, and URLs with credentials (`user@host`) are refused because they are
//! a common way to disguise the real destination.

/// Longest link accepted, in bytes.
pub const MAX_LINK_BYTES: usize = 8 * 1024;

/// Trims and validates `input` and returns the link to send or open.
///
/// A missing scheme gets `https://`. On failure the error is a short sentence
/// meant for the user.
pub fn normalize_link(input: &str) -> Result<String, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("The link is empty.".into());
    }
    if s.len() > MAX_LINK_BYTES {
        return Err("The link is too long.".into());
    }
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("A link cannot contain spaces or line breaks.".into());
    }

    // Only a leading `letters://` counts as a scheme, so a bare address that
    // carries a URL in its query string (`example.com/?u=http://x`) still works.
    let (scheme, rest, explicit_scheme) = match s.split_once("://") {
        Some((scheme, rest))
            if !scheme.is_empty()
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) =>
        {
            (scheme.to_ascii_lowercase(), rest, true)
        }
        _ => ("https".to_string(), s, false),
    };
    if scheme != "http" && scheme != "https" {
        return Err("Only http and https links can be sent as links.".into());
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.contains('@') {
        return Err("Links with a username or password are not allowed.".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    validate_host(host)?;
    // Without a scheme, a single bare word ("hello") is far more likely to be
    // ordinary text than an address. Require a dot (example.com, 192.168.1.5) or
    // localhost; an explicit `http(s)://` still allows single-label hosts.
    if !explicit_scheme && !host.contains('.') && !host.eq_ignore_ascii_case("localhost") {
        return Err("That does not look like a web address.".into());
    }
    if let Some(port) = port {
        match port.parse::<u16>() {
            Ok(p) if p != 0 && port.bytes().all(|b| b.is_ascii_digit()) => {}
            _ => return Err("The link has an invalid port.".into()),
        }
    }
    Ok(format!("{scheme}://{rest}"))
}

fn validate_host(host: &str) -> Result<(), String> {
    let bad = || Err("The link does not have a valid address.".to_string());
    if host.is_empty() || host.len() > 253 {
        return bad();
    }
    for label in host.split('.') {
        let ok = !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !ok {
            return bad();
        }
    }
    Ok(())
}

/// The host part of a link that passed `normalize_link`, for showing next to it.
pub fn link_host(link: &str) -> Option<String> {
    let rest = link.split_once("://")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit_once(':').map_or(authority, |(h, _)| h);
    (!host.is_empty()).then(|| host.to_string())
}

/// Validates `url` again and opens it in the default browser.
///
/// No shell is involved, so the URL is never interpreted as a command. On
/// platforms where core is a library inside an app (Android, iOS) the app has to
/// open the link itself.
pub fn open_link(url: &str) -> Result<(), String> {
    let url = normalize_link(url)?;
    open_validated(&url)
}

#[cfg(target_os = "windows")]
fn open_validated(url: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the link: {e}"))
}

#[cfg(target_os = "linux")]
fn open_validated(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the link: {e}"))
}

#[cfg(target_os = "macos")]
fn open_validated(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the link: {e}"))
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn open_validated(_url: &str) -> Result<(), String> {
    Err("Links are opened by the app on this device.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_web_links_and_adds_https_when_the_scheme_is_missing() {
        assert_eq!(
            normalize_link(" https://example.com/a?b=1#c ").unwrap(),
            "https://example.com/a?b=1#c"
        );
        assert_eq!(
            normalize_link("HTTP://Example.com").unwrap(),
            "http://Example.com"
        );
        assert_eq!(
            normalize_link("example.com").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            normalize_link("localhost:3000/x").unwrap(),
            "https://localhost:3000/x"
        );
        assert_eq!(normalize_link("LOCALHOST").unwrap(), "https://LOCALHOST");
        assert_eq!(
            normalize_link("https://intranet/home").unwrap(),
            "https://intranet/home"
        );
        assert_eq!(
            normalize_link("http://192.168.1.5:8080").unwrap(),
            "http://192.168.1.5:8080"
        );
    }

    #[test]
    fn refuses_other_schemes_and_disguised_links() {
        for bad in [
            "javascript:alert(1)",
            "javascript://x",
            "file:///etc/passwd",
            "intent://scan/#Intent;end",
            "mailto:a@b.com",
            "https://google.com@evil.com",
            "https://user:pw@example.com",
            "",
            "   ",
            "https://exa mple.com",
            "https://example.com/a\nb",
            "https://",
            "https://.com",
            "https://-bad.com",
            "https://example.com:0",
            "https://example.com:99999",
            "https://example.com:80a",
            "https://bücher.de",
            "hello",
            "password123",
            "1234",
            "hello:3000",
            "hello/world",
        ] {
            assert!(normalize_link(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn host_is_extracted_for_display() {
        assert_eq!(
            link_host("https://example.com:8080/x").as_deref(),
            Some("example.com")
        );
        assert_eq!(link_host("http://a.b/c?d").as_deref(), Some("a.b"));
        assert_eq!(link_host("nonsense"), None);
    }
}
