use serde::Serialize;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct NetworkConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_https: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_https: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_http_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_https_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_http_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_https_port: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_discovery: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_u_pn_p: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_i_pv4: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_i_pv6: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_remote_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_network_subnets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_network_addresses: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known_proxies: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_virtual_interfaces: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub virtual_interface_names: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_published_server_uri_by_request: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_server_uri_by_subnet: Option<Vec<String>>,
    #[serde(rename = "RemoteIPFilter", skip_serializing_if = "Option::is_none")]
    pub remote_ip_filter: Option<Vec<String>>,
    #[serde(rename = "IsRemoteIPFilterBlacklist", skip_serializing_if = "Option::is_none")]
    pub is_remote_ip_filter_blacklist: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_configuration_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&NetworkConfiguration::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn network_configuration_remote_ip_fields_keep_jellyfin_names() {
        assert_eq!(serde_json::to_string(&NetworkConfiguration { remote_ip_filter: Some(vec!["10.0.0.1".into()]), is_remote_ip_filter_blacklist: Some(true), ..Default::default() }).unwrap(), r#"{"RemoteIPFilter":["10.0.0.1"],"IsRemoteIPFilterBlacklist":true}"#);
    }
}
