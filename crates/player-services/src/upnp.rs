//! Read-only UPnP ContentDirectory support.

use crate::HttpClient;
use std::sync::atomic::AtomicBool;
use std::{
    net::{IpAddr, UdpSocket},
    time::{Duration, Instant},
};
use url::Url;

const XML_LIMIT: usize = 2 * 1024 * 1024;
const ITEM_LIMIT: usize = 500;

#[derive(Debug, Clone)]
pub struct ContentDirectory {
    description: Url,
    control: Url,
    service_type: String,
}

impl ContentDirectory {
    pub fn from_description(description_url: &str, xml: &str) -> Result<Self, String> {
        if xml.len() > XML_LIMIT {
            return Err("UPnP device description is too large".into());
        }
        let description = Url::parse(description_url).map_err(|_| "Invalid device URL")?;
        if !is_local_http(&description) {
            return Err("UPnP devices must use a local HTTP address".into());
        }
        let document = roxmltree::Document::parse(xml).map_err(|_| "Invalid device XML")?;
        for service in document
            .descendants()
            .filter(|node| node.is_element() && node.tag_name().name() == "service")
        {
            let service_type = service
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "serviceType")
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim();
            if !service_type.starts_with("urn:schemas-upnp-org:service:ContentDirectory:") {
                continue;
            }
            let path = service
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "controlURL")
                .and_then(|n| n.text())
                .ok_or("ContentDirectory has no control URL")?
                .trim();
            if path.is_empty() || path.len() > 2048 {
                return Err("ContentDirectory control URL is invalid".into());
            }
            let control = description
                .join(path)
                .map_err(|_| "Invalid ContentDirectory control URL")?;
            if !same_origin(&description, &control) || !is_local_http(&control) {
                return Err("ContentDirectory control URL must use the device origin".into());
            }
            return Ok(Self {
                description,
                control,
                service_type: service_type.to_owned(),
            });
        }
        Err("Device does not advertise ContentDirectory".into())
    }

    pub fn browse(
        &self,
        client: &impl HttpClient,
        object_id: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<MediaItem>, String> {
        if object_id.is_empty() || object_id.len() > 256 || object_id.chars().any(char::is_control)
        {
            return Err("Invalid UPnP object id".into());
        }
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Browse cancelled".into());
        }
        let object_id = xml_escape(object_id);
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:Browse xmlns:u="{}"><ObjectID>{}</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><Filter>*</Filter><StartingIndex>0</StartingIndex><RequestedCount>200</RequestedCount><SortCriteria></SortCriteria></u:Browse></s:Body></s:Envelope>"#,
            self.service_type, object_id
        );
        let action = format!("{}#Browse", self.service_type);
        let response = client.post(
            &self.control,
            "text/xml; charset=utf-8",
            &action,
            body.as_bytes(),
            cancel,
        )?;
        if response.len() > XML_LIMIT {
            return Err("UPnP response is too large".into());
        }
        let document = roxmltree::Document::parse(
            std::str::from_utf8(&response).map_err(|_| "Invalid UPnP response encoding")?,
        )
        .map_err(|_| "Invalid UPnP response XML")?;
        let didl = document
            .descendants()
            .find(|node| node.is_element() && node.tag_name().name() == "Result")
            .and_then(|node| node.text())
            .ok_or("UPnP response has no browse result")?;
        parse_didl(didl, self.description.as_str())
    }
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaItem {
    pub id: String,
    pub parent_id: String,
    pub title: String,
    pub artist: String,
    pub is_container: bool,
    pub url: Option<Url>,
}

/// Parse a bounded DIDL-Lite result, allowing playable resources only on the
/// same local HTTP origin as the device description.
pub fn parse_didl(xml: &str, description_url: &str) -> Result<Vec<MediaItem>, String> {
    if xml.len() > XML_LIMIT {
        return Err("UPnP response is too large".into());
    }
    let base = Url::parse(description_url).map_err(|_| "Invalid device description URL")?;
    if !is_local_http(&base) {
        return Err("UPnP devices must use a local HTTP address".into());
    }
    let document = roxmltree::Document::parse(xml).map_err(|_| "Invalid UPnP XML")?;
    let root = document.root_element();
    if root.tag_name().name() != "DIDL-Lite" {
        return Err("UPnP response is not DIDL-Lite".into());
    }
    let mut items = Vec::new();
    for node in root.children().filter(roxmltree::Node::is_element) {
        if items.len() == ITEM_LIMIT {
            return Err("UPnP returned too many items".into());
        }
        let kind = node.tag_name().name();
        if kind != "container" && kind != "item" {
            continue;
        }
        let id = bounded_attr(node, "id", 256)?;
        let parent_id = bounded_attr(node, "parentID", 256)?;
        let title = child_text(node, "title", 512).unwrap_or_default();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        let artist = child_text(node, "artist", 256).unwrap_or_default();
        let url = if kind == "item" {
            node.children()
                .find(|child| child.is_element() && child.tag_name().name() == "res")
                .and_then(|res| res.text())
                .and_then(|value| base.join(value.trim()).ok())
                .filter(|resource| same_origin(&base, resource) && is_local_http(resource))
        } else {
            None
        };
        items.push(MediaItem {
            id,
            parent_id,
            title,
            artist,
            is_container: kind == "container",
            url,
        });
    }
    Ok(items)
}

