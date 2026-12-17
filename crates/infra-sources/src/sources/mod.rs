pub mod demonic;
pub mod rolia;
pub mod vortex;
pub mod webtoons;

use url::Url;

/// O host da URL é `domain` ou um subdomínio dele?
pub(crate) fn host_is(url: &Url, domain: &str) -> bool {
    url.host_str()
        .is_some_and(|h| h == domain || h.ends_with(&format!(".{domain}")))
}
