use crate::{
    HttpClient, WebDavCredentials,
    process::{RunLimits, run_bounded, run_bounded_with_input, trusted_executable},
    public_http_url,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use url::Url;

#[derive(Clone)]
pub struct CurlClient {
    executable: PathBuf,
}
impl CurlClient {
    pub fn new(executable: &Path) -> Result<Self, String> {
        Ok(Self {
            executable: trusted_executable(executable)?,
        })
    }
    pub fn system() -> Result<Self, String> {
        #[cfg(windows)]
        let paths: Vec<PathBuf> = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| vec![p.join("System32/curl.exe")])
            .unwrap_or_default();
        #[cfg(unix)]
        let paths: Vec<PathBuf> = ["/usr/bin/curl", "/bin/curl"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        paths
            .into_iter()
            .find_map(|path| Self::new(&path).ok())
            .ok_or("System curl was not found; install curl to use online services".into())
    }

    /// Download one HTTPS resource to a private temporary path, enforcing a byte cap.
    pub fn download_file(
        &self,
        url: &Url,
        destination: &Path,
        max_bytes: u64,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let loopback = match url.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
            || !url.username().is_empty()
            || url.password().is_some()
            || max_bytes == 0
            || max_bytes > 512 * 1024 * 1024
        {
            return Err("Update downloads require HTTPS and a valid size limit".into());
        }
        let parent = destination
            .parent()
            .ok_or("Download destination has no parent")?;
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let mut temporary = destination.as_os_str().to_os_string();
        temporary.push(format!(".{}.part", std::process::id()));
        let temporary = PathBuf::from(temporary);
        let _ = std::fs::remove_file(&temporary);
        let mut args: Vec<std::ffi::OsString> = [
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--location",
            "--max-redirs",
            "3",
            "--proto",
            if loopback { "=http,https" } else { "=https" },
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "10",
            "--max-time",
            "900",
            "--max-filesize",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        args.push(max_bytes.to_string().into());
        if loopback {
            args.extend(["--noproxy".into(), "*".into()]);
        }
        args.extend([
            "--user-agent".into(),
            "Foxide/0.0.1".into(),
            "--output".into(),
            temporary.as_os_str().to_owned(),
            "--url".into(),
            url.as_str().into(),
        ]);
        let result = run_bounded(
            &self.executable,
            &args,
            RunLimits {
                timeout: std::time::Duration::from_secs(900),
                stdout: 1024,
                stderr: 8192,
            },
            cancel,
        );
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        let size = match std::fs::metadata(&temporary) {
            Ok(metadata) => metadata.len(),
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(error.to_string());
            }
        };
        if size == 0 || size > max_bytes {
            let _ = std::fs::remove_file(&temporary);
            return Err("Downloaded file size is invalid".into());
        }
        if destination.exists() {
            std::fs::remove_file(destination).map_err(|error| error.to_string())?;
        }
        std::fs::rename(&temporary, destination).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            error.to_string()
        })
    }
}
impl HttpClient for CurlClient {
    fn get_local(&self, url: &Url, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        if !crate::upnp::is_local_http(url) {
            return Err("UPnP devices must use a local HTTP address".into());
        }
        let args: Vec<std::ffi::OsString> = [
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--max-redirs",
            "0",
            "--proto",
            "=http",
            "--connect-timeout",
            "3",
            "--max-time",
            "8",
            "--max-filesize",
            "2097152",
            "--noproxy",
            "*",
            "--user-agent",
            "Foxide/0.0.1",
            "--output",
            "-",
            "--url",
            url.as_str(),
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        run_bounded(
            &self.executable,
            &args,
            RunLimits {
                timeout: std::time::Duration::from_secs(10),
                stdout: super::radio::RESPONSE_LIMIT,
                stderr: 8192,
            },
            cancel,
        )
        .map(|result| result.stdout)
    }

    fn get(&self, url: &Url, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        public_http_url(url.as_str())?;
        let mut args: Vec<std::ffi::OsString> = [
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--location",
            "--max-redirs",
            "3",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            "2097152",
            "--user-agent",
            "Foxide/0.0.1",
            "--output",
            "-",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        let loopback = match url.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if loopback {
            args.extend(["--noproxy".into(), "*".into()]);
        }
        args.extend(["--url".into(), url.as_str().into()]);
        run_bounded(&self.executable, &args, RunLimits::default(), cancel)
            .map(|result| result.stdout)
    }

    fn post(
        &self,
        url: &Url,
        content_type: &str,
        action: &str,
        body: &[u8],
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        let local = match url.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
            Some(url::Host::Ipv6(ip)) => {
                ip.is_loopback()
                    || (ip.segments()[0] & 0xfe00) == 0xfc00
                    || ip.is_unicast_link_local()
            }
            Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
            None => false,
        };
        if !local
            || url.scheme() != "http"
            || !url.username().is_empty()
            || url.password().is_some()
            // Keep the complete command line well below Windows' process limit.
            || body.len() > 8 * 1024
            || !matches!(content_type, "text/xml; charset=utf-8")
            || action.len() > 160
            || !action
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.:#".contains(&b))
        {
            return Err("UPnP requests must use a local HTTP device and a bounded XML body".into());
        }
        let mut args: Vec<std::ffi::OsString> = [
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--max-redirs",
            "0",
            "--proto",
            "=http",
            "--connect-timeout",
            "3",
            "--max-time",
            "8",
            "--max-filesize",
            "2097152",
            "--noproxy",
            "*",
            "--user-agent",
            "Foxide/0.0.1",
            "--header",
            "Content-Type: text/xml; charset=utf-8",
            "--header",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        args.push(format!("SOAPAction: \"{action}\"").into());
        args.push("--data-binary".into());
        args.push(String::from_utf8_lossy(body).into_owned().into());
        args.extend(["--url".into(), url.as_str().into()]);
        run_bounded(
            &self.executable,
            &args,
            RunLimits {
                timeout: std::time::Duration::from_secs(10),
                stdout: super::radio::RESPONSE_LIMIT,
                stderr: 8192,
            },
            cancel,
        )
        .map(|result| result.stdout)
    }

    fn propfind(&self, url: &Url, body: &[u8], cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        self.propfind_authenticated(url, body, None, cancel)
    }

    fn propfind_authenticated(
        &self,
        url: &Url,
        body: &[u8],
        credentials: Option<&WebDavCredentials>,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        public_http_url(url.as_str())?;
        if credentials.is_some() && url.scheme() != "https" && !is_loopback(url) {
            return Err("Use HTTPS before sending WebDAV credentials".into());
        }
        if body.len() > 4096 {
            return Err("WebDAV request is too large".into());
        }
        let body = std::str::from_utf8(body).map_err(|_| "WebDAV request must be UTF-8")?;
        let mut args: Vec<std::ffi::OsString> = [
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--location",
            "--max-redirs",
            "3",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            "2097152",
            "--user-agent",
            "Foxide/0.0.1",
            "--config",
            "-",
            "--request",
            "PROPFIND",
            "--header",
            "Depth: 1",
            "--header",
            "Content-Type: application/xml; charset=utf-8",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        args.extend([
            "--data-binary".into(),
            std::ffi::OsString::from(body),
            "--output".into(),
            "-".into(),
            "--url".into(),
            url.as_str().into(),
        ]);
        let config = credentials.map(curl_credentials_config).unwrap_or_default();
        let input = (!config.is_empty()).then_some(config.as_bytes());
        if is_loopback(url) {
            args.extend(["--noproxy".into(), "*".into()]);
        }
        run_bounded_with_input(&self.executable, &args, RunLimits::default(), cancel, input)
            .map(|result| result.stdout)
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain("localhost")) => true,
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

fn curl_credentials_config(credentials: &WebDavCredentials) -> String {
    fn quote(value: &str) -> String {
        value.replace('\\', "\\\\").replace('"', "\\\"")
    }
    format!(
        "user = \"{}:{}\"\n",
        quote(credentials.username()),
        quote(credentials.password())
    )
}

#[cfg(test)]
mod tests {
    use super::curl_credentials_config;
    use crate::WebDavCredentials;

    #[test]
    fn curl_auth_config_escapes_quotes_and_backslashes() {
        let credentials = WebDavCredentials::new("media\"user", "back\\slash\"pass").unwrap();
        assert_eq!(
            curl_credentials_config(&credentials),
            "user = \"media\\\"user:back\\\\slash\\\"pass\"\n"
        );
    }
}