fn bounded_attr(node: roxmltree::Node<'_, '_>, name: &str, max: usize) -> Result<String, String> {
    let value = node.attribute(name).unwrap_or_default();
    if value.len() > max || value.chars().any(char::is_control) {
        return Err("UPnP item metadata is invalid".into());
    }
    Ok(value.to_owned())
}

fn child_text(node: roxmltree::Node<'_, '_>, local_name: &str, max: usize) -> Option<String> {
    let value = node
        .children()
        .find(|child| child.is_element() && child.tag_name().name() == local_name)?
        .text()?
        .trim();
    if value.is_empty() || value.chars().count() > max {
        return None;
    }
    Some(
        value
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect(),
    )
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host() == right.host()
        && left.port_or_known_default() == right.port_or_known_default()
}

pub fn is_local_http(url: &Url) -> bool {
    if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        Some(url::Host::Ipv6(ip)) => {
            ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || ip.is_unicast_link_local()
        }
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

/// Find up to 32 local UPnP device description URLs using bounded SSDP M-SEARCH.
pub fn discover(timeout: Duration) -> Result<Vec<Url>, String> {
    if timeout.is_zero() || timeout > Duration::from_secs(5) {
        return Err("UPnP discovery timeout must be at most five seconds".into());
    }
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|error| error.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_millis(200)))
        .map_err(|error| error.to_string())?;
    let request = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n";
    socket
        .send_to(request, "239.255.255.250:1900")
        .map_err(|error| error.to_string())?;
    collect_ssdp_locations(&socket, timeout)
}

