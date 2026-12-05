use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use percent_encoding::percent_decode_str;
use std::{
    borrow::Cow,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};
use url::Url;
use wry::http::{Method, Request, Response, StatusCode, header};

pub(crate) const SCHEME: &str = "falcon-plugin";
const HOST: &str = "content.invalid";
const NATIVE_ORIGIN: &str = "falcon-plugin://content.invalid";
const WINDOWS_ORIGIN: &str = "https://falcon-plugin.content.invalid";
const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) const ORIGIN: &str = if cfg!(windows) {
    WINDOWS_ORIGIN
} else {
    NATIVE_ORIGIN
};

pub(crate) struct Assets(Dir);

impl Assets {
    pub(crate) fn open(root: &Path, entry: &Path) -> io::Result<(Self, Url)> {
        let assets = Self(Dir::open_ambient_dir(root, ambient_authority())?);
        let mut url = Url::parse(ORIGIN).expect("valid plugin origin");
        {
            let mut segments = url.path_segments_mut().expect("hierarchical origin");
            segments.clear();
            for component in entry.components() {
                let Component::Normal(name) = component else {
                    return Err(invalid_path());
                };
                segments.push(
                    name.to_str()
                        .filter(|name| valid_name(name))
                        .ok_or_else(invalid_path)?,
                );
            }
        }
        if path_from_url(&url).as_deref() != Some(entry) {
            return Err(invalid_path());
        }
        assets.open_file(entry)?;
        Ok((assets, url))
    }

    fn open_file(&self, path: &Path) -> io::Result<cap_std::fs::File> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            // Do not block if a plugin directory contains a named pipe.
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = self.0.open_with(path, &options)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_ASSET_BYTES {
            return Err(invalid_path());
        }
        Ok(file)
    }

    pub(crate) fn respond(&self, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
        let path = Url::parse(&request.uri().to_string())
            .ok()
            .and_then(|url| path_from_url(&url));
        let (status, content_type, bytes) = match (request.method(), path) {
            (&Method::GET | &Method::HEAD, Some(path)) => match self.open_file(&path) {
                Ok(file) => {
                    let mut bytes = Vec::new();
                    let mime = mime_guess::from_path(path).first_or_octet_stream();
                    if request.method() == Method::HEAD
                        || file
                            .take(MAX_ASSET_BYTES + 1)
                            .read_to_end(&mut bytes)
                            .is_ok()
                            && bytes.len() as u64 <= MAX_ASSET_BYTES
                    {
                        (StatusCode::OK, mime.essence_str().to_owned(), bytes)
                    } else {
                        (StatusCode::NOT_FOUND, "text/plain".into(), Vec::new())
                    }
                }
                Err(_) => (StatusCode::NOT_FOUND, "text/plain".into(), Vec::new()),
            },
            _ => (StatusCode::FORBIDDEN, "text/plain".into(), Vec::new()),
        };
        // Explicitly allow the custom scheme as engines differ in whether a
        // custom scheme can provide a stable origin for 'self'.
        let local = "'self' falcon-plugin://content.invalid https://falcon-plugin.content.invalid";
        let policy = format!(
            "default-src 'none'; script-src {local} 'unsafe-inline'; style-src {local} 'unsafe-inline'; \
             img-src {local} data: blob:; font-src {local} data:; media-src {local} data: blob:; \
             connect-src {local}; form-action 'none'; base-uri 'none'; frame-ancestors 'none'; \
             sandbox allow-scripts allow-same-origin"
        );
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::CONTENT_SECURITY_POLICY, policy)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "no-store")
            .header("Referrer-Policy", "no-referrer")
            .header("X-DNS-Prefetch-Control", "off")
            .body(Cow::Owned(bytes))
            .expect("valid plugin response")
    }
}

fn path_from_url(url: &Url) -> Option<PathBuf> {
    let expected_host = if url.scheme() == SCHEME {
        HOST
    } else if cfg!(windows) && url.scheme() == "https" {
        "falcon-plugin.content.invalid"
    } else {
        return None;
    };
    if url.host_str() != Some(expected_host)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut path = PathBuf::new();
    for segment in url.path_segments()? {
        let name = percent_decode_str(segment).decode_utf8().ok()?;
        if !valid_name(&name) {
            return None;
        }
        path.push(name.as_ref());
    }
    Some(path)
}

fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', ':', '\0'])
}

fn invalid_path() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid plugin resource path")
}

pub(crate) fn is_entry(candidate: &str, entry: &Url) -> bool {
    Url::parse(candidate).is_ok_and(|mut candidate| {
        candidate.set_fragment(None);
        if cfg!(windows) && candidate.scheme() == SCHEME {
            // WebView2 reports the original scheme to the navigation handler.
            return path_from_url(&candidate).is_some()
                && candidate.path() == entry.path()
                && candidate.query() == entry.query();
        }
        candidate == *entry
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn serves_only_resources_from_the_plugin_origin() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::write(root.join("index #1.html"), "<p>Plugin</p>").unwrap();
        fs::write(root.join("style.css"), "p { color: black; }").unwrap();
        let (assets, entry) = Assets::open(root, Path::new("index #1.html")).unwrap();
        assert!(is_entry(&format!("{entry}#section"), &entry));
        assert!(!is_entry(&format!("{entry}?mode=other"), &entry));
        let response = assets.respond(Request::get(entry.as_str()).body(Vec::new()).unwrap());
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body().as_ref(), b"<p>Plugin</p>");
        assert!(
            response.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("default-src 'none'")
        );

        let request = Request::get(format!("{ORIGIN}/style.css"))
            .body(Vec::new())
            .unwrap();
        let response = assets.respond(request);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "text/css");
        for uri in [
            format!("{ORIGIN}/%2Fetc%2Fpasswd"),
            format!("{ORIGIN}/%5C..%5Coutside.html"),
            format!("{ORIGIN}/C%3A/outside.html"),
            String::from("falcon-plugin://other.invalid/style.css"),
        ] {
            let response = assets.respond(Request::get(uri).body(Vec::new()).unwrap());
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }

    #[cfg(unix)]
    #[test]
    fn denies_a_symlink_to_a_file_outside_the_project() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("project");
        let secret = directory.path().join("secret");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("index.html"), "").unwrap();
        fs::write(&secret, "private").unwrap();
        std::os::unix::fs::symlink(&secret, root.join("alias")).unwrap();
        assert!(Assets::open(&root, Path::new("../secret")).is_err());
        assert!(Assets::open(&root, Path::new("alias")).is_err());
        let (assets, _) = Assets::open(&root, Path::new("index.html")).unwrap();
        let request = Request::get(format!("{ORIGIN}/alias"))
            .body(Vec::new())
            .unwrap();
        assert_eq!(assets.respond(request).status(), StatusCode::NOT_FOUND);
    }
}
