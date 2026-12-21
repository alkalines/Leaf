//! SSDP discovery and `UPnP` SOAP document helpers.

/// The device type an IGD advertises.
pub const DEVICE_TYPE: &str = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";
/// The WAN IP connection service the gateway serves.
pub const SERVICE_TYPE: &str = "urn:schemas-upnp-org:service:WANIPConnection:1";

/// Build the SSDP reply for a discovery request, when the request matches.
#[must_use]
pub fn ssdp_response(request: &str, location: &str) -> Option<String> {
    let mut lines = request.lines();
    let first = lines.next()?.trim();
    if !first.eq_ignore_ascii_case("M-SEARCH * HTTP/1.1") {
        return None;
    }
    let mut search_target = None;
    let mut man = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "st" => search_target = Some(value.trim().to_owned()),
            "man" => man = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let target = search_target?;
    if man.as_deref() != Some("\"ssdp:discover\"") {
        return None;
    }
    let matches = target == "ssdp:all"
        || target.contains("InternetGatewayDevice")
        || target.contains("WANIPConnection");
    if !matches {
        return None;
    }
    Some(format!(
        "HTTP/1.1 200 OK\r\n\
         CACHE-CONTROL: max-age=120\r\n\
         EXT:\r\n\
         LOCATION: {location}\r\n\
         SERVER: Linux/1.0 UPnP/1.1 Leaf/0.1\r\n\
         ST: {target}\r\n\
         USN: uuid:leaf-gateway::urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\
         \r\n"
    ))
}

/// Read the action name from a `SOAPAction` header or the SOAP body.
#[must_use]
pub fn soap_action(header: Option<&str>, body: &str) -> Option<String> {
    if let Some(header) = header {
        let trimmed = header.trim().trim_matches('"');
        if let Some((_, action)) = trimmed.rsplit_once('#')
            && !action.is_empty()
        {
            return Some(action.to_owned());
        }
    }
    let start = body.find("<u:")? + 3;
    let rest = &body[start..];
    let end = rest.find(|character: char| !character.is_ascii_alphanumeric())?;
    let action = &rest[..end];
    (!action.is_empty()).then(|| action.to_owned())
}

/// Read the text content of an XML element, tolerating a namespace prefix.
#[must_use]
pub fn tag_value(xml: &str, name: &str) -> Option<String> {
    let needles = [
        format!("<{name}>"),
        format!("<{name} "),
        format!(":{name}>"),
        format!(":{name} "),
    ];
    for needle in needles {
        let Some(start) = xml.find(&needle) else {
            continue;
        };
        let open_end = xml[start..].find('>')? + start;
        let rest = &xml[open_end + 1..];
        let close = rest.find("</")?;
        return Some(rest[..close].trim().to_owned());
    }
    None
}

/// Build a successful SOAP action response.
#[must_use]
pub fn soap_ok(action: &str, fields: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body><u:{action}Response xmlns:u=\"{SERVICE_TYPE}\">{fields}\
         </u:{action}Response></s:Body></s:Envelope>"
    )
}

/// Build a SOAP fault carrying a `UPnP` error code.
#[must_use]
pub fn soap_fault(code: u16, description: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body><s:Fault><faultcode>s:Client</faultcode>\
         <faultstring>UPnPError</faultstring><detail>\
         <UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\">\
         <errorCode>{code}</errorCode>\
         <errorDescription>{description}</errorDescription>\
         </UPnPError></detail></s:Fault></s:Body></s:Envelope>"
    )
}

/// Build the device description document.
#[must_use]
pub fn root_description(location: &str) -> String {
    let base = location.trim_end_matches("/rootDesc.xml");
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <root xmlns=\"urn:schemas-upnp-org:device-1-0\">\
         <specVersion><major>1</major><minor>0</minor></specVersion>\
         <URLBase>{base}/</URLBase>\
         <device>\
         <deviceType>{DEVICE_TYPE}</deviceType>\
         <friendlyName>Leaf Node Gateway</friendlyName>\
         <manufacturer>Leaf</manufacturer>\
         <modelName>Leaf Node Firewall</modelName>\
         <serviceList><service>\
         <serviceType>{SERVICE_TYPE}</serviceType>\
         <serviceId>urn:upnp-org:serviceId:WANIPConn1</serviceId>\
         <controlURL>/ctl/IPConn</controlURL>\
         <eventSubURL>/evt/IPConn</eventSubURL>\
         <SCPDURL>/WANIPConnection.xml</SCPDURL>\
         </service></serviceList>\
         </device></root>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_replies_to_igd_searches_only() {
        let request = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\n\
                       MAN: \"ssdp:discover\"\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n";
        let reply = ssdp_response(request, "http://192.0.2.1:8089/rootDesc.xml")
            .expect("a discovery reply");
        assert!(reply.starts_with("HTTP/1.1 200 OK"));
        assert!(reply.contains("LOCATION: http://192.0.2.1:8089/rootDesc.xml"));
        assert!(reply.contains("InternetGatewayDevice"));

        let wrong = "M-SEARCH * HTTP/1.1\r\nMAN: \"ssdp:discover\"\r\nST: upnp:rootdevice\r\n\r\n";
        assert!(ssdp_response(wrong, "http://x/rootDesc.xml").is_none());
        assert!(ssdp_response("NOTIFY * HTTP/1.1\r\n", "http://x").is_none());
    }

    #[test]
    fn soap_action_comes_from_the_header_or_body() {
        assert_eq!(
            soap_action(
                Some("\"urn:schemas-upnp-org:service:WANIPConnection:1#AddPortMapping\""),
                ""
            )
            .as_deref(),
            Some("AddPortMapping")
        );
        assert_eq!(
            soap_action(
                None,
                "<s:Body><u:GetExternalIPAddress xmlns:u=\"x\"/></s:Body>"
            )
            .as_deref(),
            Some("GetExternalIPAddress")
        );
    }

    #[test]
    fn tags_are_extracted_with_or_without_a_prefix() {
        let xml = "<NewProtocol>TCP</NewProtocol><u:NewExternalPort>3389</u:NewExternalPort>";
        assert_eq!(tag_value(xml, "NewProtocol").as_deref(), Some("TCP"));
        assert_eq!(tag_value(xml, "NewExternalPort").as_deref(), Some("3389"));
        assert!(tag_value(xml, "Missing").is_none());
    }

    #[test]
    fn descriptions_and_faults_carry_the_service_and_code() {
        let description = root_description("http://192.0.2.1:8089/rootDesc.xml");
        assert!(description.contains(SERVICE_TYPE));
        assert!(description.contains("<URLBase>http://192.0.2.1:8089/</URLBase>"));
        let fault = soap_fault(714, "NoSuchEntryInArray");
        assert!(fault.contains("<errorCode>714</errorCode>"));
        assert!(soap_ok("AddPortMapping", "").contains("AddPortMappingResponse"));
    }
}