fn collect_ssdp_locations(socket: &UdpSocket, timeout: Duration) -> Result<Vec<Url>, String> {
    let deadline = Instant::now() + timeout;
    let mut found = Vec::new();
    let mut packet = [0u8; 8192];
    while found.len() < 32 && Instant::now() < deadline {
        match socket.recv_from(&mut packet) {
            Ok((length, source)) => {
                if let Some(location) = parse_ssdp_location(&packet[..length], source.ip())
                    && !found.contains(&location)
                {
                    found.push(location);
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(found)
}

fn parse_ssdp_location(packet: &[u8], source: IpAddr) -> Option<Url> {
    let source_is_local = match source {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || ip.is_unicast_link_local()
        }
    };
    if !source_is_local || packet.len() > 8192 {
        return None;
    }
    let text = std::str::from_utf8(packet).ok()?;
    let location = text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("location")
            .then_some(value.trim())
    })?;
    let url = Url::parse(location).ok()?;
    if !is_local_http(&url) {
        return None;
    }
    let host_matches_sender = match (url.host(), source) {
        (Some(url::Host::Ipv4(host)), IpAddr::V4(source)) => host == source,
        (Some(url::Host::Ipv6(host)), IpAddr::V6(source)) => host == source,
        (Some(url::Host::Domain(name)), IpAddr::V4(source)) => {
            name.eq_ignore_ascii_case("localhost") && source.is_loopback()
        }
        (Some(url::Host::Domain(name)), IpAddr::V6(source)) => {
            name.eq_ignore_ascii_case("localhost") && source.is_loopback()
        }
        _ => false,
    };
    host_matches_sender.then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    struct BrowseFixture;
    impl HttpClient for BrowseFixture {
        fn get(&self, _: &Url, _: &AtomicBool) -> Result<Vec<u8>, String> {
            unreachable!()
        }
        fn post(
            &self,
            url: &Url,
            content_type: &str,
            action: &str,
            body: &[u8],
            _: &AtomicBool,
        ) -> Result<Vec<u8>, String> {
            assert_eq!(url.as_str(), "http://192.168.1.20:8200/control");
            assert_eq!(content_type, "text/xml; charset=utf-8");
            assert_eq!(
                action,
                "urn:schemas-upnp-org:service:ContentDirectory:1#Browse"
            );
            assert!(String::from_utf8_lossy(body).contains("a&amp;b"));
            Ok(br#"<s:Envelope xmlns:s="urn:s"><s:Body><u:BrowseResponse xmlns:u="urn:u"><Result>&lt;DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/"&gt;&lt;container id="folder" parentID="0"&gt;&lt;dc:title&gt;Albums&lt;/dc:title&gt;&lt;/container&gt;&lt;/DIDL-Lite&gt;</Result></u:BrowseResponse></s:Body></s:Envelope>"#.to_vec())
        }
    }

    struct ResponseFixture(Vec<u8>);
    impl HttpClient for ResponseFixture {
        fn get(&self, _: &Url, _: &AtomicBool) -> Result<Vec<u8>, String> {
            unreachable!()
        }
        fn post(
            &self,
            _: &Url,
            _: &str,
            _: &str,
            _: &[u8],
            _: &AtomicBool,
        ) -> Result<Vec<u8>, String> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn content_directory_browses_children_through_local_soap_endpoint() {
        let description = r#"<root xmlns="urn:schemas-upnp-org:device-1-0"><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/control</controlURL></service></serviceList></device></root>"#;
        let directory =
            ContentDirectory::from_description("http://192.168.1.20:8200/device.xml", description)
                .unwrap();
        let entries = directory
            .browse(&BrowseFixture, "a&b", &AtomicBool::new(false))
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_container);
        assert_eq!(entries[0].title, "Albums");
    }

    #[test]
    fn browse_results_expose_safe_playable_items_and_folders() {
        let xml = r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"><container id="folder-1" parentID="0"><dc:title>Albums</dc:title></container><item id="track-1" parentID="folder-1"><dc:title>Song</dc:title><upnp:artist>Artist</upnp:artist><res protocolInfo="http-get:*:audio/mpeg:*">http://192.168.1.20:8200/song.mp3</res></item></DIDL-Lite>"#;
        let items = parse_didl(xml, "http://192.168.1.20:8200/description.xml").unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Albums");
        assert!(items[0].is_container);
        assert_eq!(items[1].title, "Song");
        assert_eq!(items[1].artist, "Artist");
        assert_eq!(
            items[1].url.as_ref().unwrap().as_str(),
            "http://192.168.1.20:8200/song.mp3"
        );
    }

    #[test]
    fn browse_results_do_not_expose_resources_on_another_origin() {
        let xml = r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/"><item id="a" parentID="0"><dc:title>Song</dc:title><res>http://example.com/song.mp3</res></item></DIDL-Lite>"#;
        let items = parse_didl(xml, "http://192.168.1.20:8200/description.xml").unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].url.is_none());
    }

    #[test]
    fn browse_rejects_non_local_devices_and_oversized_xml() {
        assert!(parse_didl("<DIDL-Lite/>", "https://example.com/device.xml").is_err());
        let oversized = format!("<DIDL-Lite>{}</DIDL-Lite>", " ".repeat(XML_LIMIT));
        assert!(parse_didl(&oversized, "http://192.168.1.20/device.xml").is_err());
    }

    #[test]
    fn ssdp_discovery_accepts_only_local_description_urls_matching_the_sender() {
        let response = b"HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.20:8200/device.xml\r\n\r\n";
        assert!(parse_ssdp_location(response, "192.168.1.20".parse().unwrap()).is_some());
        assert!(parse_ssdp_location(response, "198.51.100.7".parse().unwrap()).is_none());
        let external = b"HTTP/1.1 200 OK\r\nLOCATION: http://example.com/device.xml\r\n\r\n";
        assert!(parse_ssdp_location(external, "192.168.1.20".parse().unwrap()).is_none());
        let localhost = b"HTTP/1.1 200 OK\r\nLOCATION: http://localhost/device.xml\r\n\r\n";
        assert!(parse_ssdp_location(localhost, "192.168.1.20".parse().unwrap()).is_none());
    }

    #[test]
    fn content_directory_rejects_invalid_descriptions_and_browse_ids() {
        let url = "http://192.168.1.20/device.xml";
        assert!(ContentDirectory::from_description("bad url", "<root/>").is_err());
        assert!(
            ContentDirectory::from_description("https://example.com/device.xml", "<root/>")
                .is_err()
        );
        assert!(ContentDirectory::from_description(url, "<root>").is_err());
        assert!(ContentDirectory::from_description(url, &" ".repeat(XML_LIMIT + 1)).is_err());
        assert!(ContentDirectory::from_description(url, "<root/>").is_err());
        let no_control = "<root><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType></service></root>";
        assert!(ContentDirectory::from_description(url, no_control).is_err());
        let external_control = "<root><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>http://example.com/control</controlURL></service></root>";
        assert!(ContentDirectory::from_description(url, external_control).is_err());
        let unsupported = "<root><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/control</controlURL></service></root>";
        assert!(ContentDirectory::from_description(url, unsupported).is_err());

        let valid = "<root><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/control</controlURL></service></root>";
        let directory = ContentDirectory::from_description(url, valid).unwrap();
        assert!(
            directory
                .browse(&ResponseFixture(Vec::new()), "", &AtomicBool::new(false))
                .is_err()
        );
        assert!(
            directory
                .browse(
                    &ResponseFixture(Vec::new()),
                    &"x".repeat(257),
                    &AtomicBool::new(false)
                )
                .is_err()
        );
        let cancelled = AtomicBool::new(true);
        assert!(
            directory
                .browse(&ResponseFixture(Vec::new()), "0", &cancelled)
                .is_err()
        );
        assert!(
            directory
                .browse(&ResponseFixture(Vec::new()), "0", &AtomicBool::new(false))
                .is_err()
        );
        assert!(
            directory
                .browse(
                    &ResponseFixture(vec![b'x'; XML_LIMIT + 1]),
                    "0",
                    &AtomicBool::new(false)
                )
                .is_err()
        );
    }

    #[test]
    fn didl_rejects_invalid_root_and_excessive_entries() {
        assert!(parse_didl("<root/>", "http://192.168.1.20/device.xml").is_err());
        let items = (0..=ITEM_LIMIT)
            .map(|i| {
                format!("<container id=\"{i}\" parentID=\"0\"><title>Folder</title></container>")
            })
            .collect::<String>();
        let xml = format!("<DIDL-Lite>{items}</DIDL-Lite>");
        assert!(parse_didl(&xml, "http://192.168.1.20/device.xml").is_err());
        let ignored =
            "<DIDL-Lite><item id=\"missing\" parentID=\"0\"/><other id=\"ignored\"/></DIDL-Lite>";
        assert!(
            parse_didl(ignored, "http://192.168.1.20/device.xml")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn local_address_policy_covers_loopback_private_and_ipv6() {
        for address in [
            "127.0.0.1",
            "192.168.1.1",
            "169.254.2.3",
            "[::1]",
            "[fd00::1]",
            "[fe80::1]",
        ] {
            assert!(is_local_http(
                &Url::parse(&format!("http://{address}/")).unwrap()
            ));
        }
        for address in [
            "https://127.0.0.1/",
            "http://8.8.8.8/",
            "http://192.168.1.1@8.8.8.8/",
            "http://device.local/",
        ] {
            assert!(!is_local_http(&Url::parse(address).unwrap()));
        }
    }

    #[test]
    fn discovery_collector_reads_local_ssdp_replies_and_times_out_cleanly() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let address = socket.local_addr().unwrap();
        std::thread::spawn(move || {
            let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
            let reply = b"HTTP/1.1 200 OK\r\nLOCATION: http://127.0.0.1:8200/device.xml\r\n\r\n";
            sender.send_to(reply, address).unwrap();
        });
        let found = collect_ssdp_locations(&socket, Duration::from_millis(80)).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].as_str(), "http://127.0.0.1:8200/device.xml");
        assert!(discover(Duration::ZERO).is_err());
        assert!(discover(Duration::from_secs(6)).is_err());
    }

    #[test]
    fn browse_rejects_bad_soap_encodings_and_didl_payloads() {
        let description = "<root><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/control</controlURL></service></root>";
        let directory =
            ContentDirectory::from_description("http://192.168.1.20/device.xml", description)
                .unwrap();
        for body in [
            vec![0xff],
            b"<not-xml".to_vec(),
            b"<Envelope/>".to_vec(),
            b"<Envelope><Result>&lt;DIDL-Lite&gt;</Result></Envelope>".to_vec(),
        ] {
            assert!(
                directory
                    .browse(&ResponseFixture(body), "0", &AtomicBool::new(false))
                    .is_err()
            );
        }
        let long_id = format!(
            "<DIDL-Lite><container id=\"{}\" parentID=\"0\"><title>Folder</title></container></DIDL-Lite>",
            "i".repeat(257)
        );
        assert!(parse_didl(&long_id, "http://192.168.1.20/device.xml").is_err());
    }

    #[test]
    fn ssdp_discovery_rejects_non_http_and_nonmatching_ipv6_locations() {
        let https = b"HTTP/1.1 200 OK\r\nLOCATION: https://[fd00::1]/device.xml\r\n\r\n";
        assert!(parse_ssdp_location(https, "fd00::1".parse().unwrap()).is_none());
        let mismatched = b"HTTP/1.1 200 OK\r\nLOCATION: http://[fd00::2]/device.xml\r\n\r\n";
        assert!(parse_ssdp_location(mismatched, "fd00::1".parse().unwrap()).is_none());
        let matching = b"HTTP/1.1 200 OK\r\nLOCATION: http://[fd00::1]/device.xml\r\n\r\n";
        assert!(parse_ssdp_location(matching, "fd00::1".parse().unwrap()).is_some());
    }
}
